//! Hears which of the game's sounds a recording holds and when, at any pitch: also in the sound of a video, with music or whatever
//! else beside them. First the shapes of all sounds are compared with everything that begins, then the few that are alike wave by
//! wave; what is found is taken away, and what it covered is looked for again.

use crate::audio::{self, Audio};
use crate::signal::{Fft, add, dot, faster, together};
use crate::sounds::{Library, RATE as FULL};
use std::collections::HashMap;
use std::path::PathBuf;

pub const RATE: u32 = 22050;
/// Pieces of a spectrum over time: how long and how far apart, in samples.
const SIZE: usize = 1024;
const HOP: usize = 256;
/// Bands, twelve an octave from [`LOWEST`] on.
const BANDS: usize = 72;
const LOWEST: f64 = 160.;
/// How much of a sound's shape is compared: from [`BEFORE`] pieces ahead of where it sets in.
const FRAMES: usize = 16;
const BEFORE: usize = 2;
/// Half semitones from half to twice the pitch.
const SPEEDS: usize = 49;
/// As in [`crate::blocks`]: basses are far stronger than the rest.
const EMPHASIS: f32 = 0.9;
/// No more of a sound than this is looked at, in seconds.
const LONGEST: f64 = 2.5;
/// Silence put in front, for sounds that began before the recording.
const FRONT: usize = 8192;

/// A sound of the game in a recording.
#[derive(Clone, Debug)]
pub struct Found {
    /// The second it begins at.
    pub at: f64,
    /// Its number for [`Ears::files`].
    pub sound: usize,
    /// Others that would leave as little: the game has many that are nearly the same.
    pub also: Vec<usize>,
    /// 1 is as the file is, 2 an octave higher.
    pub pitch: f64,
    /// 1 is as loud as the file is.
    pub volume: f32,
    /// From left (-1) to right (1).
    pub pan: f32,
    /// How much likelier the recording is with it than without, as the logarithm of that.
    pub proof: f32,
    /// How much of what is there from its beginning on is this sound, 0 to 1.
    pub share: f32,
    /// How many of 1 such finds are right.
    pub sure: f32,
}

fn speed(step: usize) -> f64 {
    2f64.powf(step as f64 / 24. - 1.)
}

fn sharpen(sound: &mut [f32]) {
    let mut last = 0.;
    sound.iter_mut().for_each(|v| *v -= EMPHASIS * std::mem::replace(&mut last, *v));
}

/// Makes shapes of sounds: how strong each band is over time.
struct Shaper {
    fft: Fft,
    window: Vec<f32>,
    /// The bins of each band and how much they count.
    bands: Vec<(usize, Vec<f32>)>,
}

impl Shaper {
    fn new() -> Self {
        let bin = RATE as f64 / SIZE as f64;
        let bands = (0..BANDS)
            .map(|b| {
                let middle = LOWEST * 2f64.powf(b as f64 / 12.);
                let wide = (middle * 0.06).max(bin);
                let first = ((middle - wide) / bin).ceil() as usize;
                let last = ((middle + wide) / bin).floor() as usize;
                (first, (first..=last).map(|k| (1. - (k as f64 * bin - middle).abs() / wide) as f32).collect())
            })
            .collect();
        let window = (0..SIZE).map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * (i as f32 + 0.5) / SIZE as f32).cos()).collect();
        Self { fft: Fft::new(SIZE), window, bands }
    }

    /// The bands of `count` pieces, the first with its middle on the sample `from`.
    fn shape(&self, sound: &[f32], from: isize, count: usize) -> Vec<f32> {
        let mut out = vec![0f32; count * BANDS];
        for pair in (0..count).step_by(2) {
            let load = |frame: usize| -> Vec<f32> {
                let start = from + (frame * HOP) as isize - SIZE as isize / 2;
                (0..SIZE).map(|i| usize::try_from(start + i as isize).ok().and_then(|at| sound.get(at)).map_or(0., |v| v * self.window[i])).collect()
            };
            // two real pieces fit in one transform
            let (mut re, mut im) = (load(pair), if pair + 1 < count { load(pair + 1) } else { vec![0.; SIZE] });
            self.fft.run(&mut re, &mut im);
            for (b, (first, weights)) in self.bands.iter().enumerate() {
                let (mut one, mut two) = (0f32, 0f32);
                for (k, w) in (*first..).zip(weights) {
                    let (r, i, mr, mi) = (re[k], im[k], re[SIZE - k], im[SIZE - k]);
                    one += w * ((r + mr) * (r + mr) + (i - mi) * (i - mi));
                    two += w * ((r - mr) * (r - mr) + (i + mi) * (i + mi));
                }
                out[pair * BANDS + b] = one.sqrt().sqrt();
                if pair + 1 < count {
                    out[(pair + 1) * BANDS + b] = two.sqrt().sqrt();
                }
            }
        }
        out
    }
}

/// How much more there is in each piece than right before it.
fn rises(shape: &[f32]) -> Vec<f32> {
    let row = |t: usize| &shape[t * BANDS..(t + 1) * BANDS];
    (0..shape.len() / BANDS).map(|t| if t < 2 { row(t).iter().sum::<f32>() * f32::from(t == 0) } else { row(t).iter().zip(row(t - 1)).zip(row(t - 2)).map(|((now, a), b)| (now - a.max(*b)).max(0.)).sum() }).collect()
}

