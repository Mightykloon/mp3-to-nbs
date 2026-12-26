//! Reads an MP3 (or WAV) into samples.

use std::fs::File;
use std::path::Path;
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

/// Two channels of samples; one for a mono file is given twice.
pub struct Audio {
    pub rate: u32,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
}

/// An .nbs file ends at tick 65,535, which is after 54 minutes at 20 ticks a second.
const LONGEST: usize = 50 * 60;

/// Reads a file. The error is a sentence for whoever chose it.
pub fn read(path: &Path) -> Result<Audio, String> {
    let file = File::open(path).map_err(|e| format!("can't open it: {e}"))?;
    let mut hint = Hint::new();
    if let Some(ending) = path.extension().and_then(|e| e.to_str()) {
        hint.with_extension(ending);
    }
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut format = symphonia::default::get_probe().probe(&hint, stream, FormatOptions::default(), MetadataOptions::default()).map_err(|_| "it isn't an MP3 or WAV file")?;
    let track = format.default_track(TrackType::Audio).ok_or("it has no sound in it")?;
    let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or("it has no sound in it")?;
    let mut decoder = symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(|_| "its kind of sound isn't known here")?;
    let id = track.id;

    let mut audio = Audio { rate: 0, left: Vec::new(), right: Vec::new() };
    let mut samples: Vec<f32> = Vec::new();
    loop {
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            // a file cut short is as good as one that ends there
            Ok(None) | Err(Error::IoError(_)) => break,
            Err(e) => return Err(format!("it is damaged: {e}")),
        };
        if packet.track_id != id {
            continue;
        }
        match decoder.decode(&packet) {
            Ok(part) => {
                let (rate, channels) = (part.spec().rate(), part.spec().channels().count());
                if audio.rate == 0 {
                    audio.rate = rate;
                } else if audio.rate != rate {
                    return Err("its sample rate changes on the way".into());
                }
                samples.resize(part.samples_interleaved(), 0.);
                part.copy_to_slice_interleaved(&mut samples);
                for s in samples.chunks_exact(channels.max(1)) {
                    audio.left.push(s[0]);
                    audio.right.push(s[usize::from(channels > 1)]);
                }
                if audio.left.len() > LONGEST * rate as usize {
                    return Err("it is longer than 50 minutes".into());
                }
            }
            Err(Error::DecodeError(_)) => (),
            Err(e) => return Err(format!("it is damaged: {e}")),
        }
    }
    if audio.left.is_empty() { Err("it has no sound in it".into()) } else { Ok(audio) }
}

/// The same sound at another sample rate, without the pitches that the new one can't hold.
pub fn resample(x: &[f32], from: u32, to: u32) -> Vec<f32> {
    if from == to {
        return x.to_vec();
    }
    const CROSSINGS: f64 = 16.;
    let divisor = gcd(from, to);
    let (up, down) = ((to / divisor) as usize, (from / divisor) as usize);
    // a little under half the lower of both rates
    let cutoff = 0.95 * (to as f64 / from as f64).min(1.);
    let half = (CROSSINGS / cutoff).ceil() as usize;
    let taps = 2 * half;
    // one filter for each place an output can have between two inputs
    let filters: Vec<Vec<f32>> = (0..up)
        .map(|phase| {
            let between = phase as f64 / up as f64;
            (0..taps)
                .map(|i| {
                    let t = (i as f64 - (half - 1) as f64 - between) * cutoff;
                    let angle = std::f64::consts::PI * t;
                    let sinc = if t.abs() < 1e-9 { 1. } else { angle.sin() / angle };
                    let window = if t.abs() >= CROSSINGS { 0. } else { 0.5 + 0.5 * (angle / CROSSINGS).cos() };
                    (sinc * window * cutoff) as f32
                })
                .collect()
        })
        .collect();
    let mut padded = vec![0f32; half - 1];
    padded.extend_from_slice(x);
    padded.resize(padded.len() + half + 1, 0.);
    (0..(x.len() as u64 * up as u64 / down as u64) as usize)
        .map(|i| {
            let at = i * down;
            padded[at / up..][..taps].iter().zip(&filters[at % up]).map(|(a, b)| a * b).sum()
        })
        .collect()
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a } else { gcd(b, a % b) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_rate_keeps_a_tone_and_drops_what_does_not_fit() {
        let tone = |rate: u32, hertz: f64| -> Vec<f32> { (0..rate).map(|i| (2. * std::f64::consts::PI * hertz * i as f64 / rate as f64).sin() as f32).collect() };
        for rate in [44100, 48000, 32000, 11025] {
            let (got, want) = (resample(&tone(rate, 440.), rate, 22050), tone(22050, 440.));
            assert!(got.len().abs_diff(22050) <= 1);
            let off = got[200..21800].iter().zip(&want[200..]).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
            assert!(off < 0.01, "{rate}: off by {off}");
        }
        let high = resample(&tone(44100, 15000.), 44100, 22050);
        assert!(high[200..21800].iter().all(|v| v.abs() < 0.01));
    }
}
