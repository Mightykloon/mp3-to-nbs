//! The game's other sounds, which songs use as instruments of their own: fireworks, anvils, explosions, whatever there is. Tells
//! which of them are in a recording of a song, by listening closely to some pieces of it.

use crate::audio::Audio;
use crate::ears::{Ears, hear_piece};
use crate::sounds::ORB_FILE;

/// How many pieces are listened to and how long they are, in seconds.
const PIECES: usize = 3;
const LONG: f64 = 10.;
/// How often each is listened to again without what was found: sounds that begin together hide each other.
const PASSES: usize = 6;

/// One of the game's sounds.
#[derive(Clone, Debug)]
pub struct Effect {
    /// Its file, as Note Block Studio names it: "minecraft/random/glass1.ogg".
    pub file: String,
    pub sound: Vec<f32>,
}

pub enum Found {
    Effects(Vec<Effect>),
    /// There aren't even note blocks in it.
    NoNotes,
    Stopped,
}

/// Finds which sounds a song plays beside its notes. `rest`: this is only what is left of one, so there needn't be notes in it.
pub fn find(audio: &Audio, ears: &Ears, rest: bool, progress: &(dyn Fn(f32) -> bool + Sync)) -> Found {
    let seconds = audio.left.len() as f64 / audio.rate as f64;
    // from all over it, but not its very beginning and end
    let pieces: Vec<Audio> = (0..PIECES)
        .map(|i| (seconds - LONG).max(0.) * (i as f64 + 0.5) / PIECES as f64)
        .take(if seconds < 2. * LONG { 1 } else { PIECES })
        .map(|from| {
            let part = |side: &[f32]| side[(from * audio.rate as f64) as usize..(((from + LONG) * audio.rate as f64) as usize).min(side.len())].to_vec();
            Audio { rate: audio.rate, left: part(&audio.left), right: part(&audio.right) }
        })
        .collect();
    // for each sound how often it was heard and how surely in all
    let mut heard: Vec<(usize, usize, f32)> = Vec::new();
    let (mut notes, mut quiet) = (0, 0);
    for (i, piece) in pieces.iter().enumerate() {
        let Some(found) = hear_piece(piece, ears, PASSES, &|p| progress((i as f32 + p) / pieces.len() as f32)) else { return Found::Stopped };
        // other music has hardly anything that is exactly like a sound of the game
        let clear = found.iter().filter(|f| f.sure > 0.8).count();
        if clear < 4 && !rest {
            quiet += 1;
            if quiet == 2 || pieces.len() == 1 {
                return Found::NoNotes;
            }
        }
        if crate::lab::num("SHOW", 0.) > 0. {
            eprintln!("heard {clear} clear sounds of {}", found.len());
            if crate::lab::num("SHOW", 0.) > 1. {
                found.iter().for_each(|f| eprintln!("  {:.3} {} key {:.2} volume {:.2} proof {:.0} share {:.2} sure {:.2}", f.at + (seconds - LONG).max(0.) * (i as f64 + 0.5) / PIECES as f64 - 0.4, ears.files(f.sound)[0], 45. + 12. * f.pitch.log2(), f.volume, f.proof, f.share, f.sure));
            }
        }
        for f in found.iter().filter(|f| f.sure > 0.8) {
            let key = 12. * f.pitch.log2();
            let note = ears.files(f.sound).iter().any(|file| file.starts_with("minecraft/note/") || file.starts_with("note ") || file == ORB_FILE);
            if note {
                notes += 1;
            }
            // on a key of a note block, about
            if note || f.sure < 0.9 || (key - key.round()).abs() > 0.35 || key.abs() > 12.4 {
                continue;
            }
            match heard.iter_mut().find(|h| h.0 == f.sound) {
                Some(h) => (h.1, h.2) = (h.1 + 1, h.2 + f.proof),
                None => heard.push((f.sound, 1, f.proof)),
            }
        }
    }
    if crate::lab::num("SHOW", 0.) > 0. {
        eprintln!("heard {notes} notes in {} pieces", pieces.len());
    }
    // once may be by chance, unless it is beyond doubt
    heard.retain(|h| h.1 >= 2 || h.2 > 1000.);
    heard.sort_by(|a, b| b.2.total_cmp(&a.2));
    heard.truncate(8);
    // loud other sounds may hide the notes: those show without them
    if !rest && notes < pieces.len() && heard.iter().map(|h| h.1).sum::<usize>() < 4 * pieces.len() {
        return Found::NoNotes;
    }
    if crate::lab::num("SHOW", 0.) > 0. {
        heard.iter().for_each(|h| eprintln!("effect {:?} {} times, proof {:.0}", ears.files(h.0), h.1, h.2));
    }
    Found::Effects(heard.iter().map(|h| Effect { file: ears.files(h.0)[0].clone(), sound: ears.sound(h.0).to_vec() }).collect())
}
