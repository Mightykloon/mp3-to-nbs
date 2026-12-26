//! Writes standard MIDI files, with the notes on a piano and the drums on channel 10.

use crate::tempo::Grid;
use crate::transcribe::{Drum, Music};

/// MIDI's own steps in a beat.
const BEAT: f64 = 480.;

pub fn write(music: &Music, grid: &Grid, title: &str) -> Vec<u8> {
    // as many ticks to a beat as give an ordinary tempo
    let per_beat = [2., 4., 8.].into_iter().find(|n| (60. ..180.).contains(&(grid.rate * 60. / n))).unwrap_or(4.);
    let step = BEAT / per_beat;
    let at = |seconds: f64| {
        let ticks = (seconds - grid.start) * grid.rate;
        ((if grid.steady { ticks.round() } else { ticks }) * step).round().max(0.) as u32
    };
    let loud = |v: f32| (20. + v * 107.).round().clamp(1., 127.) as u8;

    let mut head = Track::default();
    head.event(0, &[0xFF, 0x03, title.len().min(127) as u8]);
    head.bytes.extend(&title.as_bytes()[..title.len().min(127)]);
    let beat = (per_beat / grid.rate * 1e6).round() as u32;
    head.event(0, &[0xFF, 0x51, 3, (beat >> 16) as u8, (beat >> 8) as u8, beat as u8]);

    // a key can't be struck while it is still held: the first note ends there
    let mut notes: Vec<(u32, u32, u8, u8)> = music.notes.iter().map(|n| (at(n.start), at(n.end), n.pitch, loud(n.volume))).collect();
    notes.sort_unstable();
    let mut events: Vec<(u32, u8, [u8; 3])> = Vec::new();
    for (i, &(from, to, key, volume)) in notes.iter().enumerate() {
        let next = notes[i + 1..].iter().find(|n| n.2 == key).map_or(u32::MAX, |n| n.0);
        if next == from {
            continue;
        }
        events.push((from, 1, [0x90, key, volume]));
        events.push((to.max(from + step as u32 / 2).min(next), 0, [0x80, key, 0]));
    }
    let mut hits: Vec<(u32, u8, [u8; 3])> = Vec::new();
    for h in &music.hits {
        let key = match h.drum {
            Drum::Kick => 36,
            Drum::Snare => 38,
            Drum::Hat => 42,
        };
        hits.push((at(h.at), 1, [0x99, key, loud(h.volume)]));
        hits.push((at(h.at) + step as u32 / 2, 0, [0x89, key, 0]));
    }

    let mut tracks = vec![head];
    for mut events in [events, hits] {
        if events.is_empty() {
            continue;
        }
        events.sort_unstable();
        let mut track = Track::default();
        for (at, _, event) in events {
            track.event(at, &event);
        }
        tracks.push(track);
    }
    let mut out = b"MThd\0\0\0\x06\0\x01".to_vec();
    out.extend((tracks.len() as u16).to_be_bytes());
    out.extend((BEAT as u16).to_be_bytes());
    for mut track in tracks {
        let end = track.at;
        track.event(end, &[0xFF, 0x2F, 0]);
        out.extend(b"MTrk");
        out.extend((track.bytes.len() as u32).to_be_bytes());
        out.extend(track.bytes);
    }
    out
}

#[derive(Default)]
struct Track {
    at: u32,
    bytes: Vec<u8>,
}

impl Track {
    fn event(&mut self, at: u32, event: &[u8]) {
        let wait = at - self.at;
        self.at = at;
        // seven bits to a byte, the highest first, all but the last marked
        for i in (0..5).rev() {
            if i == 0 || wait >> (7 * i) > 0 {
                self.bytes.push((wait >> (7 * i)) as u8 & 127 | if i > 0 { 128 } else { 0 });
            }
        }
        self.bytes.extend(event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcribe::{Hit, Note};

    #[test]
    fn the_bytes_are_those_of_the_format() {
        let note = |start, end, pitch| Note { start, end, pitch, volume: 1., pan: 0. };
        // the first note is still held when its key is struck again
        let music = Music { notes: vec![note(0., 5., 60), note(1., 1.5, 60)], hits: vec![Hit { at: 0., drum: Drum::Kick, volume: 1., pan: 0. }], seconds: 5. };
        let bytes = write(&music, &Grid { rate: 8., start: 0., steady: true }, "Hi");
        let mut want = b"MThd\0\0\0\x06\0\x01\0\x03\x01\xE0MTrk\0\0\0\x11\0\xFF\x03\x02Hi\0\xFF\x51\x03".to_vec();
        want.extend([0x07, 0xA1, 0x20, 0, 0xFF, 0x2F, 0]);
        want.extend(b"MTrk\0\0\0\x16");
        want.extend([0, 0x90, 60, 127, 0x87, 0x40, 0x80, 60, 0, 0, 0x90, 60, 127, 0x83, 0x60, 0x80, 60, 0, 0, 0xFF, 0x2F, 0]);
        want.extend(b"MTrk\0\0\0\x0C");
        want.extend([0, 0x99, 36, 127, 60, 0x89, 36, 0, 0, 0xFF, 0x2F, 0]);
        assert_eq!(bytes, want);
    }
}
