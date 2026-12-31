//! Writes Note Block Studio songs (.nbs, version 5 of the format: noteblock.studio's own).

use crate::sounds::{BELL, INSTRUMENTS};
use crate::tempo::Grid;
use crate::transcribe::{Drum, Music};
use std::collections::BTreeMap;

/// A note block that sounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub tick: u32,
    /// Its place in [`INSTRUMENTS`], which is its number in the format, or from their count on that of a sound of the song's own.
    pub instrument: u8,
    /// 45 is a note block's middle.
    pub key: u8,
    /// 0 to 1.
    pub volume: f32,
    /// From left (-1) to right (1).
    pub pan: f32,
}

const HARP: usize = 0;
const BASS: usize = 1;
const KICK: usize = 2;
const SNARE: usize = 3;
const CLICK: usize = 4;
const GUITAR: usize = 5;

pub const MIDDLE: i32 = 45;
/// A note block reaches an octave to both sides of its middle.
const REACH: i32 = 12;

/// The drums and the others, for counting.
pub fn is_drum(instrument: u8) -> bool {
    INSTRUMENTS.get(instrument as usize).is_some_and(|i| i.middle.is_none())
}

/// The instrument that plays a pitch, and the key: always one that a note block has.
fn placed(pitch: u8) -> (usize, u8) {
    let instrument = match pitch {
        0..42 => BASS,
        42..54 => GUITAR,
        54..=78 => HARP,
        _ => BELL,
    };
    let mut from = pitch as i32 - INSTRUMENTS[instrument].middle.map_or(MIDDLE, i32::from);
    while from < -REACH {
        from += 12;
    }
    while from > REACH {
        from -= 12;
    }
    (instrument, (MIDDLE + from) as u8)
}

/// Finds instruments and keys for music that wasn't played on note blocks.
pub fn arrange(music: &Music, grid: &Grid) -> Vec<Block> {
    let notes = music.notes.iter().map(|n| (n.start, placed(n.pitch), n.volume, n.pan));
    let hits = music.hits.iter().map(|h| {
        let instrument = match h.drum {
            Drum::Kick => KICK,
            Drum::Snare => SNARE,
            Drum::Hat => CLICK,
        };
        (h.at, (instrument, MIDDLE as u8), h.volume, h.pan)
    });
    notes.chain(hits).map(|(at, (instrument, key), volume, pan)| Block { tick: grid.tick(at), instrument: instrument as u8, key, volume, pan }).collect()
}

/// The bytes of an .nbs file, and how many notes and how many drum hits are in it. `own` are the files of the song's own sounds.
pub fn write(blocks: &[Block], rate: f64, title: &str, own: &[String]) -> (Vec<u8>, usize, usize) {
    // only those that are heard get into the file, numbered anew
    let heard: Vec<usize> = (0..own.len()).filter(|i| blocks.iter().any(|b| b.instrument as usize == INSTRUMENTS.len() + i)).collect();
    // the instruments in the order of their layers: melodies on top, basses and drums at the bottom
    const ORDER: [u8; INSTRUMENTS.len()] = [0, 15, 13, 14, 10, 6, 11, 7, 8, 9, 5, 1, 12, 2, 3, 4];
    // by tick and instrument; what falls onto the same block twice sounds once, at the louder volume
    let order: Vec<u8> = ORDER.into_iter().chain((0..heard.len()).map(|i| (INSTRUMENTS.len() + i) as u8)).collect();
    let mut ticks: BTreeMap<u32, Vec<Vec<Block>>> = BTreeMap::new();
    for b in blocks {
        let number = (b.instrument as usize).checked_sub(INSTRUMENTS.len()).map_or(Some(b.instrument as usize), |i| Some(INSTRUMENTS.len() + heard.iter().position(|h| *h == i)?));
        let Some(number) = number else { continue };
        let same = &mut ticks.entry(b.tick.min(u16::MAX as u32 - 1)).or_insert_with(|| vec![Vec::new(); order.len()])[number];
        match same.iter_mut().find(|s| s.key == b.key) {
            Some(s) => s.volume = s.volume.max(b.volume),
            None => same.push(*b),
        }
    }

    // every instrument has as many layers as it ever plays notes at once
    let wide: Vec<usize> = order.iter().map(|&i| ticks.values().map(|t| t[i as usize].len()).max().unwrap_or(0)).collect();
    let layers: usize = wide.iter().sum();
    let mut out = Out(Vec::new());
    out.short(0);
    out.0.extend([5, INSTRUMENTS.len() as u8]);
    out.short(ticks.keys().last().copied().unwrap_or(0) as u16);
    out.short(layers as u16);
    out.text(title);
    out.text("");
    out.text("");
    out.text("Made from a recording by mp3-to-nbs");
    out.short((rate * 100.).round() as u16);
    // no autosave (every 10 minutes otherwise), 4/4 time
    out.0.extend([0, 10, 4]);
    // minutes worked, clicks and blocks placed or removed: none by hand
    out.0.extend([0; 5 * 4]);
    out.text("");
    // no loop, from the start, endless
    out.0.extend([0, 0]);
    out.short(0);

    let (mut notes, mut drums) = (0, 0);
    let mut last = -1i64;
    for (&tick, by) in &ticks {
        out.short((tick as i64 - last) as u16);
        last = tick as i64;
        let mut above = -1i64;
        let mut first = 0;
        for (&instrument, &wide) in order.iter().zip(&wide) {
            for (i, b) in by[instrument as usize].iter().enumerate() {
                let layer = (first + i) as i64;
                out.short((layer - above) as u16);
                above = layer;
                let volume = (b.volume * 100.).round().clamp(1., 100.) as u8;
                let pan = (100. + b.pan * 100.).round().clamp(0., 200.) as u8;
                out.0.extend([instrument, b.key, volume, pan]);
                out.short(0);
                *(if is_drum(instrument) { &mut drums } else { &mut notes }) += 1;
            }
            first += wide;
        }
        out.short(0);
    }
    out.short(0);
    // "minecraft/random/orb.ogg" is "orb"
    let short = |file: &str| file.rsplit('/').next().unwrap_or(file).trim_end_matches(".ogg").replace('_', " ");
    let names: Vec<String> = INSTRUMENTS.iter().map(|i| i.name.to_string()).chain(heard.iter().map(|&i| short(&own[i]))).collect();
    for (&instrument, &wide) in order.iter().zip(&wide) {
        let name = names[instrument as usize].as_str();
        for i in 0..wide {
            out.text(&if wide > 1 { format!("{name} {}", i + 1) } else { name.into() });
            // not locked, full volume, in the middle
            out.0.extend([0, 100, 100]);
        }
    }
    // the song's own sounds: name, file, its key and that the piano shows it
    out.0.push(heard.len() as u8);
    for &i in &heard {
        out.text(&short(&own[i]));
        out.text(&own[i]);
        out.0.extend([MIDDLE as u8, 1]);
    }
    (out.0, notes, drums)
}

