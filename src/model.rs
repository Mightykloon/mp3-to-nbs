//! Finds notes in audio with Spotify's Basic Pitch network (Apache-2.0, see model/NOTICE.md), run by hand: a constant-Q
//! transform and six small convolutions. The weights are 143 KB, so no machine learning runtime is needed.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// The sample rate the network was trained on.
pub const RATE: u32 = 22050;
/// Samples from one frame to the next (11.6 ms).
pub const HOP: usize = 256;
/// The piano's keys, from A0 (MIDI 21).
pub const KEYS: usize = 88;

const SAMPLES: usize = 43844;
const FRAMES: usize = 172;
const CQT_BINS: usize = 309;
const BINS: usize = 264;
const OCTAVES: usize = 9;
const PER_OCTAVE: usize = 36;
const TAPS: usize = 256;
/// Frames left out at both ends of a window, where the network can't see what comes before or after.
const MARGIN: usize = 15;
const STEP: usize = FRAMES - 2 * MARGIN;
/// How far up the harmonics 0.5, 1, 2 ... 7 lie, in bins.
const HARMONICS: [isize; 8] = [-36, 0, 36, 57, 72, 84, 93, 101];

/// How sure the network is, for each frame and key (0 to 1), that a note sounds and that one begins.
pub struct Activity {
    pub frames: usize,
    pub note: Vec<f32>,
    pub onset: Vec<f32>,
    /// The same from a second look, at the loud part of the sound only. In a recording without any noise the first look finds notes
    /// in next to nothing; in a thick mix this one misses the quiet ones.
    pub loud_note: Vec<f32>,
    pub loud_onset: Vec<f32>,
}

/// How far below the loudest pitch the second look goes, in decibels.
const LOUD: f32 = 58.;

struct Weights {
    all: Vec<f32>,
}

/// Where each layer's numbers lie in the file, in its order.
const SIZES: [usize; 18] = [256, 9216, 9216, 309, 1, 1, 7488, 8, 200, 1, 1568, 32, 672, 1, 6400, 32, 297, 1];

impl Weights {
    fn load() -> Self {
        let raw = include_bytes!("../model/basic-pitch.f32");
        let all: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        assert_eq!(all.len(), SIZES.iter().sum::<usize>());
        Self { all }
    }

    fn get(&self, part: usize) -> &[f32] {
        let at: usize = SIZES[..part].iter().sum();
        &self.all[at..at + SIZES[part]]
    }
}

/// Listens to mono audio at [`RATE`]. `progress` hears how much is done, 0 to 1; answering false stops, which gives None.
pub fn listen(audio: &[f32], progress: &(dyn Fn(f32) -> bool + Sync)) -> Option<Activity> {
    let frames = audio.len() / HOP + 1;
    let windows = frames.div_ceil(STEP);
    let weights = Weights::load();
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let out = Mutex::new([(); 4].map(|_| vec![0f32; windows * STEP * KEYS]));
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(windows);
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let w = next.fetch_add(1, Ordering::Relaxed);
                    if w >= windows {
                        return;
                    }
                    let from = (w * STEP) as isize * HOP as isize - (MARGIN * HOP) as isize;
                    let window: Vec<f32> = (from..from + SAMPLES as isize).map(|i| if i < 0 { 0. } else { audio.get(i as usize).copied().unwrap_or(0.) }).collect();
                    let heard = run(&weights, &window);
                    let (a, b) = (MARGIN * KEYS, (MARGIN + STEP) * KEYS);
                    let to = w * STEP * KEYS;
                    {
                        let mut out = out.lock().unwrap();
                        for (out, heard) in out.iter_mut().zip(&heard) {
                            out[to..to + b - a].copy_from_slice(&heard[a..b]);
                        }
                    }
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if !progress(n as f32 / windows as f32) {
                        next.store(windows, Ordering::Relaxed);
                        return;
                    }
                }
            });
        }
    });
    if done.into_inner() < windows {
        return None;
    }
    let [note, onset, loud_note, loud_onset] = out.into_inner().unwrap().map(|mut all| {
        all.truncate(frames * KEYS);
        all
    });
    Some(Activity { frames, note, onset, loud_note, loud_onset })
}

