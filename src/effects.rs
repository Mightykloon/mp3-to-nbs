//! The game's other sounds, which songs use as instruments of their own: fireworks, anvils, explosions, whatever there is. Tells
//! which of them are in a recording, by what the note blocks leave unexplained.

use crate::audio;
use crate::signal::{Fft, add, dot, faster, together};
use crate::sounds::{Library, RATE as FULL};
use std::path::PathBuf;

/// How much of a sound's beginning is compared, in samples at the rate of the search.
const LENGTH: usize = 2048;
const SIZE: usize = 4096;
/// How far from a strike its sounds may begin.
const AWAY: usize = 48;
const KEYS: usize = 25;

/// One of the game's sounds.
#[derive(Clone, Debug)]
pub struct Effect {
    /// Its file, as Note Block Studio names it: "minecraft/random/orb.ogg".
    pub file: String,
    /// At [`FULL`].
    pub sound: Vec<f32>,
}

/// Finds the sounds that explain what is `left` at `places` (samples at `rate`). `cents` tells how far off each key is, `shape` does to
/// a wave what was done to the recording.
pub fn find(left: &[f32], places: &[usize], library: &Library, cents: &[f32], rate: u32, shape: &(dyn Fn(&[f32]) -> Vec<f32> + Sync), most: usize) -> Vec<Effect> {
    let fft = Fft::new(SIZE);
    let mut here: Vec<Vec<f32>> = places.iter().filter(|&&p| p >= AWAY && p + SIZE < left.len()).map(|&p| left[p - AWAY..p - AWAY + SIZE].to_vec()).collect();
    if here.len() < 3 {
        return Vec::new();
    }
    let all: Vec<(String, PathBuf)> = library.others();
    let loaded: Vec<Option<Vec<f32>>> = together(all.len(), |i| {
        let audio = audio::read(&all[i].1).ok()?;
        let mut sound = audio::resample(&audio.left, audio.rate, FULL);
        sound.truncate(3 * FULL as usize);
        (sound.len() > 400).then_some(sound)
    });
    let wave = |i: usize, key: usize| -> Option<Vec<f32>> {
        let sound = loaded[i].as_ref()?;
        let speed = 2f64.powf((key as f64 - 12.) / 12. + cents[key] as f64 / 1200.);
        let need = (LENGTH as f64 * FULL as f64 / rate as f64 * speed) as usize + 200;
        let mut wave = shape(&audio::resample(&faster(&sound[..sound.len().min(need)], speed), FULL, rate));
        wave.truncate(LENGTH);
        (dot(&wave, &wave) > 1e-9).then_some(wave)
    };
    let spectrum = |x: &[f32]| {
        let (mut re, mut im) = (x.to_vec(), vec![0f32; SIZE]);
        re.resize(SIZE, 0.);
        fft.run(&mut re, &mut im);
        (re, im)
    };
    // the best key of a sound at a place: (share of what is there, key, lag, volume)
    let look = |spectra: &[(Vec<f32>, Vec<f32>)], energy: &[f32], i: usize| -> Vec<(f32, usize, usize, f32)> {
        let mut best = vec![(0f32, 0, 0, 0f32); spectra.len()];
        for key in 0..KEYS {
            let Some(wave) = wave(i, key) else { continue };
            let power = dot(&wave, &wave);
            let (wr, wi) = spectrum(&wave);
            for pair in (0..spectra.len()).step_by(2) {
                // two places in one transform: one in the real part, one in the imaginary
                let (ar, ai) = &spectra[pair];
                let none = (Vec::new(), Vec::new());
                let (br, bi) = spectra.get(pair + 1).unwrap_or(&none);
                let (mut re, mut im) = (vec![0f32; SIZE], vec![0f32; SIZE]);
                for k in 0..SIZE {
                    let (pr, pi) = (ar[k] * wr[k] + ai[k] * wi[k], ai[k] * wr[k] - ar[k] * wi[k]);
                    let (qr, qi) = if br.is_empty() { (0., 0.) } else { (br[k] * wr[k] + bi[k] * wi[k], bi[k] * wr[k] - br[k] * wi[k]) };
                    // conjugated, for a forward transform to be the inverse one
                    (re[k], im[k]) = (pr - qi, -(pi + qr));
                }
                fft.run(&mut re, &mut im);
                for lag in 0..2 * AWAY {
                    for (j, v) in [(pair, re[lag]), (pair + 1, -im[lag])] {
                        let v = v / SIZE as f32;
                        if j < best.len() && v > 0. {
                            let share = v * v / power / energy[j];
                            if share > best[j].0 {
                                best[j] = (share, key, lag, v / power);
                            }
                        }
                    }
                }
            }
        }
        best
    };
    let measure = |here: &[Vec<f32>]| -> (Vec<(Vec<f32>, Vec<f32>)>, Vec<f32>) { (here.iter().map(|h| spectrum(h)).collect(), here.iter().map(|h| dot(&h[AWAY..AWAY + LENGTH], &h[AWAY..AWAY + LENGTH]).max(1e-9)).collect()) };
    // sure is what explains a good part of several places: chance gives any sound a few hundredths
    let worth = |found: &[(f32, usize, usize, f32)]| found.iter().map(|f| (f.0 - 0.12).max(0.)).sum::<f32>();
    let (spectra, energy) = measure(&here);
    let first = together(all.len(), |i| if loaded[i].is_some() { worth(&look(&spectra, &energy, i)) } else { 0. });
    let mut open: Vec<usize> = (0..all.len()).filter(|&i| first[i] > 0.3).collect();
    open.sort_by(|&a, &b| first[b].total_cmp(&first[a]));
    open.truncate(150);
    let mut chosen = Vec::new();
    while chosen.len() < most && !open.is_empty() {
        let (spectra, energy) = measure(&here);
        let found = together(open.len(), |o| look(&spectra, &energy, open[o]));
        let (o, value) = (0..open.len()).map(|o| (o, worth(&found[o]))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
        let clear = found[o].iter().filter(|f| f.0 > 0.25).count();
        if std::env::var_os("SHOW").is_some() {
            eprintln!("effect {} worth {value:.2} clear at {clear} of {} (best {:.2})", all[open[o]].0, here.len(), found[o].iter().map(|f| f.0).fold(0., f32::max));
        }
        if value < 0.6 || clear < 2 {
            break;
        }
        let i = open.remove(o);
        for (here, &(share, key, lag, volume)) in here.iter_mut().zip(&found[o]) {
            if share > 0.12 && let Some(wave) = wave(i, key) {
                add(&mut here[lag..], &wave, -volume);
            }
        }
        chosen.push(Effect { file: all[i].0.clone(), sound: loaded[i].clone().unwrap() });
    }
    chosen
}
