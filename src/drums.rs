//! Finds drum hits: moments when the sound jumps up over a wide range at once. The note network hears only pitches.

use crate::model::{HOP, RATE};
use std::f32::consts::PI;

const SIZE: usize = 1024;
/// The edges of the bands, in hertz.
const EDGES: [f32; 9] = [25., 100., 200., 400., 800., 1600., 3200., 6000., 11000.];
const BANDS: usize = EDGES.len() - 1;
pub const CLUES: usize = 3 * BANDS + 2;

/// A moment at which drums may be hit, and what speaks for each kind.
#[derive(Clone, Debug)]
pub struct Moment {
    pub at: f64,
    /// How much power it brings in each band.
    pub power: [f32; BANDS],
    pub clues: [f32; CLUES],
}

/// `pitched` holds for each frame how surely a note begins, once for the low keys and once for the others.
pub fn moments(mono: &[f32], pitched: &[[f32; 2]]) -> Vec<Moment> {
    let bands = bands(mono);
    let db = |t: usize, b: usize| 10. * (bands[t.min(bands.len() - 1)][b] + 1e-9).log10();
    let frames = bands.len();
    let jump = |t: usize| (0..BANDS).map(|b| (db(t, b) - db(t.saturating_sub(2), b)).clamp(0., 30.)).sum::<f32>();
    let jumps: Vec<f32> = (0..frames).map(jump).collect();
    let mut loud = vec![0f64; frames + 1];
    for t in 0..frames {
        loud[t + 1] = loud[t] + bands[t].iter().sum::<f32>() as f64;
    }
    let mut out = Vec::new();
    for t in 1..frames.saturating_sub(1) {
        if jumps[t] < 12. || jumps[t] <= jumps[t - 1] || jumps[t] < jumps[t + 1] {
            continue;
        }
        let (from, to) = (t.saturating_sub(86), (t + 86).min(frames));
        let around = 10. * (((loud[to] - loud[from]) / (to - from) as f64) as f32 + 1e-9).log10();
        let mut clues = [0f32; CLUES];
        let mut power = [0f32; BANDS];
        for b in 0..BANDS {
            let (before, now, later) = (db(t.saturating_sub(2), b), db(t + 1, b), db(t + 7, b));
            clues[b] = (now - before).clamp(-10., 40.) / 10.;
            clues[BANDS + b] = (now - around).clamp(-60., 10.) / 15.;
            clues[2 * BANDS + b] = (now - later).clamp(-10., 40.) / 10.;
            power[b] = (bands[(t + 1).min(frames - 1)][b] - bands[t.saturating_sub(2)][b]).max(0.);
        }
        for (i, clue) in clues[3 * BANDS..].iter_mut().enumerate() {
            *clue = (t.saturating_sub(2)..(t + 4).min(pitched.len())).map(|t| pitched[t][i]).fold(0., f32::max) * 2. - 1.;
        }
        out.push(Moment { at: (t * HOP) as f64 / RATE as f64, power, clues });
    }
    out
}

/// The power in each band, for every frame.
fn bands(mono: &[f32]) -> Vec<[f32; BANDS]> {
    let window: Vec<f32> = (0..SIZE).map(|i| 0.5 - 0.5 * (2. * PI * (i as f32 + 0.5) / SIZE as f32).cos()).collect();
    let turns: Vec<(f32, f32)> = (0..SIZE / 2).map(|i| (-2. * PI * i as f32 / SIZE as f32).sin_cos()).map(|(s, c)| (c, s)).collect();
    let band: Vec<Option<usize>> = (0..SIZE / 2).map(|i| i as f32 * RATE as f32 / SIZE as f32).map(|f| (0..BANDS).find(|&b| f >= EDGES[b] && f < EDGES[b + 1])).collect();
    let mut wave = vec![(0f32, 0f32); SIZE];
    (0..mono.len() / HOP + 1)
        .map(|t| {
            for (i, w) in wave.iter_mut().enumerate() {
                let at = (t * HOP + i).checked_sub(SIZE / 2);
                *w = (at.and_then(|a| mono.get(a)).copied().unwrap_or(0.) * window[i], 0.);
            }
            fourier(&mut wave, &turns);
            let mut out = [0f32; BANDS];
            for (w, b) in wave.iter().zip(&band) {
                if let Some(b) = b {
                    out[*b] += (w.0 * w.0 + w.1 * w.1) * (4. / (SIZE * SIZE) as f32);
                }
            }
            out
        })
        .collect()
}

/// The fast Fourier transform, in place, for a length that is a power of two.
fn fourier(x: &mut [(f32, f32)], turns: &[(f32, f32)]) {
    let n = x.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            x.swap(i, j);
        }
    }
    let mut size = 2;
    while size <= n {
        for part in x.chunks_exact_mut(size) {
            let (low, high) = part.split_at_mut(size / 2);
            for (k, (a, b)) in low.iter_mut().zip(high).enumerate() {
                let (c, s) = turns[k * (n / size)];
                let turned = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                *b = (a.0 - turned.0, a.1 - turned.1);
                *a = (a.0 + turned.0, a.1 + turned.1);
            }
        }
        size *= 2;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_is_in_its_band_with_its_power() {
        let tone: Vec<f32> = (0..RATE).map(|i| (2. * PI * 1000. * i as f32 / RATE as f32).sin()).collect();
        let at = bands(&tone)[40];
        assert!((at.iter().sum::<f32>() - at[4]).abs() < 1e-4 && at[4] > 0.3, "{at:?}");
    }
}