/// One sound at one speed as it is compared: from where it sets in.
struct Template {
    /// The piece it sets in at.
    sets_in: usize,
    /// The pieces in which it sounds, of [`FRAMES`].
    frames: usize,
    /// Its bands, 1000 times.
    shape: Vec<u8>,
}

/// Where a sound's sharpest rise is, in samples at [`FULL`]: that is what is heard to begin. No later than a second. If there is
/// another one about as sharp, that too: either of them may be covered by something, or be all that two sounds have in common.
fn sets_in(shaper: &Shaper, sound: &[f32]) -> Vec<usize> {
    let mut wave = audio::resample(&sound[..sound.len().min(FULL as usize)], FULL, RATE);
    sharpen(&mut wave);
    let rises = rises(&shaper.shape(&wave, 0, wave.len() / HOP + 1));
    let first = (0..rises.len()).max_by(|&a, &b| rises[a].total_cmp(&rises[b])).unwrap_or(0);
    let second = (0..rises.len()).filter(|t| t.abs_diff(first) >= 8).max_by(|&a, &b| rises[a].total_cmp(&rises[b])).filter(|&t| rises[t] > 0.4 * rises[first]);
    std::iter::once(first).chain(second).map(|t| t * HOP * (FULL / RATE) as usize).collect()
}

fn template(shaper: &Shaper, sound: &[f32], sets_in: usize, speed: f64) -> Option<Template> {
    // from some pieces before it on, for what was there before
    const AHEAD: usize = 5;
    let sets_in = (sets_in as f64 / speed / (HOP as f64 * (FULL / RATE) as f64)).round() as usize;
    let first = sets_in.saturating_sub(AHEAD);
    let scale = (HOP * (FULL / RATE) as usize) as f64 * speed;
    let (from, to) = (((first as f64 - 2.) * scale).max(0.) as usize, ((sets_in + FRAMES + 2) as f64 * scale) as usize);
    let mut wave = audio::resample(&faster(&sound[from.min(sound.len())..to.min(sound.len())], speed), FULL, RATE);
    sharpen(&mut wave);
    let ahead = (first * HOP) as isize - (from as f64 / speed / (FULL / RATE) as f64) as isize;
    let shape = shaper.shape(&wave, ahead, sets_in - first + FRAMES);
    cut(&shape, (sets_in - first) as isize).map(|(frames, shape)| Template { sets_in, frames, shape: shape.into_iter().map(|v| (v * 1000.).min(255.) as u8).collect() })
}

/// The part of a shape around where something sets in, less what was there before, and at length 1.
fn cut(shape: &[f32], sets_in: isize) -> Option<(usize, Vec<f32>)> {
    let count = shape.len() / BANDS;
    let before = quiet(shape, sets_in);
    let mut out = vec![0f32; FRAMES * BANDS];
    for f in 0..FRAMES {
        let t = sets_in + f as isize - BEFORE as isize;
        if t >= 0 && (t as usize) < count {
            for b in 0..BANDS {
                out[f * BANDS + b] = (shape[t as usize * BANDS + b] - before[b]).max(0.);
            }
        }
    }
    let power: Vec<f32> = out.chunks(BANDS).map(|r| dot(r, r)).collect();
    let top = power.iter().copied().fold(0f32, f32::max);
    let frames = (0..FRAMES).rev().find(|&f| power[f] > 0.03 * top)? + 1;
    let length = dot(&out[..frames * BANDS], &out[..frames * BANDS]).sqrt();
    out.truncate(frames * BANDS);
    out.iter_mut().for_each(|v| *v /= length);
    Some((frames, out))
}

/// What each band was at right before something set in.
fn quiet(shape: &[f32], sets_in: isize) -> Vec<f32> {
    let count = (shape.len() / BANDS) as isize;
    let rows: Vec<isize> = (sets_in - 4..=sets_in - 3).filter(|t| (0..count).contains(t)).collect();
    (0..BANDS).map(|b| rows.iter().map(|&t| shape[t as usize * BANDS + b]).sum::<f32>() / rows.len().max(1) as f32).collect()
}

/// A sound that may be what begins somewhere.
#[derive(Clone, Copy, Debug)]
pub struct Guess {
    pub alike: f32,
    pub sound: usize,
    pub step: usize,
    /// When the sound would begin, in samples.
    pub start: isize,
    /// How far into it is what was compared.
    pub into: usize,
}

/// The game's sounds, ready to be compared.
pub struct Ears {
    shaper: Shaper,
    /// The files of each sound: some lie there under several names.
    files: Vec<Vec<String>>,
    sounds: Vec<Vec<f32>>,
    /// Sounds from one place they set in at, at each speed.
    templates: Vec<(usize, Vec<Option<Template>>)>,
}

impl Ears {
    /// Of all that is in the library; "note 3" is what a sound is called that has no file.
    pub fn new(library: &Library) -> Self {
        let files = library.playable();
        if files.is_empty() {
            return Self::with(library.notes.iter().enumerate().map(|(i, sound)| (format!("note {i}"), sound.clone())).collect());
        }
        Self::of(&files)
    }

    fn of(files: &[(String, PathBuf)]) -> Self {
        let sounds = together(files.len(), |i| {
            let Ok(audio) = audio::read(&files[i].1) else { return Vec::new() };
            audio::resample(&audio.left, audio.rate, FULL)
        });
        Self::with(files.iter().map(|f| f.0.clone()).zip(sounds).collect())
    }