/// One window: 43,844 samples in, 172 frames of 88 keys out, for sounding notes and for beginnings, at both looks.
fn run(w: &Weights, audio: &[f32]) -> [Vec<f32>; 4] {
    let mut spectrum = constant_q(w, audio);
    // loudness in decibels; the network gets 0 for the window's quietest and 1 for its loudest
    for v in &mut spectrum {
        *v = 10. * (*v + 1e-10).log10();
    }
    let high = spectrum.iter().copied().fold(f32::MIN, f32::max);
    let low = spectrum.iter().copied().fold(f32::MAX, f32::min);
    let (note, onset) = look(w, spectrum.clone(), low, high);
    let (loud_note, loud_onset) = look(w, spectrum, low.max(high - LOUD), high);
    [note, onset, loud_note, loud_onset]
}

/// The network itself, on a spectrum in decibels of which it sees what lies between `low` and `high`.
fn look(w: &Weights, mut spectrum: Vec<f32>, low: f32, high: f32) -> (Vec<f32>, Vec<f32>) {
    let range = high - low;
    let (mul, add) = (w.get(4)[0], w.get(5)[0]);
    for v in &mut spectrum {
        *v = if range > 0. { (*v - low).max(0.) / range } else { 0. } * mul + add;
    }
    // a layer for each harmonic, moved so that a note's harmonics lie on top of each other
    let mut stack = vec![0f32; HARMONICS.len() * FRAMES * BINS];
    for (h, &shift) in HARMONICS.iter().enumerate() {
        for t in 0..FRAMES {
            let row = &spectrum[t * CQT_BINS..][..CQT_BINS];
            for (b, o) in stack[(h * FRAMES + t) * BINS..][..BINS].iter_mut().enumerate() {
                let from = b as isize + shift;
                if from >= 0 && (from as usize) < CQT_BINS {
                    *o = row[from as usize];
                }
            }
        }
    }
    let conv = |x: &[f32], channels, width, part, kernel, stride, left| convolve(x, channels, width, w.get(part), w.get(part + 1), kernel, stride, left);
    let contour = sigmoid(conv(&relu(conv(&stack, 8, BINS, 6, (3, 39), 1, 19)), 8, BINS, 8, (5, 5), 1, 2));
    let note = sigmoid(conv(&relu(conv(&contour, 1, BINS, 10, (7, 7), 3, 2)), 32, KEYS, 12, (7, 3), 1, 1));
    let mut both = note.clone();
    both.extend(relu(conv(&stack, 8, BINS, 14, (5, 5), 3, 1)));
    let onset = sigmoid(conv(&both, 33, KEYS, 16, (3, 3), 1, 1));
    (note, onset)
}

/// The power at 309 pitches, three to a semitone from A0, for every frame. Each octave down is the same 36 filters on audio of half
/// the rate.
fn constant_q(w: &Weights, audio: &[f32]) -> Vec<f32> {
    let (low_pass, scale) = (w.get(0), w.get(3));
    let mut out = vec![0f32; FRAMES * CQT_BINS];
    let mut x = audio.to_vec();
    let half = TAPS / 2;
    for octave in 0..OCTAVES {
        let hop = HOP >> octave;
        let n = x.len();
        let mut padded = Vec::with_capacity(n + TAPS);
        padded.extend((1..=half).rev().map(|i| x[i]));
        padded.extend_from_slice(&x);
        padded.extend((1..=half).map(|i| x[n - 1 - i]));
        for k in 0..PER_OCTAVE {
            let Some(bin) = (PER_OCTAVE * (OCTAVES - 1 - octave) + k).checked_sub(PER_OCTAVE * OCTAVES - CQT_BINS) else { continue };
            let (a, b) = (&w.get(1)[k * TAPS..][..TAPS], &w.get(2)[k * TAPS..][..TAPS]);
            for t in 0..FRAMES {
                let part = &padded[t * hop..][..TAPS];
                let (re, im) = (dot(part, a) * scale[bin], dot(part, b) * scale[bin]);
                out[t * CQT_BINS + bin] = re * re + im * im;
            }
        }
        let mut wide = vec![0f32; n + 2 * (half - 1)];
        wide[half - 1..half - 1 + n].copy_from_slice(&x);
        x = (0..=(wide.len() - TAPS) / 2).map(|i| dot(&wide[2 * i..][..TAPS], low_pass)).collect();
    }
    out
}

/// A dot product in eight lanes, which the compiler turns into vector instructions.
pub fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut sum = [0f32; 8];
    for (a, b) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
        for i in 0..8 {
            sum[i] += a[i] * b[i];
        }
    }
    sum.iter().sum()
}

