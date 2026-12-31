//! song <out.wav> <seed> <seconds> <sounds beside the notes> [ticks a second]
//!
//! Makes a recording of a made-up note block song that also plays some of the game's other sounds, and its .nbs beside it as the
//! truth for tools/score.js. Keys are off as they are in recordings from the game, ticks up to a few milliseconds.
use mp3_to_nbs::nbs::{self, Block};
use mp3_to_nbs::{audio, signal, sounds};

/// What songs like to use as drums and accents.
const OTHERS: [&str; 16] = [
    "random/explode1", "random/anvil_land", "random/glass1", "mob/zombie/woodbreak", "random/door_close", "mob/blaze/hit1", "random/chestclosed", "mob/ghast/fireball4", "random/orb", "mob/silverfish/hit1", "fireworks/blast1", "random/levelup",
    "mob/wither/shoot", "mob/irongolem/hit1", "random/fizz", "random/bowhit1",
];

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let number = |i: usize, or: f64| a.get(i).map_or(or, |v| v.parse().unwrap());
    let (seconds, others, ticks) = (number(3, 40.), number(4, 3.) as usize, number(5, 10.));
    let mut z = number(2, 1.) as u64 + 1;
    let mut dice = move || {
        z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (z >> 33) as f64 / (1u64 << 31) as f64
    };
    (0..5).for_each(|_| _ = dice());
    let library = sounds::load().unwrap();
    let all = library.playable();
    let mut chosen: Vec<&str> = Vec::new();
    while chosen.len() < others {
        let next = OTHERS[(dice() * OTHERS.len() as f64) as usize];
        if !chosen.contains(&next) {
            chosen.push(next);
        }
    }
    let own: Vec<String> = chosen.iter().map(|n| format!("minecraft/{n}.ogg")).collect();
    let mut waves = library.notes[..16].to_vec();
    waves.extend(own.iter().map(|n| {
        let sound = audio::read(&all.iter().find(|f| f.0 == *n).unwrap().1).unwrap();
        audio::resample(&sound.left, sound.rate, 44100)
    }));
    // a scale, a melody with soft echoes, chords, a bass, and a rhythm for each of the other sounds
    const SCALE: [i32; 7] = [0, 2, 3, 5, 7, 8, 10];
    let key = |step: i32| (33 + (SCALE[step.rem_euclid(7) as usize] + 12 * step.div_euclid(7)).clamp(0, 24)) as u8;
    let mut blocks = Vec::new();
    let mut add = |tick: u32, instrument: usize, key: u8, volume: f64| blocks.push(Block { tick, instrument: instrument as u8, key, volume: volume as f32, pan: 0. });
    let end = ((seconds - 2.) * ticks) as u32;
    let rhythms: Vec<(u32, u32, u8, f64)> = (0..others).map(|_| ([4, 8, 8, 16, 16, 32][(dice() * 6.) as usize], (dice() * 4.) as u32 * 2, (33. + dice() * 24.) as u8, 0.25 + dice() * 0.6)).collect();
    let (mut step, mut chord) = (7, 0);
    for tick in (0..end).step_by(2) {
        if tick % 16 == 0 {
            chord = (dice() * 7.) as i32;
            (0..3).for_each(|n| add(tick, 15, key(chord + 2 * n), 0.35));
        }
        if tick % 8 == 0 {
            add(tick, 1, key(chord + (tick / 8 % 2) as i32 * 4), 0.6);
        }
        if dice() < 0.7 {
            step = (step + (dice() * 5.) as i32 - 2).clamp(0, 14);
            add(tick, 0, key(step), 0.6);
            add(tick + 3, 0, key(step), 0.15);
        }
        if tick % 8 == 4 {
            add(tick, 4, 45, 0.3);
        }
        for (i, &(every, from, key, volume)) in rhythms.iter().enumerate() {
            if tick % every == from % every {
                // now and then on another key
                add(tick, 16 + i, if dice() < 0.2 { 33 + (dice() * 24.) as u8 } else { key }, volume);
            }
        }
    }
    let rate = 44100.;
    let mut sound = vec![0f32; (seconds * rate) as usize];
    let shift: Vec<f64> = (0..=end + 3).map(|_| (dice() - 0.5) * 0.004).collect();
    for b in &blocks {
        let k = b.key as f64 - 45.;
        let speed = 2f64.powf(k / 12. + (-6. + 0.8 * k) / 1200.);
        let at = ((0.4 + b.tick as f64 / ticks + shift[b.tick as usize]) * rate) as usize;
        let at = at.min(sound.len());
        signal::add(&mut sound[at..], &signal::faster(&waves[b.instrument as usize], speed), b.volume * 0.5);
    }
    let top = sound.iter().fold(0f32, |m, v| m.max(v.abs())).max(0.3);
    let data: Vec<u8> = sound.iter().map(|v| (v / top * 0.95 + (dice() as f32 - 0.5) * 0.002) * 32000.).flat_map(|v| (v as i16).to_le_bytes()).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(44100u32.to_le_bytes());
    wav.extend(88200u32.to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    let out = std::path::Path::new(&a[1]);
    std::fs::write(out, wav).unwrap();
    std::fs::write(out.with_extension("nbs"), nbs::write(&blocks, ticks, "made up", &own).0).unwrap();
}
