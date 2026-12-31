//! mix <out.wav> <seed> <seconds> <sounds a second> [background.mp3 [from second]]
//!
//! Makes a recording whose game sounds are known, to measure how many of them are found: any of the installed game's sounds, half of
//! them those that servers like to play, at pitches of 0.5 to 2 and volumes of 0.1 to 1. Writes the truth beside it, as `.tsv`:
//! second, file, pitch, volume. What a video's compression does to a sound is made up with noise that is as strong everywhere as the
//! sound there, 22 dB below it, and nothing above 15 kHz stays.
use mp3_to_nbs::{audio, signal, sounds};
use std::fmt::Write;

const LIKED: [&str; 40] = [
    "random/orb", "random/levelup", "random/explode1", "random/explode3", "random/anvil_land", "random/anvil_use", "random/anvil_break", "random/chestopen", "random/chestclosed",
    "random/door_open", "random/door_close", "random/click", "random/pop", "random/glass1", "random/fizz", "random/bow", "random/bowhit1", "random/successful_hit", "random/break", "random/drink",
    "random/splash", "random/eat1", "mob/wither/spawn", "mob/wither/shoot", "mob/wither/hurt1", "mob/wither/idle1", "mob/wither/death", "mob/ghast/scream1", "mob/ghast/moan1", "mob/ghast/fireball4",
    "mob/endermen/portal", "mob/endermen/hit1", "mob/zombie/remedy", "mob/zombie/woodbreak", "mob/zombie/metal1", "mob/cat/meow1", "mob/cow/hurt1", "mob/blaze/hit1", "fireworks/launch1", "fireworks/twinkle1",
];

fn main() {
    let a: Vec<String> = std::env::args().collect();
    let number = |i: usize, or: f64| a.get(i).map_or(or, |v| v.parse().unwrap());
    let (seconds, often) = (number(3, 30.), number(4, 2.));
    let mut z = number(2, 1.) as u64 + 1;
    let mut dice = move || {
        z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (z >> 33) as f64 / (1u64 << 31) as f64
    };
    (0..5).for_each(|_| _ = dice());
    let rate = 44100.;
    let count = (seconds * rate) as usize;
    let mut sides = [vec![0f32; count + 44100], vec![0f32; count + 44100]];
    if let Some(back) = a.get(5) {
        let back = audio::read(std::path::Path::new(back)).unwrap();
        let from = (number(6, 0.) * rate) as usize;
        for (side, back) in sides.iter_mut().zip([&back.left, &back.right]) {
            side.iter_mut().zip(&back[from..]).for_each(|(s, b)| *s = *b);
        }
    }
    let library = sounds::load().unwrap();
    let all = library.playable();
    let mut played = Vec::new();
    let mut times: Vec<f64> = (0..(seconds * often) as usize).map(|_| 0.3 + dice() * (seconds - 1.)).collect();
    times.sort_by(f64::total_cmp);
    for at in times {
        let (file, path) = if dice() < 0.5 {
            let name = format!("minecraft/{}.ogg", LIKED[(dice() * 40.) as usize]);
            all.iter().find(|f| f.0 == name).unwrap_or_else(|| panic!("{name}"))
        } else {
            &all[(dice() * all.len() as f64) as usize]
        };
        let pitch = if dice() < 0.4 { 1. } else { 2f64.powf(dice() * 2. - 1.) };
        let volume = 10f64.powf(-dice());
        let pan = dice() * 0.8 - 0.4;
        let sound = audio::read(path).unwrap();
        let wave = signal::faster(&audio::resample(&sound.left, sound.rate, 44100), pitch);
        // the game mixes in steps of its own: any sample
        let from = (at * rate) as usize;
        for (side, share) in sides.iter_mut().zip([1. - pan.max(0.), 1. + pan.min(0.)]) {
            let from = from.min(side.len());
            signal::add(&mut side[from..], &wave, (volume * share) as f32);
        }
        played.push((at, file, pitch, volume));
    }
    let top = sides.iter().flatten().fold(0f32, |m, v| m.max(v.abs())).max(0.5);
    let mut truth = String::new();
    played.iter().for_each(|(at, file, pitch, volume)| writeln!(truth, "{at:.4}\t{file}\t{pitch:.4}\t{:.3}", volume * 0.95 / top as f64).unwrap());
    let noisy: Vec<Vec<f32>> = sides.iter().map(|s| worse(s, &mut dice)).collect();
    let data: Vec<u8> = (0..count).flat_map(|i| [noisy[0][i], noisy[1][i]]).flat_map(|v| (((v / top * 0.95).clamp(-1., 1.) * 32000.) as i16).to_le_bytes()).collect();
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + data.len() as u32).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    wav.extend(44100u32.to_le_bytes());
    wav.extend(176400u32.to_le_bytes());
    wav.extend(b"\x04\0\x10\0data");
    wav.extend((data.len() as u32).to_le_bytes());
    wav.extend(data);
    let out = std::path::Path::new(&a[1]);
    std::fs::write(out, wav).unwrap();
    std::fs::write(out.with_extension("tsv"), truth).unwrap();
}

/// A sound with noise of its own colour, by overlapping pieces.
fn worse(sound: &[f32], dice: &mut impl FnMut() -> f64) -> Vec<f32> {
    const N: usize = 1024;
    let fft = signal::Fft::new(N);
    let window: Vec<f32> = (0..N).map(|i| (std::f32::consts::PI * (i as f32 + 0.5) / N as f32).sin()).collect();
    let mut out = vec![0f32; sound.len() + N];
    for from in (0..sound.len().saturating_sub(N)).step_by(N / 2) {
        let mut re: Vec<f32> = sound[from..from + N].iter().zip(&window).map(|(s, w)| s * w).collect();
        let mut im = vec![0f32; N];
        fft.run(&mut re, &mut im);
        let power: Vec<f32> = re.iter().zip(&im).map(|(r, i)| r * r + i * i).collect();
        for k in 0..=N / 2 {
            // as strong as what is around it, which is what a codec's bands do
            let wide = (k / 8).clamp(1, 40);
            let around = &power[k.saturating_sub(wide)..(k + wide).min(N / 2 + 1)];
            let level = (around.iter().sum::<f32>() / around.len() as f32).sqrt() * 0.08;
            let (sin, cos) = (std::f64::consts::TAU * dice()).sin_cos();
            let keep = if k as f64 * 44100. / N as f64 > 15000. { 0. } else { 1. };
            (re[k], im[k]) = (keep * (re[k] + level * cos as f32), keep * (im[k] + level * sin as f32));
            if k > 0 && k < N / 2 {
                (re[N - k], im[N - k]) = (re[k], -im[k]);
            } else {
                im[k] = 0.;
            }
        }
        // back by a transform of the conjugate
        im.iter_mut().for_each(|v| *v = -*v);
        fft.run(&mut re, &mut im);
        re.iter().zip(&window).enumerate().for_each(|(i, (v, w))| out[from + i] += v * w / N as f32);
    }
    out
}
