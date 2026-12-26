//! Small networks (one hidden layer) that weigh the clues for and against something. They were trained on songs whose notes are
//! known; model/judges.f32 holds their weights: the one for notes, then those for kicks, snares and hats.

use crate::{drums, transcribe};

pub const UNITS: usize = 16;

/// How many weights a judge of so many clues has.
pub const fn size(clues: usize) -> usize {
    (clues + 1) * UNITS + UNITS + 1
}

pub struct Judges {
    all: Vec<f32>,
}

impl Judges {
    pub fn new(all: Vec<f32>) -> Self {
        assert_eq!(all.len(), size(transcribe::CLUES) + 3 * size(drums::CLUES));
        Self { all }
    }

    pub fn load() -> Self {
        Self::new(include_bytes!("../model/judges.f32").chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
    }

    pub fn note(&self, clues: &[f32; transcribe::CLUES]) -> f32 {
        likely(&self.all[..size(transcribe::CLUES)], clues)
    }

    pub fn drum(&self, which: usize, clues: &[f32; drums::CLUES]) -> f32 {
        likely(&self.all[size(transcribe::CLUES)..][which * size(drums::CLUES)..][..size(drums::CLUES)], clues)
    }
}

/// How likely it is, from 0 to 1.
pub fn likely(weights: &[f32], clues: &[f32]) -> f32 {
    let (hidden, top) = weights.split_at((clues.len() + 1) * UNITS);
    let mut sum = top[UNITS];
    for (unit, top) in hidden.chunks_exact(clues.len() + 1).zip(top) {
        sum += top * (unit[clues.len()] + clues.iter().zip(unit).map(|(c, w)| c * w).sum::<f32>()).tanh();
    }
    1. / (1. + (-sum).exp())
}