struct Out(Vec<u8>);

impl Out {
    fn short(&mut self, v: u16) {
        self.0.extend(v.to_le_bytes());
    }

    /// Note Block Studio reads one byte for each letter, so others than Latin ones are left out.
    fn text(&mut self, s: &str) {
        let plain: Vec<u8> = s.chars().map(|c| if (' '..='~').contains(&c) { c as u8 } else { b'?' }).collect();
        self.0.extend((plain.len() as u32).to_le_bytes());
        self.0.extend(plain);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcribe::{Hit, Note};

    #[test]
    fn every_pitch_is_one_that_a_note_block_has() {
        for pitch in 21..=108u8 {
            let (instrument, key) = placed(pitch);
            assert!((33..=57).contains(&key), "{pitch}");
            let sounds = key as i32 - MIDDLE + INSTRUMENTS[instrument].middle.unwrap() as i32;
            assert_eq!((sounds - pitch as i32) % 12, 0);
            if (30..=102).contains(&pitch) {
                assert_eq!(sounds, pitch as i32);
            }
        }
    }

    #[test]
    fn the_bytes_are_those_of_the_format() {
        let note = |start, pitch, volume| Note { start, end: start + 1., pitch, volume, pan: -0.5 };
        // two notes that fall onto the same block become one
        let music = Music { notes: vec![note(0., 66, 1.), note(0.01, 66, 0.5), note(0., 78, 0.5), note(0.3, 40, 1.)], hits: vec![Hit { at: 0.3, drum: Drum::Snare, volume: 1., pan: 0. }], seconds: 1. };
        let blocks = arrange(&music, &Grid { rate: 10., start: 0., steady: true });
        let (bytes, notes, drums) = write(&blocks, 10., "A\u{e9}", &[]);
        assert_eq!((notes, drums), (3, 1));
        let head = [0, 0, 5, 16, 3, 0, 4, 0, 2, 0, 0, 0, b'A', b'?'];
        assert_eq!(bytes[..head.len()], head);
        let body = [1u8, 0, 1, 0, 0, 45, 100, 50, 0, 0, 1, 0, 0, 57, 50, 50, 0, 0, 0, 0, 3, 0, 3, 0, 1, 43, 100, 50, 0, 0, 1, 0, 3, 45, 100, 100, 0, 0, 0, 0, 0, 0, 6, 0, 0, 0, b'H'];
        assert!(bytes.windows(body.len()).any(|w| w == body), "{bytes:?}");
        assert_eq!(bytes.last(), Some(&0));
    }
}
