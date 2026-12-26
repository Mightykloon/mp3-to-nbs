//! Finds the steady steps that music moves in, so that notes fall on a song's ticks.

use crate::transcribe::Music;
use std::f64::consts::TAU;

/// Ticks `rate` times a second, the first at `start` seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Grid {
    pub rate: f64,
    pub start: f64,
    /// False when no steady steps were found: then these are just Minecraft's own 20 ticks a second.
    pub steady: bool,
}

/// Minecraft's game ticks: nothing can be played faster.
pub const FASTEST: f64 = 20.;
const SLOWEST: f64 = 5.;

impl Grid {
    pub fn tick(&self, seconds: f64) -> u32 {
        ((seconds - self.start) * self.rate).round().max(0.) as u32
    }

    pub fn find(music: &Music) -> Self {
        // what begins together counts once, by how much it is
        let mut starts: Vec<(f64, f64)> = music.notes.iter().map(|n| (n.start, n.volume as f64)).chain(music.hits.iter().map(|h| (h.at, h.volume as f64))).collect();
        starts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut groups: Vec<(f64, f64)> = Vec::new();
        for (at, much) in starts {
            match groups.last_mut() {
                Some(g) if at - g.0 < 0.02 => *g = ((g.0 * g.1 + at * much) / (g.1 + much).max(1e-12), g.1 + much),
                _ => groups.push((at, much)),
            }
        }
        let first = groups.first().map_or(0., |g| g.0);
        let plain = Self { rate: FASTEST, start: first - (first * FASTEST).floor() / FASTEST, steady: false };
        if groups.len() < 8 {
            return plain;
        }
        // loud moments count more, but not so much that a few decide
        groups.iter_mut().for_each(|g| g.1 = g.1.max(0.).sqrt());
        let length = groups[groups.len() - 1].0 - first;
        let all: f64 = groups.iter().map(|g| g.1).sum();
        // how far the beginnings agree on where in a step they lie, 0 to 1, and where that is
        let agree = |rate: f64| {
            let (x, y) = groups.iter().fold((0., 0.), |(x, y), (at, much)| {
                let (sin, cos) = (TAU * rate * (at - first)).sin_cos();
                (x + much * cos, y + much * sin)
            });
            ((x * x + y * y).sqrt() / all, y.atan2(x) / TAU / rate)
        };
        // how much time a beginning is off, by the agreement: a slow grid agrees more easily than a fast one
        let off = |rate: f64, agree: f64| (-2. * agree.max(1e-9).ln()).sqrt() / TAU / rate;
        let step = 0.2 / length.max(10.);
        let count = ((FASTEST + 0.05 - SLOWEST) / step) as usize;
        // the same as `agree` at every rate: from one to the next, each beginning's angle turns by the same amount
        let angle = |rate: f64| groups.iter().map(|g| (TAU * rate * (g.0 - first)).sin_cos()).map(|(sin, cos)| (cos, sin)).collect::<Vec<_>>();
        let (mut now, turn) = (angle(SLOWEST), angle(step));
        let mut rates: Vec<(f64, f64)> = Vec::with_capacity(count + 1);
        for i in 0..=count {
            let (mut x, mut y) = (0., 0.);
            for ((z, turn), group) in now.iter_mut().zip(&turn).zip(&groups) {
                x += group.1 * z.0;
                y += group.1 * z.1;
                *z = (z.0 * turn.0 - z.1 * turn.1, z.0 * turn.1 + z.1 * turn.0);
            }
            rates.push((SLOWEST + i as f64 * step, (x * x + y * y).sqrt() / all));
        }
        let tops: Vec<(f64, f64)> = (1..rates.len() - 1).filter(|&i| rates[i].1 >= rates[i - 1].1 && rates[i].1 >= rates[i + 1].1 && rates[i].1 > 0.5).map(|i| (rates[i].0, off(rates[i].0, rates[i].1))).collect();
        let Some(least) = tops.iter().map(|t| t.1).min_by(f64::total_cmp) else { return plain };
        // the slowest that is about as exact as the best: a faster one only has empty ticks between
        let Some(&(rough, _)) = tops.iter().find(|t| t.1 < least * 1.25 + 0.002) else { return plain };
        if least > 0.016 {
            return plain;
        }
        let rate = (-20..=20).map(|i| rough + i as f64 * step / 20.).max_by(|a, b| agree(*a).0.total_cmp(&agree(*b).0)).unwrap_or(rough);
        let from = first + agree(rate).1;
        Self { rate, start: from - (from * rate).floor() / rate, steady: true }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcribe::Note;

    fn music(rate: f64, ticks: &[u32], shake: f64) -> Music {
        let mut z = 5u64;
        let mut noise = || {
            z = z.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((z >> 33) as f64 / (1u64 << 30) as f64 - 1.) * shake
        };
        let notes = ticks.iter().map(|&t| Note { start: 0.31 + t as f64 / rate + noise(), end: 0., pitch: 60, volume: 1., pan: 0. }).collect();
        Music { notes, hits: Vec::new(), seconds: 200. }
    }

    #[test]
    fn steady_music_gets_its_own_ticks() {
        for rate in [6.4, 8., 9.3333, 11.7, 20.] {
            let ticks: Vec<u32> = (0..900).filter(|t| t % 4 == 0 || t % 7 == 1 || t % 16 == 11).collect();
            let grid = Grid::find(&music(rate, &ticks, 0.012));
            assert!(grid.steady && (grid.rate - rate).abs() < 0.01, "{rate}: {grid:?}");
            let first = grid.tick(0.31);
            for t in ticks {
                assert_eq!(grid.tick(0.31 + t as f64 / rate) - first, t);
            }
        }
    }

    #[test]
    fn free_music_gets_the_games_ticks() {
        let mut at = 0.;
        let mut z = 3u64;
        let notes = (0..400)
            .map(|_| {
                z = z.wrapping_mul(6364136223846793005).wrapping_add(1);
                at += 0.1 + (z >> 33) as f64 / (1u64 << 31) as f64 * 0.5;
                Note { start: at, end: at, pitch: 60, volume: 1., pan: 0. }
            })
            .collect();
        let grid = Grid::find(&Music { notes, hits: Vec::new(), seconds: 200. });
        assert!(!grid.steady && grid.rate == 20., "{grid:?}");
        assert_eq!(Grid::find(&Music::default()).rate, 20.);
    }
}