    /// Of sounds at [`FULL`] and what they are called.
    fn with(sounds: Vec<(String, Vec<f32>)>) -> Self {
        // what is the same to the last sample is one sound
        let mut same: HashMap<Vec<u32>, usize> = HashMap::new();
        let mut names: Vec<Vec<String>> = Vec::new();
        let mut kept = Vec::new();
        for (name, mut sound) in sounds {
            sound.truncate((LONGEST * 2. * FULL as f64) as usize);
            // the silence at the end is none of it
            let top = sound.iter().fold(0f32, |m, v| m.max(v.abs()));
            while sound.last().is_some_and(|v| v.abs() < top * 0.002) {
                sound.pop();
            }
            if sound.len() < 200 {
                continue;
            }
            let key = sound.iter().step_by(sound.len() / 100).map(|v| v.to_bits()).chain([sound.len() as u32]).collect();
            let place = *same.entry(key).or_insert(kept.len());
            if place == kept.len() {
                kept.push(sound);
                names.push(Vec::new());
            }
            names[place].push(name);
        }
        let sounds = kept;
        let shaper = Shaper::new();
        let places: Vec<(usize, usize)> = together(sounds.len(), |i| sets_in(&shaper, &sounds[i])).into_iter().enumerate().flat_map(|(i, all)| all.into_iter().map(move |at| (i, at))).collect();
        let templates = together(places.len(), |p| {
            let (i, sets_in) = places[p];
            (i, (0..SPEEDS).map(|step| template(&shaper, &sounds[i], sets_in, speed(step))).collect())
        });
        Self { shaper, files: names, sounds, templates }
    }

    /// A sound at [`FULL`].
    pub fn sound(&self, sound: usize) -> &[f32] {
        &self.sounds[sound]
    }

    /// The files of a sound: several if they hold the same.
    pub fn files(&self, sound: usize) -> &[String] {
        &self.files[sound]
    }

    /// Where something begins in a sound, as pieces of its shape.
    fn begins(&self, shape: &[f32]) -> Vec<usize> {
        let rises = rises(shape);
        let mut order: Vec<f32> = rises.clone();
        order.sort_by(f32::total_cmp);
        let strong = order.get(order.len() * 98 / 100).copied().unwrap_or(0.);
        (2..rises.len().saturating_sub(4))
            .filter(|&t| {
                let around = &rises[t.saturating_sub(40)..(t + 40).min(rises.len())];
                let usual = around.iter().sum::<f32>() / around.len() as f32;
                let near = &rises[t.saturating_sub(3)..(t + 4).min(rises.len())];
                rises[t] > 0.04 * strong && rises[t] > 1.2 * usual && near.iter().all(|r| *r <= rises[t])
            })
            .collect()
    }

    /// For everything that begins, the `most` sounds that are most like it.
    fn guesses(&self, shape: &[f32], begins: &[usize], most: usize) -> Vec<Vec<Guess>> {
        const AROUND: isize = 1;
        // what is there, for each beginning and each shift, with the energy up to each piece
        let places: Vec<Vec<(Vec<f32>, Vec<f32>)>> = together(begins.len(), |i| {
            let quiet = quiet(shape, begins[i] as isize);
            (-AROUND..=AROUND)
                .map(|shift| {
                    let mut here = vec![0f32; FRAMES * BANDS];
                    for f in 0..FRAMES {
                        let t = begins[i] as isize + shift + f as isize - BEFORE as isize;
                        if t >= 0 && ((t as usize) + 1) * BANDS <= shape.len() {
                            (0..BANDS).for_each(|b| here[f * BANDS + b] = (shape[t as usize * BANDS + b] - quiet[b]).max(0.));
                        }
                    }
                    let mut sum = 0.;
                    let energy = here.chunks(BANDS).map(|r| {
                        sum += dot(r, r);
                        sum
                    });
                    let energy = energy.collect();
                    (here, energy)
                })
                .collect()
        });
        let all = together(self.templates.len(), |i| {
            let (sound, steps) = &self.templates[i];
            let mut best: Vec<Guess> = vec![Guess { alike: 0., sound: *sound, step: 0, start: 0, into: 0 }; begins.len()];
            for (step, t) in steps.iter().enumerate() {
                let Some(t) = t else { continue };
                let shape: Vec<f32> = t.shape.iter().map(|&v| v as f32 / 1000.).collect();
                for (best, (place, &at)) in best.iter_mut().zip(places.iter().zip(begins)) {
                    for (shift, (here, energy)) in (-AROUND..=AROUND).zip(place) {
                        let cos = dot(here, &shape) / energy[t.frames - 1].max(1e-12).sqrt();
                        // the longer a sound, the less by chance
                        let alike = -(1. - (cos * cos).min(0.9999)).ln() * (t.frames as f32 + 4.).sqrt();
                        if alike > best.alike {
                            *best = Guess { alike, sound: *sound, step, start: (at as isize + shift - t.sets_in as isize) * HOP as isize, into: t.sets_in * HOP };
                        }
                    }
                }
            }
            best
        });
        together(begins.len(), |b| {
            let mut here: Vec<Guess> = all.iter().map(|s| s[b]).filter(|g| g.alike > 0.).collect();
            here.sort_by(|a, b| b.alike.total_cmp(&a.alike));
            here.truncate(most);
            here
        })
    }
}

