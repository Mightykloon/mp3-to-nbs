//! From a recording made here to the files, as the window does it.

use mp3_to_nbs::convert::{Options, Way, convert, convert_with};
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
    save(path, &sound);
}

/// A WAV of samples, 44,100 a second.
fn save(path: &Path, sound: &[f64]) {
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

/// The notes of a file as (tick, MIDI pitch), and its tempo.
fn read(path: &Path) -> (Vec<(u32, u8)>, f64) {
    let (blocks, tempo) = blocks(path);
    let middle = |instrument: u8| [(0, 66), (1, 42), (5, 54), (7, 90)].iter().find(|m| m.0 == instrument).map(|m| m.1);
    (blocks.iter().filter_map(|b| Some((b.0, middle(b.1)? + b.2 - 45))).collect(), tempo)
}

/// The blocks of a file as (tick, instrument, key, volume), and its tempo. Knows only what this program writes.
fn blocks(path: &Path) -> (Vec<(u32, u8, u8, u8)>, f64) {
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
    let (mut blocks, mut tick) = (Vec::new(), 0);
    loop {
        let jump = short(&mut at);
        if jump == 0 {
            return (blocks, tempo);
        }
        tick += jump;
        while short(&mut at) != 0 {
            blocks.push((tick, b[at], b[at + 1], b[at + 2]));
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

/// Numbers from 0 to 1.
fn dice(mut z: u64) -> impl FnMut() -> f64 {
    move || {
        z = z.wrapping_mul(6364136223846793005).wrapping_add(1);
        (z >> 33) as f64 / (1u64 << 31) as f64
    }
}

/// Sounds in place of Minecraft's, which can't be here: all pitched ones have overtones and an end of their own, the drums are noise.
fn made_up_sounds() -> Vec<Vec<f32>> {
    const MIDDLES: [f64; 17] = [66., 42., 0., 0., 0., 54., 78., 90., 90., 90., 66., 78., 42., 66., 66., 66., 100.];
    (0..17u64)
        .map(|i| {
            let mut dice = dice(i + 1);
            let middle = MIDDLES[i as usize];
            let (fall, bright) = (4. + dice() * 5., 0.8 + dice());
            let tones: Vec<(f64, f64, f64)> = (1..=9).map(|h| (h as f64 * (1. + dice() * 0.004), (0.2 + dice()) / (h as f64).powf(bright), fall * (1. + h as f64 * 0.3))).collect();
            let hertz = 440. * 2f64.powf((middle - 69.) / 12.);
            let mut last = 0.;
            (0..35000)
                .map(|n| {
                    let t = n as f64 / 44100.;
                    let v = if middle > 0. {
                        tones.iter().filter(|p| p.0 * hertz < 20000.).map(|p| p.1 * (-t * p.2).exp() * (std::f64::consts::TAU * hertz * p.0 * t).sin()).sum::<f64>()
                    } else {
                        // duller or brighter noise
                        last += (dice() * 2. - 1. - last) * [0.05, 0.4, 0.95][i as usize - 2];
                        last * (-t * 18.).exp() * 3.
                    };
                    (v * 0.3 * (t / 0.002).min(1.) * (1. - n as f64 / 35000.)) as f32
                })
                .collect()
        })
        .collect()
}

#[test]
fn a_song_of_note_blocks_comes_back_block_for_block() {
    let dir = folder("blocks");
    let path = dir.join("blocks.wav");
    let sounds = made_up_sounds();
    let library = mp3_to_nbs::sounds::Library::of(sounds.clone());
    let mut dice = dice(77);
    // harp with quieter echoes, bass, pling and drums at 9.5 ticks a second
    let mut song: Vec<(u32, u8, u8, u8)> = Vec::new();
    let (mut now, tune) = (6i32, [33, 35, 37, 38, 40, 42, 44, 45, 47, 49, 50, 52, 54, 56, 57]);
    for tick in (0..400u32).step_by(2) {
        now = (now + (dice() * 5.) as i32 - 2).clamp(0, 14);
        if dice() < 0.75 {
            song.extend([(tick, 0, tune[now as usize], 100), (tick + 3, 0, tune[now as usize], 30)]);
        }
        if tick % 8 == 0 {
            song.push((tick, 1, tune[(dice() * 9.) as usize], 90));
            song.push((tick, if tick % 16 == 0 { 2 } else { 3 }, 45, 70));
        }
        if tick % 6 == 4 && dice() < 0.7 {
            song.push((tick, 15, tune[(dice() * 15.) as usize], 60));
        }
    }
    song.sort_unstable();
    song.dedup_by_key(|b| (b.0, b.1, b.2));
    let mut sound = vec![0f64; 44100 * 45];
    for t in 0..=403 {
        // as recorded from a game: every tick waits for the next frame, and no key is quite in tune
        let at = ((0.5 + t as f64 / 9.5) * 60.).ceil() / 60.;
        for b in song.iter().filter(|b| b.0 == t) {
            let speed = 2f64.powf((b.2 as f64 - 45. - 0.02 - 0.07 * ((b.2 as u32 * 7 % 5) as f64 / 5.)) / 12.);
            let wave = mp3_to_nbs::signal::faster(&sounds[b.1 as usize], speed);
            for (v, w) in sound[(at * 44100.) as usize..].iter_mut().zip(wave) {
                *v += w as f64 * b.3 as f64 / 100. * 0.6;
            }
        }
    }
    save(&path, &sound);

    let done = convert_with(&path, &Options::default(), Some(&library), &|_| true).unwrap().unwrap();
    assert_eq!(done.way, Way::Blocks);
    let (got, tempo) = blocks(&done.files[0]);
    assert_eq!(tempo, 9.5);
    let (first, start) = (song[0].0, got[0].0);
    let same = |a: &(u32, u8, u8, u8), b: &(u32, u8, u8, u8)| (a.0 - first, a.1, a.2) == (b.0 - start, b.1, b.2) && a.3.abs_diff(b.3) <= 12;
    let found = song.iter().filter(|a| got.iter().any(|b| same(a, b))).count();
    let right = got.iter().filter(|b| song.iter().any(|a| same(a, b))).count();
    assert!(found * 100 >= song.len() * 97, "{found} of {} found", song.len());
    assert!(right * 100 >= got.len() * 97, "{right} of {} right", got.len());

    // without the drums
    let short = dir.join("short.wav");
    save(&short, &sound[..44100 * 14]);
    let done = convert_with(&short, &Options { drums: false, ..Options::default() }, Some(&library), &|_| true).unwrap().unwrap();
    assert_eq!((done.way, done.drums), (Way::Blocks, 0));
    // without sounds to compare with it is music like any other
    let done = convert_with(&short, &Options::default(), None, &|_| true).unwrap().unwrap();
    assert_eq!(done.way, Way::NoSounds);
    // stopped on the way
    assert!(convert_with(&short, &Options::default(), Some(&library), &|p| p < 0.5).unwrap().is_none());
    // and what is played on other instruments isn't taken for note blocks: here an organ
    let organ: Vec<f64> = (0..44100 * 14)
        .map(|i| {
            let (tick, t) = (i / 11025, i as f64 / 44100.);
            let hertz = 440. * 2f64.powf(([60, 64, 67, 72, 71, 67, 64, 62][tick % 8] as f64 - 69.) / 12.);
            let swell = ((i % 11025) as f64 / 2000.).min(1.) * ((11025 - i % 11025) as f64 / 2000.).min(1.);
            swell * [1., 2., 3., 4., 6., 8.].iter().map(|h| 0.08 * (std::f64::consts::TAU * hertz * h * t).sin()).sum::<f64>()
        })
        .collect();
    let other = dir.join("organ.wav");
    save(&other, &organ);
    assert_eq!(convert_with(&other, &Options::default(), Some(&library), &|_| true).unwrap().unwrap().way, Way::Listening);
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