/// A convolution over frames and pitch, of layers of [`FRAMES`] rows of `width`. Rows are kept in number; `left` is the padding in
/// front of a row.
#[allow(clippy::too_many_arguments)]
fn convolve(x: &[f32], channels: usize, width: usize, weights: &[f32], bias: &[f32], kernel: (usize, usize), stride: usize, left: usize) -> Vec<f32> {
    #[cfg(target_arch = "x86_64")]
    {
        #[target_feature(enable = "avx2")]
        #[allow(clippy::too_many_arguments)]
        unsafe fn wide(x: &[f32], channels: usize, width: usize, weights: &[f32], bias: &[f32], kernel: (usize, usize), stride: usize, left: usize) -> Vec<f32> {
            convolve_any(x, channels, width, weights, bias, kernel, stride, left)
        }
        if is_x86_feature_detected!("avx2") {
            // SAFETY: the processor has just said that it has AVX2, the only thing this needs.
            return unsafe { wide(x, channels, width, weights, bias, kernel, stride, left) };
        }
    }
    convolve_any(x, channels, width, weights, bias, kernel, stride, left)
}

#[inline(always)]
#[allow(clippy::too_many_arguments)]
fn convolve_any(x: &[f32], channels: usize, width: usize, weights: &[f32], bias: &[f32], (tall, wide): (usize, usize), stride: usize, left: usize) -> Vec<f32> {
    let out_width = width / stride;
    // every row split into `stride` interleaved ones, so that the inner loop always reads neighbours
    let split = out_width + wide.div_ceil(stride);
    let mut rows = vec![0f32; channels * FRAMES * stride * split];
    for r in 0..channels * FRAMES {
        for (i, &v) in x[r * width..][..width].iter().enumerate() {
            let p = i + left;
            if p / stride < split {
                rows[(r * stride + p % stride) * split + p / stride] = v;
            }
        }
    }
    let mut out = Vec::with_capacity(bias.len() * FRAMES * out_width);
    for (o, &b) in bias.iter().enumerate() {
        for t in 0..FRAMES {
            let start = out.len();
            out.resize(start + out_width, b);
            let to = &mut out[start..];
            for c in 0..channels {
                for i in 0..tall {
                    let Some(row) = (t + i).checked_sub(tall / 2).filter(|&r| r < FRAMES) else { continue };
                    let line = &weights[((o * channels + c) * tall + i) * wide..][..wide];
                    for (j, &weight) in line.iter().enumerate() {
                        let from = &rows[((c * FRAMES + row) * stride + j % stride) * split + j / stride..][..out_width];
                        for (to, &from) in to.iter_mut().zip(from) {
                            *to += weight * from;
                        }
                    }
                }
            }
        }
    }
    out
}

fn relu(mut x: Vec<f32>) -> Vec<f32> {
    x.iter_mut().for_each(|v| *v = v.max(0.));
    x
}

fn sigmoid(mut x: Vec<f32>) -> Vec<f32> {
    x.iter_mut().for_each(|v| *v = 1. / (1. + (-*v).exp()));
    x
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same sound as given to the original network's graph; `reference` holds what that answered at a few places.
    #[test]
    fn answers_like_the_original() {
        let mut seed = 1u64;
        let audio: Vec<f32> = (0..SAMPLES)
            .map(|i| {
                let t = i as f64 / 22050.;
                let mut s = 0.;
                for (f, a) in [(220., 0.1), (329.63, 0.5), (82.41, 0.9), (1046.5, 1.2)] {
                    if t > a {
                        for h in 1..6 {
                            s += 0.2 / h as f64 * (-3. * (t - a)).exp() * (2. * std::f64::consts::PI * f * h as f64 * (t - a)).sin();
                        }
                    }
                }
                seed = seed * 16807 % 2147483647;
                (s + 0.002 * (seed as f64 / 2147483647. - 0.5)) as f32
            })
            .collect();
        let [note, onset, ..] = run(&Weights::load(), &audio);
        let reference: Vec<f32> = include_bytes!("../model/reference.f32").chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let (n, o) = reference.split_at(reference.len() / 2);
        let off = |a: &[f32], b: &[f32]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
        // every fourth frame is kept in the file
        let thin = |x: &[f32]| x.chunks_exact(KEYS).step_by(4).flatten().copied().collect::<Vec<_>>();
        assert!(off(&thin(&note), n) < 2e-3, "notes off by {}", off(&thin(&note), n));
        assert!(off(&thin(&onset), o) < 2e-3, "onsets off by {}", off(&thin(&onset), o));
    }
}