/// A recording as it is searched: both sides together, then each of them.
fn prepared(audio: &Audio) -> [Vec<f32>; 3] {
    let sides = together(2, |i| {
        let mut side = [vec![0.; FRONT], audio::resample([&audio.left, &audio.right][i], audio.rate, RATE)].concat();
        sharpen(&mut side);
        side
    });
    let whole = sides[0].iter().zip(&sides[1]).map(|(l, r)| (l + r) / 2.).collect();
    let [left, right] = sides.try_into().unwrap();
    [whole, left, right]
}

/// A sound's wave in the recording's rate, at a speed that is changed a little to fit.
struct Tuner {
    /// Without what the lower rate can't hold.
    low: Vec<f32>,
}

/// Takes off what is above the pitches of [`RATE`], at the rate [`FULL`].
fn lowered(sound: &[f32]) -> Vec<f32> {
    const HALF: usize = 24;
    thread_local! {
        static FILTER: Vec<f32> = (0..2 * HALF + 1).map(|i| i as f64 - HALF as f64).map(|t| {
            let angle = std::f64::consts::PI * t * 0.475;
            (if t == 0. { 0.475 } else { angle.sin() / (std::f64::consts::PI * t) } * (0.5 + 0.5 * (std::f64::consts::PI * t / (HALF + 1) as f64).cos())) as f32
        }).collect();
    }
    let padded = [vec![0.; HALF], sound.to_vec(), vec![0.; HALF]].concat();
    FILTER.with(|filter| (0..sound.len()).map(|i| dot(&padded[i..], filter)).collect())
}

impl Tuner {
    /// `most`: how many samples of the wave will be wanted.
    fn new(sound: &[f32], speed: f64, most: usize) -> Self {
        let need = ((most + 64) as f64 * speed * (FULL / RATE) as f64 * 1.05) as usize;
        let wave = faster(&sound[..sound.len().min(need)], speed);
        Self { low: lowered(&wave) }
    }

    /// The wave from `from` on, `length` samples or as many as there are, at `off` times the speed, begun a part of a
    /// sample `early`.
    fn wave(&self, off: f64, early: f64, from: usize, length: usize) -> Vec<f32> {
        let step = (FULL / RATE) as f64 * off;
        let start = (from.saturating_sub(1) as f64 * step) as usize;
        let ahead = from.saturating_sub(1) as f64 * step - start as f64;
        let part = &self.low[start.min(self.low.len())..self.low.len().min(start + ((length + 4) as f64 * step) as usize + 4)];
        // a sample earlier, for the sharpening
        let at = |i: usize| -> f32 {
            let place = ahead + (i as f64 + early) * step;
            let (k, f) = (place as usize, place.fract() as f32);
            if k + 1 >= part.len() {
                return 0.;
            }
            let (a, b, c, d) = (part[k.saturating_sub(1)], part[k], part[k + 1], part.get(k + 2).copied().unwrap_or(0.));
            b + 0.5 * f * (c - a + f * (2. * a - 5. * b + 4. * c - d + f * (3. * (b - c) + d - a)))
        };
        let count = length.min((self.low.len() as f64 / step) as usize - from.min((self.low.len() as f64 / step) as usize));
        let skip = usize::from(from > 0);
        let raw: Vec<f32> = (0..count + skip).map(at).collect();
        (skip..count + skip).map(|i| raw[i] - EMPHASIS * if i > 0 { raw[i - 1] } else { 0. }).collect()
    }
}

/// Transforms of the sizes that are needed.
struct Transforms(Vec<Fft>);

impl Transforms {
    fn new() -> Self {
        Self((0..=15).map(|b| Fft::new(1 << b)).collect())
    }

    fn size(length: usize) -> usize {
        length.next_power_of_two().min(1 << 15)
    }

    fn of(&self, sound: &[f32], size: usize) -> (Vec<f32>, Vec<f32>) {
        let mut re = sound[..sound.len().min(size)].to_vec();
        re.resize(size, 0.);
        let mut im = vec![0.; size];
        self.0[size.trailing_zeros() as usize].run(&mut re, &mut im);
        (re, im)
    }

    /// Divides a spectrum by how strong it is around each pitch, squared. Gives what it divided by.
    fn evened(&self, there: &mut (Vec<f32>, Vec<f32>)) -> Vec<f32> {
        let size = there.0.len();
        let mut sum = vec![0f32];
        (0..=size / 2).for_each(|k| sum.push(sum[k] + there.0[k] * there.0[k] + there.1[k] * there.1[k]));
        let least = sum[size / 2 + 1] / size as f32 * 1e-4 + 1e-12;
        let around = |k: usize| {
            let wide = (k / 8).max(4);
            let (a, b) = (k.saturating_sub(wide), (k + wide).min(size / 2));
            (sum[b + 1] - sum[a]) / (b - a + 1) as f32 + least
        };
        let less: Vec<f32> = (0..size).map(|k| 1. / around(k.min(size - k))).collect();
        there.0.iter_mut().zip(&mut there.1).zip(&less).for_each(|((re, im), l)| (*re, *im) = (*re * l, *im * l));
        less
    }

