//! From a recording made here to the files, as the window does it.

use mp3_to_nbs::convert::{Options, convert};
use std::path::{Path, PathBuf};

/// A new empty folder of the test's own.
fn folder(name: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("mp3-to-nbs-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&path).unwrap();
    path
}

/// A WAV of plucked notes: (tick of an eighth of a second, MIDI pitch).
fn record(path: &Path, notes: &[(u32, u8)]) {
    let rate = 44100.;
    let end = notes.iter().map(|n| n.0).max().unwrap() as f64 / 8. + 1.5;
    let mut sound = vec![0f64; (end * rate) as usize];
    for &(tick, pitch) in notes {
        let hertz = 440. * 2f64.powf((pitch as f64 - 69.) / 12.);
        let from = ((0.4 + tick as f64 / 8.) * rate) as usize;
        for (i, v) in sound[from..].iter_mut().take(rate as usize).enumerate() {
            let t = i as f64 / rate;
            *v += (1..=6).map(|h| h as f64).map(|h| 0.15 / h.powf(1.5) * (-t * (3. + h)).exp() * (std::f64::consts::TAU * hertz * h * t).sin()).sum::<f64>() * (t / 0.004).min(1.);
        }
    }
    let data: Vec<u8> = sound.iter().flat_map(|v| ((v.clamp(-1., 1.) * 32000.) as i16).to_le_bytes()).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(44100u32.to_le_bytes());
    wav.extend(88200u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    std::fs::write(path, wav).unwrap();
}

/// The notes of a file as (tick, MIDI pitch), and its tempo. Knows only what this program writes.
fn read(path: &Path) -> (Vec<(u32, u8)>, f64) {
    let b = std::fs::read(path).unwrap();
    let mut at = 8;
    let short = |at: &mut usize| {
        *at += 2;
        u16::from_le_bytes([b[*at - 2], b[*at - 1]]) as u32
    };
    let text = |at: &mut usize| *at += 4 + u32::from_le_bytes(b[*at..*at + 4].try_into().unwrap()) as usize;
    (0..4).for_each(|_| text(&mut at));
    let tempo = short(&mut at) as f64 / 100.;
    at += 23;
    text(&mut at);
    at += 4;
    let (mut notes, mut tick) = (Vec::new(), 0);
    loop {
        let jump = short(&mut at);
        if jump == 0 {
            return (notes, tempo);
        }
        tick += jump;
        while short(&mut at) != 0 {
            let middle = match b[at] {
                0 => 66,
                1 => 42,
                5 => 54,
                7 => 90,
                _ => 0,
            };
            if middle > 0 {
                notes.push((tick, middle + b[at + 1] - 45));
            }
            at += 6;
        }
    }
}

#[test]
fn a_tune_comes_back() {
    let dir = folder("tune");
    let path = dir.join("my tune.wav");
    let tune = [60, 64, 67, 72, 71, 67, 64, 62, 65, 69, 74, 72, 69, 65, 67, 71];
    let mut notes: Vec<(u32, u8)> = (0..64).map(|i| (i * 2, tune[i as usize % 16] + if i < 32 { 0 } else { 5 })).collect();
    notes.extend((0..16).map(|i| (i * 8, [36, 41, 43, 38][i as usize % 4])));
    notes.sort_unstable();
    record(&path, &notes);

    let options = Options { midi: true, ..Options::default() };
    let done = convert(&path, &options, &|_| true).unwrap().unwrap();
    assert_eq!(done.files, [dir.join("my tune.nbs"), dir.join("my tune.mid")]);
    assert!(std::fs::read(&done.files[1]).unwrap().starts_with(b"MThd"));
    let (got, tempo) = read(&done.files[0]);
    // a note every fourth of a second: 8 ticks a second hold them, and so would any multiple of 4
    let scale = tempo / 8.;
    let start = got[0].0 as f64;
    let found = notes.iter().filter(|n| got.iter().any(|g| g.1 == n.1 && ((g.0 as f64 - start) / scale - n.0 as f64).abs() < 0.5)).count();
    assert!(found * 10 >= notes.len() * 9, "{found} of {} found", notes.len());
    assert!(got.len() * 10 <= notes.len() * 13, "{} notes for {}", got.len(), notes.len());

    // a song that is there already is never overwritten
    std::fs::write(&done.files[0], "somebody's work").unwrap();
    let again = convert(&path, &Options::default(), &|_| true).unwrap().unwrap();
    assert_eq!(again.files, [dir.join("my tune (2).nbs")]);
    assert_eq!(std::fs::read(&done.files[0]).unwrap(), b"somebody's work");

    // stopped on the way: nothing is written
    assert!(convert(&path, &Options::default(), &|p| p < 0.5).unwrap().is_none());
    assert!(!dir.join("my tune (3).nbs").exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn what_is_no_music_says_so() {
    let dir = folder("wrong");
    let path = dir.join("notes.mp3");
    std::fs::write(&path, "just a text ".repeat(5000)).unwrap();
    assert!(convert(&path, &Options::default(), &|_| true).is_err());
    std::fs::write(&path, "").unwrap();
    assert!(convert(&path, &Options::default(), &|_| true).is_err());
    assert!(convert(&dir.join("missing.mp3"), &Options::default(), &|_| true).unwrap_err().contains("can't open it"));
    let silent = dir.join("silent.wav");
    record(&silent, &[(8, 60)]);
    let mut bytes = std::fs::read(&silent).unwrap();
    bytes[44..].fill(0);
    std::fs::write(&silent, bytes).unwrap();
    assert_eq!(convert(&silent, &Options::default(), &|_| true).unwrap_err(), "no notes can be heard in it");
    std::fs::remove_dir_all(dir).unwrap();
}