    /// The products of a wave with a sound at each of the first `count` places, and the wave's with itself. `there` and `less` are
    /// the evened transform of the sound.
    fn products(&self, there: &(Vec<f32>, Vec<f32>), less: &[f32], wave: &[f32], count: usize) -> (Vec<f32>, f32) {
        let size = there.0.len();
        let (wr, wi) = self.of(wave, size);
        let (mut re, mut im) = (vec![0f32; size], vec![0f32; size]);
        let mut power = 0.;
        for k in 0..size {
            re[k] = there.0[k] * wr[k] + there.1[k] * wi[k];
            im[k] = there.0[k] * wi[k] - there.1[k] * wr[k];
            power += (wr[k] * wr[k] + wi[k] * wi[k]) * less[k];
        }
        self.0[size.trailing_zeros() as usize].run(&mut re, &mut im);
        re.truncate(count);
        (re, power)
    }
}

/// How well a sound fits somewhere.
#[derive(Clone, Copy, Debug, Default)]
struct Fit {
    share: f32,
    /// Where it begins, in samples, and by what part of one it is earlier.
    start: isize,
    early: f64,
    speed: f64,
    volume: f32,
    proof: f32,
    sound: usize,
}

impl Ears {
    /// The guesses that fit wave by wave, the likeliest first.
    fn confirm(&self, turn: &Transforms, whole: &[f32], guesses: &[Guess]) -> Vec<Fit> {
        // first a short piece around where it sets in, at more pitches and places; what fits best then in full
        const SHORT: usize = 1200;
        const AHEAD: usize = 200;
        const REACH: usize = 900;
        const TOP: usize = 12;
        let here = |start: isize, length: usize| -> Vec<f32> { (0..length as isize).map(|i| usize::try_from(start + i).ok().and_then(|at| whole.get(at)).copied().unwrap_or(0.)).collect() };
        let mut first: Vec<Fit> = Vec::new();
        for g in guesses {
            let speed = speed(g.step);
            let tuner = Tuner::new(&self.sounds[g.sound], speed, (RATE + RATE / 4) as usize);
            let into = g.into.saturating_sub(AHEAD);
            let begin = g.start + into as isize - REACH as isize;
            let there = here(begin, SHORT + 2 * REACH);
            // every pitch counts by how little else there is at it
            let mut spectrum = turn.of(&there, Transforms::size(SHORT + 2 * REACH));
            let less = turn.evened(&mut spectrum);
            let energy = less.len() as f32;
            let mut best = Fit::default();
            for cents in (-9..=9).map(|c| c as f64 * 6.) {
                let off = 2f64.powf(cents / 1200.);
                let wave = tuner.wave(off, 0., into, SHORT);
                let (products, power) = turn.products(&spectrum, &less, &wave, 2 * REACH);
                if power < 1e-9 {
                    continue;
                }
                for (lag, v) in products.into_iter().enumerate() {
                    if v > 0. {
                        let share = v * v / power / energy;
                        if share > best.share {
                            best = Fit { share, start: begin + lag as isize - into as isize, speed: speed * off, volume: v / power, sound: g.sound, ..Fit::default() };
                        }
                    }
                }
            }
            first.push(best);
        }
        first.sort_by(|a, b| b.share.total_cmp(&a.share));
        first.truncate(TOP);
        let mut fits: Vec<Fit> = first.into_iter().filter(|f| f.share > 0.02).map(|f| self.exact(turn, whole, f)).collect();
        fits.sort_by(|a, b| b.proof.total_cmp(&a.proof));
        fits
    }

    /// The exact pitch and place of a sound that is known to be about there.
    fn exact(&self, turn: &Transforms, whole: &[f32], fit: Fit) -> Fit {
        let tuner = Tuner::new(&self.sounds[fit.sound], fit.speed, (LONGEST * RATE as f64) as usize);
        let mut now = fit;
        let (mut off, mut start) = (0f64, fit.start);
        // the longer the piece, the finer the steps
        for (length, step, reach, near) in [(4000, 1.2, 7, 60), (12000, 0.3, 5, 6), (30000, 0.1, 4, 2), (55000, 0.04, 3, 1)] {
            let mut best = (0f32, off, start);
            for cents in (-reach..=reach).map(|c| off + c as f64 * step) {
                let wave = tuner.wave(2f64.powf(cents / 1200.), 0., 0, length);
                let skip = (near - start).max(0) as usize;
                if skip >= wave.len() {
                    continue;
                }
                let power = dot(&wave, &wave);
                for at in start - near..=start + near {
                    let into = (-at).max(0) as usize;
                    let v = dot(&whole[(at.max(0) as usize).min(whole.len())..], &wave[into.min(wave.len())..]).max(0.);
                    if v * v / power > best.0 {
                        best = (v * v / power, cents, at);
                    }
                }
            }
            (off, start) = (best.1, best.2);
            if (length as f64) * fit.speed * (FULL / RATE) as f64 > self.sounds[fit.sound].len() as f64 {
                break;
            }
        }
        now.speed = fit.speed * 2f64.powf(off / 1200.);
        // it seldom begins right on a sample
        let gain = |start: isize, early: f64| -> f32 {
            let wave = tuner.wave(2f64.powf(off / 1200.), early, 0, 12000);
            let into = ((-start).max(0) as usize).min(wave.len());
            dot(&whole[(start.max(0) as usize).min(whole.len())..], &wave[into..]).max(0.).powi(2) / dot(&wave, &wave).max(1e-9)
        };
        let places = (-4..=4).map(|q: isize| (start + q.div_euclid(4) + isize::from(q.rem_euclid(4) > 0), (4 - q.rem_euclid(4)) as f64 % 4. / 4.));
        (now.start, now.early) = places.map(|p| (p, gain(p.0, p.1))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
        self.prove(turn, whole, &mut now);
        now
    }

    /// Finds for sounds what others are partly the same: at what speeds and places, seen from the sound itself.
    fn know_kin(&self, kin: &mut HashMap<usize, Vec<Fit>>, sounds: impl Iterator<Item = usize>) {
        let mut new: Vec<usize> = sounds.filter(|s| !kin.contains_key(s)).collect();
        new.sort_unstable();
        new.dedup();
        if new.is_empty() {
            return;
        }
        // all of them after each other, as one recording
        let waves = together(new.len(), |i| [self.wave(&Fit { sound: new[i], speed: 1., ..Fit::default() }), vec![0.; FRONT]].concat());
        let mut whole = vec![0f32; FRONT];
        let starts: Vec<usize> = waves.iter().map(|w| (whole.len(), whole.extend(w)).0).collect();
        let shape = self.shaper.shape(&whole, 0, whole.len() / HOP);
        let rises = rises(&shape);
        let begins: Vec<usize> = starts.iter().map(|s| s / HOP).map(|t| t..(t + RATE as usize / HOP).min(rises.len())).zip(&waves).map(|(r, w)| r.start..r.end.min(r.start + w.len().saturating_sub(FRONT) / HOP + 2)).map(|r| r.max_by(|&a, &b| rises[a].total_cmp(&rises[b])).unwrap_or(2)).collect();
        let guesses = self.guesses(&shape, &begins, 40);
        let turn = Transforms::new();
        let fits = together(new.len(), |i| self.confirm(&turn, &whole, &guesses[i]));
        for ((sound, start), mut fits) in new.into_iter().zip(starts).zip(fits) {
            fits.retain(|f| f.sound != sound && f.share > 0.2);
            fits.iter_mut().for_each(|f| f.start -= start as isize);
            kin.insert(sound, fits);
        }
    }

    /// Of sounds that fit at the same place, the one that leaves the least there, looked at in short pieces up to the end of all of them.
    /// After it those that leave about as little.
    fn nearest(&self, turn: &Transforms, whole: &[f32], fits: Vec<Fit>) -> Vec<Fit> {
        const PIECE: usize = 1024;
        const PARTS: usize = 8;
        if fits.len() == 1 {
            return fits;
        }
        let waves: Vec<Vec<f32>> = fits.iter().map(|f| self.wave(f)).collect();
        let from = fits.iter().map(|f| f.start).min().unwrap().max(0) as usize;
        let to = fits.iter().zip(&waves).map(|(f, w)| f.start + w.len() as isize).max().unwrap().clamp(from as isize, whole.len() as isize) as usize;
        let powers = |sound: &[f32]| -> Vec<f32> {
            let edge = |p: usize| (4. * (PIECE as f64 / 8.).powf(p as f64 / PARTS as f64)) as usize;
            sound.chunks(PIECE).flat_map(|c| {
                let (re, im) = turn.of(c, PIECE);
                (0..PARTS).map(move |p| (edge(p)..edge(p + 1)).map(|k| re[k] * re[k] + im[k] * im[k]).sum::<f32>()).collect::<Vec<_>>()
            }).collect()
        };
        let there = powers(&whole[from..to]);
        // what is far below the rest of the piece's sound says nothing
        let usual = there.iter().sum::<f32>() / there.len().max(1) as f32 * 1e-4 + 1e-9;
        let left = |i: usize| -> f32 {
            let mut rest = whole[from..to].to_vec();
            let (into, at) = ((from as isize - fits[i].start).max(0) as usize, (fits[i].start - from as isize).max(0) as usize);
            add(&mut rest[at..], &waves[i][into.min(waves[i].len())..], -fits[i].volume);
            powers(&rest).iter().zip(&there).map(|(r, t)| (r + 0.01 * t + usual).ln()).sum()
        };
        let left: Vec<f32> = (0..fits.len()).map(left).collect();
        let mut order: Vec<usize> = (0..fits.len()).collect();
        order.sort_by(|&a, &b| left[a].total_cmp(&left[b]));
        order.iter().filter(|&&i| left[i] < left[order[0]] + 4.).map(|&i| fits[i]).collect()
    }

    /// The wave of a fit.
    fn wave(&self, fit: &Fit) -> Vec<f32> {
        Tuner::new(&self.sounds[fit.sound], fit.speed, (LONGEST * RATE as f64) as usize).wave(1., fit.early, 0, (LONGEST * RATE as f64) as usize)
    }

    /// Works out how likely a sound is at a place, with every band for itself: what else is there may be strong in some of them only.
    fn prove(&self, turn: &Transforms, whole: &[f32], fit: &mut Fit) {
        const PARTS: usize = 14;
        let wave = self.wave(fit);
        let from = fit.start.max(0) as usize;
        let into = (-fit.start).max(0) as usize;
        if into >= wave.len() || from >= whole.len() {
            return;
        }
        let wave = &wave[into..];
        (fit.proof, fit.share) = (0., 0.);
        // the beginning alone may be clear, or only the whole of it
        let all = dot(wave, wave);
        for length in [1500, 5000, 14000, 32768] {
            let n = length.min(wave.len()).min(whole.len() - from);
            let size = Transforms::size(n);
            let ((xr, xi), (wr, wi)) = (turn.of(&whole[from..from + n], size), turn.of(&wave[..n], size));
            let pieces: Vec<f32> = wave[..n].chunks(64).map(|c| dot(c, c)).collect();
            let lasting = pieces.iter().sum::<f32>().powi(2) / pieces.iter().map(|p| p * p).sum::<f32>().max(1e-30) / pieces.len() as f32;
            // for each band: the energy there, the wave's and their product
            let edge = |p: usize| (size as f64 / RATE as f64 * 90. * 120f64.powf(p as f64 / PARTS as f64)) as usize;
            let mut parts = [(0f32, 0f32, 0f32, 0f32); PARTS];
            for (p, part) in parts.iter_mut().enumerate() {
                for k in edge(p)..edge(p + 1).min(size / 2) {
                    part.0 += xr[k] * xr[k] + xi[k] * xi[k];
                    part.1 += wr[k] * wr[k] + wi[k] * wi[k];
                    part.2 += xr[k] * wr[k] + xi[k] * wi[k];
                    part.3 += 1.;
                }
                // independent values: two for each bin, but only as many as the piece is long, and few in a pure tone or a click
                let squares: f32 = (edge(p)..edge(p + 1).min(size / 2)).map(|k| (wr[k] * wr[k] + wi[k] * wi[k]).powi(2)).sum();
                let filled = (2. * part.1 * part.1 / squares.max(1e-30) / part.3.max(1.)).min(1.) * lasting;
                part.3 *= 2. * n as f32 / size as f32 * filled;
            }
            // the volume that fits best where every band counts as much as it is free of other things
            let mut volume = (parts.iter().map(|p| p.2).sum::<f32>() / parts.iter().map(|p| p.1).sum::<f32>().max(1e-12)).clamp(0., 1.5);
            let rest = |p: &(f32, f32, f32, f32), v: f32| (p.0 - 2. * v * p.2 + v * v * p.1).max(p.0 * 1e-4).max(1e-12);
            for _ in 0..4 {
                let (a, b) = parts.iter().filter(|p| p.3 > 0.).map(|p| (p, p.3 / rest(p, volume))).fold((0., 0.), |(a, b), (p, w)| (a + w * p.2, b + w * p.1));
                // nothing is played louder than it is, but a video may be made louder
                volume = (a / f32::max(b, 1e-12)).clamp(0., 1.5);
            }
            let proof: f32 = parts.iter().filter(|p| p.3 > 0.).map(|p| p.3 / 2. * (p.0.max(1e-12) / rest(p, volume)).ln()).sum();
            let (there, left): (f32, f32) = (parts.iter().map(|p| p.0).sum(), parts.iter().map(|p| rest(p, volume)).sum());
            let share = 1. - left / there.max(1e-12);
            if proof > fit.proof && share > 0.004 {
                (fit.proof, fit.volume, fit.share) = (proof, volume, share);
            }
            if n < length || dot(&wave[..n], &wave[..n]) > 0.995 * all {
                break;
            }
        }
    }
}

/// Takes a fit out of a sound, or puts it back with `times` 1.
fn put(whole: &mut [f32], fit: &Fit, wave: &[f32], times: f32) {
    let from = (fit.start.max(0) as usize).min(whole.len());
    let into = ((-fit.start).max(0) as usize).min(wave.len());
    add(&mut whole[from..], &wave[into..], times * fit.volume);
}

/// Finds the game's sounds in a recording from one second to another. None if `progress` stopped it.
pub fn hear(audio: &Audio, ears: &Ears, (from, to): (f64, f64), progress: &(dyn Fn(f32) -> bool + Sync)) -> Option<Vec<Found>> {
    // by pieces, each with a little of what is beside it, for sounds that go on over their edges
    const PIECE: f64 = 30.;
    const BESIDE: f64 = 3.;
    let to = to.min(audio.left.len() as f64 / audio.rate as f64);
    let count = ((to - from) / PIECE).ceil().max(0.) as usize;
    let mut all = Vec::new();
    for i in 0..count {
        let start = from + i as f64 * PIECE;
        let end = (start + PIECE).min(to);
        let (first, last) = ((start - BESIDE).max(0.), end + BESIDE);
        let cut = |side: &[f32]| side[((first * audio.rate as f64) as usize).min(side.len())..((last * audio.rate as f64) as usize).min(side.len())].to_vec();
        let piece = Audio { rate: audio.rate, left: cut(&audio.left), right: cut(&audio.right) };
        let mut found = hear_piece(&piece, ears, 5, &|p| progress((i as f32 + p) / count as f32))?;
        found.iter_mut().for_each(|f| f.at += first);
        all.extend(found.into_iter().filter(|f| (i == 0 || f.at >= start) && (f.at < end)));
    }
    Some(all)
}

/// The same for a short recording as a whole. The more `passes`, the more of what is covered by other sounds is found.
pub fn hear_piece(audio: &Audio, ears: &Ears, passes: usize, progress: &(dyn Fn(f32) -> bool + Sync)) -> Option<Vec<Found>> {
    const GUESSES: usize = 30;
    let turn = Transforms::new();
    let [mut left, sides @ ..] = prepared(audio);
    let least = 25.;
    let mut taken: Vec<Taken> = Vec::new();
    let mut kin = HashMap::new();
    for pass in 0..passes {
        if !progress(pass as f32 / passes as f32) {
            return None;
        }
        let shape = ears.shaper.shape(&left, 0, left.len() / HOP);
        let begins = ears.begins(&shape);
        let guesses = ears.guesses(&shape, &begins, GUESSES);
        let mut fits: Vec<Fit> = together(begins.len(), |b| ears.confirm(&turn, &left, &guesses[b]).into_iter().next()).into_iter().flatten().filter(|f| f.proof > least).collect();
        fits.sort_by(|a, b| b.proof.total_cmp(&a.proof));
        // those near a likelier one wait until that is gone
        let mut now: Vec<Fit> = Vec::new();
        for f in fits {
            if now.iter().all(|n| n.start.abs_diff(f.start) > 1100) && taken.iter().all(|t| t.fit.sound != f.sound || t.fit.start.abs_diff(f.start) > 200) {
                now.push(f);
            }
        }
        if now.is_empty() {
            break;
        }
        // the game has many sounds that are made of each other: which of them is it?
        ears.know_kin(&mut kin, now.iter().map(|f| f.sound));
        let now = together(now.len(), |i| {
            let kin = kin[&now[i].sound].iter().map(|k| Fit { sound: k.sound, speed: now[i].speed * k.speed, start: now[i].start + (k.start as f64 / now[i].speed) as isize, ..now[i] });
            let all: Vec<Fit> = kin.filter(|k| (0.45..2.2).contains(&k.speed)).map(|k| ears.exact(&turn, &left, k)).filter(|k| k.proof > 0.3 * now[i].proof).chain([now[i]]).collect();
            let mut nearest = ears.nearest(&turn, &left, all).into_iter();
            let fit = nearest.next().unwrap();
            Taken { wave: ears.wave(&fit), fit, also: nearest.map(|f| f.sound).collect() }
        });
        for new in now {
            // what one of its kin left there is no other sound
            let same = |t: &Taken| t.fit.start.abs_diff(new.fit.start) < 60 && (t.fit.speed / new.fit.speed - 1.).abs() < 0.01 && (t.fit.sound == new.fit.sound || t.also.contains(&new.fit.sound) || kin[&t.fit.sound].iter().any(|k| k.sound == new.fit.sound));
            if !taken.iter().any(same) {
                put(&mut left, &new.fit, &new.wave, -1.);
                taken.push(new);
            }
        }
        // what stands beside others is weighed again without them
        for _ in 0..2 {
            for t in &mut taken {
                put(&mut left, &t.fit, &t.wave, 1.);
                ears.prove(&turn, &left, &mut t.fit);
                put(&mut left, &t.fit, &t.wave, -1.);
            }
        }
        taken.retain(|t| {
            let stays = t.fit.proof > least;
            if !stays {
                put(&mut left, &t.fit, &t.wave, 1.);
            }
            stays
        });
    }
    taken.sort_by_key(|t| t.fit.start);
    let volumes = together(2, |i| on_side(&sides[i], &taken));
    let found = taken.into_iter().enumerate().map(|(i, t)| {
        let (l, r) = (volumes[0][i], volumes[1][i]);
        let volume = l.max(r);
        Found { at: (t.fit.start - FRONT as isize) as f64 / RATE as f64, sound: t.fit.sound, also: t.also, pitch: t.fit.speed, volume, pan: (r - l) / volume.max(1e-9), proof: t.fit.proof, share: t.fit.share, sure: sure(&t.fit) }
    });
    // what is there by its loudest moments only, but not as a whole, isn't
    Some(found.filter(|f| f.volume > 0.).collect())
}

/// How often such a find is right: a curve through what was found in made-up recordings, half of them with real music behind.
fn sure(fit: &Fit) -> f32 {
    1. / (1. + (6.757 - 1.81 * fit.proof.max(1e-3).ln() - 0.983 * fit.share.max(0.001).ln()).exp())
}

/// A sound that was taken out of the recording.
struct Taken {
    fit: Fit,
    wave: Vec<f32>,
    /// Others that it could be as well.
    also: Vec<usize>,
}

/// How loud each sound is on one side, all of them together explaining it as well as they can.
fn on_side(side: &[f32], taken: &[Taken]) -> Vec<f32> {
    let mut left = side.to_vec();
    let mut fits: Vec<Fit> = taken.iter().map(|t| t.fit).collect();
    fits.iter().zip(taken).for_each(|(f, t)| put(&mut left, f, &t.wave, -1.));
    for _ in 0..4 {
        for (f, t) in fits.iter_mut().zip(taken) {
            put(&mut left, f, &t.wave, 1.);
            let (from, into) = (f.start.max(0) as usize, (-f.start).max(0) as usize);
            let (there, wave) = (&left[from.min(left.len())..], &t.wave[into.min(t.wave.len())..]);
            f.volume = (dot(there, wave) / dot(&wave[..wave.len().min(there.len())], wave).max(1e-9)).max(0.);
            put(&mut left, f, &t.wave, -1.);
        }
    }
    fits.iter().map(|f| f.volume).collect()
}
