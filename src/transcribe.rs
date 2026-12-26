//! Turns audio into a list of notes and drum hits.

use crate::audio::{Audio, resample};
use crate::drums::{self, Moment};
use crate::judge::Judges;
use crate::model::{self, Activity, HOP, KEYS, RATE};

/// A note, with times in seconds, its MIDI pitch, how loud it is (0 to 1) and where it stands from left (-1) to right (1).
#[derive(Clone, Debug)]
pub struct Note {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub volume: f32,
    pub pan: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Drum {
    Kick,
    Snare,
    Hat,
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub at: f64,
    pub drum: Drum,
    pub volume: f32,
    pub pan: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Music {
    pub notes: Vec<Note>,
    pub hits: Vec<Hit>,
    pub seconds: f64,
}

pub struct Settings {
    /// Above 0 only surer notes are taken, below 0 more doubtful ones too: 1 is a lot.
    pub strict: f32,
    /// How likely something must be a drum hit to become one.
    pub sure_drums: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { strict: 0., sure_drums: 0.5 }
    }
}

/// How many clues a candidate has.
pub const CLUES: usize = 25;

/// A place where a note may begin, and what speaks for it.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub start: f64,
    pub end: f64,
    pub key: usize,
    pub level: f32,
    pub pan: f32,
    pub clues: [f32; CLUES],
}

/// What was heard in a file, before deciding what is a note.
pub struct Heard {
    pub candidates: Vec<Candidate>,
    pub moments: Vec<Moment>,
    pub seconds: f64,
}

pub fn transcribe(audio: &Audio, settings: &Settings, progress: &(dyn Fn(f32) -> bool + Sync)) -> Option<Music> {
    Some(decide(&hear(audio, progress)?, settings, &Judges::load()))
}

pub fn hear(audio: &Audio, progress: &(dyn Fn(f32) -> bool + Sync)) -> Option<Heard> {
    let (left, right) = std::thread::scope(|s| {
        let right = s.spawn(|| resample(&audio.right, audio.rate, RATE));
        (resample(&audio.left, audio.rate, RATE), right.join().unwrap())
    });
    let mono: Vec<f32> = left.iter().zip(&right).map(|(l, r)| (l + r) / 2.).collect();
    let activity = model::listen(&mono, progress)?;
    let pitched: Vec<[f32; 2]> = activity.onset.chunks_exact(KEYS).map(|f| [&f[..27], &f[27..]].map(|k| k.iter().copied().fold(0., f32::max))).collect();
    let (candidates, moments) = std::thread::scope(|s| {
        let moments = s.spawn(|| drums::moments(&mono, &pitched));
        (candidates(&activity, &left, &right), moments.join().unwrap())
    });
    Some(Heard { candidates, moments, seconds: audio.left.len() as f64 / audio.rate as f64 })
}

pub fn decide(heard: &Heard, settings: &Settings, judges: &Judges) -> Music {
    let mut sure: Vec<(f32, &Candidate)> = heard.candidates.iter().map(|c| (judges.note(&c.clues), c)).collect();
    let line = line(sure.iter().filter(|c| c.0 > 0.5).count() as f64 / heard.seconds.max(1.), settings.strict);
    sure.retain(|c| c.0 >= line);
    sure.sort_by(|a, b| a.1.key.cmp(&b.1.key).then(a.1.start.total_cmp(&b.1.start)));
    // of two beginnings of a key closer together than a tick, the likelier counts
    let mut kept: Vec<(f32, &Candidate)> = Vec::new();
    for c in sure {
        match kept.last_mut() {
            Some(l) if l.1.key == c.1.key && c.1.start - l.1.start < 0.045 => {
                if c.0 > l.0 {
                    *l = c;
                }
            }
            _ => kept.push(c),
        }
    }
    let mut notes: Vec<Note> = kept.iter().map(|(_, c)| Note { start: c.start, end: c.end, pitch: c.key as u8 + 21, volume: c.level, pan: c.pan }).collect();
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut hits: Vec<Hit> = Vec::new();
    for (i, drum) in [Drum::Kick, Drum::Snare, Drum::Hat].into_iter().enumerate() {
        let mut last = f64::MIN;
        for m in &heard.moments {
            if judges.drum(i, &m.clues) >= settings.sure_drums && m.at - last > 0.06 {
                last = m.at;
                let power: f32 = match drum {
                    Drum::Kick => m.power[..2].iter().sum(),
                    Drum::Snare => m.power[1..].iter().sum(),
                    Drum::Hat => m.power[6..].iter().sum(),
                };
                hits.push(Hit { at: m.at, drum, volume: power.sqrt(), pan: 0. });
            }
        }
    }
    hits.sort_by(|a, b| a.at.total_cmp(&b.at));
    Music { notes, hits, seconds: heard.seconds }
}

/// How loud a key is before and after a moment: its first harmonics, each through a filter of its own.
struct Ear {
    filters: Vec<Vec<(Vec<f32>, Vec<f32>)>>,
}

const HARMONICS: usize = 4;

impl Ear {
    fn new() -> Self {
        let filters = (0..KEYS)
            .map(|key| {
                (1..=HARMONICS)
                    .map(|h| {
                        let hertz = 27.5 * 2f64.powf(key as f64 / 12.) * h as f64;
                        if hertz > RATE as f64 * 0.45 {
                            return (Vec::new(), Vec::new());
                        }
                        let taps = ((24. / hertz).clamp(0.035, 0.2) * RATE as f64) as usize / 8 * 8;
                        let wave = |i: usize| {
                            let window = 1. - (2. * std::f64::consts::PI * (i as f64 + 0.5) / taps as f64).cos();
                            let (sin, cos) = (2. * std::f64::consts::PI * hertz * i as f64 / RATE as f64).sin_cos();
                            ((window * cos / taps as f64) as f32, (window * sin / taps as f64) as f32)
                        };
                        (0..taps).map(wave).unzip()
                    })
                    .collect()
            })
            .collect();
        Self { filters }
    }

    /// The power of each of a key's harmonics just after (or before) a sample, 0 for those too high to hear.
    fn powers(&self, x: &[f32], key: usize, at: usize, before: bool) -> [f32; HARMONICS] {
        let mut out = [0.; HARMONICS];
        for (out, (cos, sin)) in out.iter_mut().zip(&self.filters[key]) {
            let Some(from) = (if before { at.checked_sub(cos.len()) } else { Some(at) }) else { continue };
            let Some(part) = x.get(from..from + cos.len()) else { continue };
            *out = model::dot(part, cos).powi(2) + model::dot(part, sin).powi(2);
        }
        out
    }
}

/// How likely something must be a note to become one, by how many clear notes there are a second. In a thick mix the judge is too
/// careful, in a sparse tune every wrong note stands out. Measured on songs that the judge had not heard.
fn line(clear: f64, strict: f32) -> f32 {
    let thick = ((clear / 7.).ln() / (15f64 / 7.).ln()).clamp(0., 1.) as f32;
    1. / (1. + (-(logit(0.5) + (logit(0.2) - logit(0.5)) * thick + strict)).exp())
}

fn logit(p: f32) -> f32 {
    let p = p.clamp(0.001, 0.999);
    (p / (1. - p)).ln()
}

/// What goes on around each frame, over all keys.
struct Around {
    /// How loud the music is, in decibels, a second to both sides.
    loud: Vec<f32>,
    /// How many notes begin, two seconds to both sides: in busy music even a weak beginning is likely one.
    busy: Vec<f32>,
    /// How much begins just now, against what is usual here.
    begins: Vec<f32>,
    /// The surest beginning just now.
    strongest: Vec<f32>,
}

impl Around {
    fn new(a: &Activity, mono: &[f32]) -> Self {
        let mean = |x: &[f32], reach: usize| -> Vec<f32> {
            let mut sums = vec![0f64; x.len() + 1];
            for (i, &v) in x.iter().enumerate() {
                sums[i + 1] = sums[i] + v as f64;
            }
            (0..x.len()).map(|t| (t.saturating_sub(reach), (t + reach + 1).min(x.len()))).map(|(from, to)| ((sums[to] - sums[from]) / (to - from) as f64) as f32).collect()
        };
        let frame = |t: usize| &a.onset[t * KEYS..][..KEYS];
        let power: Vec<f32> = (0..a.frames).map(|t| mono[(t * HOP).min(mono.len())..((t + 1) * HOP).min(mono.len())].iter().map(|v| v * v).sum::<f32>() / HOP as f32).collect();
        let sum: Vec<f32> = (0..a.frames).map(|t| frame(t).iter().map(|v| (v - 0.15).max(0.)).sum()).collect();
        let peaks: Vec<f32> = (0..a.frames)
            .map(|t| if t == 0 || t + 1 == a.frames { 0. } else { (0..KEYS).filter(|&k| frame(t)[k] > 0.35 && frame(t)[k] > frame(t - 1)[k] && frame(t)[k] >= frame(t + 1)[k]).count() as f32 })
            .collect();
        let usual = mean(&sum, 86);
        let near = |t: usize| t.saturating_sub(2)..(t + 3).min(a.frames);
        Self {
            loud: mean(&power, 86).into_iter().map(decibels).collect(),
            busy: mean(&peaks, 172).into_iter().map(|v| (v + 0.02).ln() + 2.).collect(),
            begins: (0..a.frames).map(|t| ((near(t).map(|t| sum[t]).fold(0., f32::max) + 0.1) / (usual[t] + 0.1)).ln()).collect(),
            strongest: (0..a.frames).map(|t| logit(near(t).flat_map(frame).copied().fold(0., f32::max))).collect(),
        }
    }
}

fn decibels(power: f32) -> f32 {
    10. * (power + 1e-9).log10()
}

fn candidates(a: &Activity, left: &[f32], right: &[f32]) -> Vec<Candidate> {
    let mono: Vec<f32> = left.iter().zip(right).map(|(l, r)| (l + r) / 2.).collect();
    let around = Around::new(a, &mono);
    let ear = Ear::new();
    let threads = std::thread::available_parallelism().map_or(2, |n| n.get()).min(KEYS);
    std::thread::scope(|s| {
        let work: Vec<_> = (0..threads)
            .map(|n| {
                let (ear, mono, around) = (&ear, &mono, &around);
                s.spawn(move || (n..KEYS).step_by(threads).flat_map(|key| of_key(a, key, ear, mono, left, right, around)).collect::<Vec<_>>())
            })
            .collect();
        work.into_iter().flat_map(|w| w.join().unwrap()).collect()
    })
}

fn of_key(a: &Activity, key: usize, ear: &Ear, mono: &[f32], left: &[f32], right: &[f32], around: &Around) -> Vec<Candidate> {
    let onset = |t: usize, k: usize| a.onset[t * KEYS + k];
    let note = |t: usize| a.note[t * KEYS + key];
    let mean = |from: usize, to: usize| (from..to.min(a.frames)).map(note).sum::<f32>() / (to - from) as f32;
    let mut out: Vec<Candidate> = Vec::new();
    let mut last = 0usize;
    for t in 1..a.frames.saturating_sub(1) {
        let peak = onset(t, key);
        if peak < 0.1 || peak <= onset(t - 1, key) || peak < onset(t + 1, key) {
            continue;
        }
        // the strongest beginning at the same time among keys that share harmonics with this one
        let beside = |steps: &[isize]| steps.iter().filter_map(|&d| key.checked_add_signed(d).filter(|&k| k < KEYS)).map(|k| (t.saturating_sub(2)..(t + 3).min(a.frames)).map(|t| onset(t, k)).fold(0., f32::max)).fold(0., f32::max);
        let at = t * HOP;
        let after = ear.powers(mono, key, at, false);
        let before = ear.powers(mono, key, at.saturating_sub(HOP), true);
        let total: f32 = after.iter().sum();
        let (l, r) = (ear.powers(left, key, at, false).iter().sum::<f32>().sqrt(), ear.powers(right, key, at, false).iter().sum::<f32>().sqrt());
        let rise = |a: f32, b: f32| (decibels(a) - decibels(b)).clamp(-10., 30.) / 10.;
        let share = |h: usize| (decibels(after[h]) - decibels(total)).clamp(-40., 0.) / 20.;
        let quick = {
            let taps = ((8. / (27.5 * 2f64.powf(key as f64 / 12.))).clamp(0.02, 0.06) * RATE as f64) as usize;
            let part = |from: usize| mono.get(from..from + taps).map_or(0., |p| p.iter().map(|v| v * v).sum::<f32>() / taps as f32);
            rise(part(at), part((at + 1).saturating_sub(taps + HOP)))
        };
        // the exact top of the peak lies between frames
        let (p, n) = (onset(t - 1, key), onset(t + 1, key));
        let shift = 0.5 * (p - n) / (p - 2. * peak + n).min(-1e-6);
        let mut end = t + 1;
        while end < a.frames && note(end) >= 0.25 {
            end += 1;
        }
        let clues = [
            logit(peak),
            logit(mean(t, t + 6)),
            logit(mean(t.saturating_sub(7), t.saturating_sub(1).max(1))),
            rise(total, before.iter().sum()),
            (decibels(total) - around.loud[t]).clamp(-60., 0.) / 10.,
            logit(beside(&[-12, -19, -24])),
            logit(beside(&[12, 19, 24])),
            logit(beside(&[-1, 1])),
            1. - 2. / (1. + (t - last) as f32 / 8.),
            (key as f32 - 44.) / 24.,
            rise(after[0], before[0]),
            rise(after[1], before[1]),
            rise(after[2], before[2]),
            rise(after[3], before[3]),
            share(0),
            share(1),
            share(2),
            logit((t + 6..t + 20).filter(|&t| t < a.frames).map(note).sum::<f32>() / 14.),
            quick,
            around.busy[t],
            around.begins[t],
            around.strongest[t],
            logit(peak) - around.strongest[t],
            logit((t.saturating_sub(2)..(t + 3).min(a.frames)).map(|t| a.loud_onset[t * KEYS + key]).fold(0., f32::max)),
            logit((t..(t + 6).min(a.frames)).map(|t| a.loud_note[t * KEYS + key]).sum::<f32>() / 6.),
        ];
        last = t;
        out.push(Candidate { start: (t as f64 + shift as f64) * HOP as f64 / RATE as f64, end: (end * HOP) as f64 / RATE as f64, key, level: total.sqrt(), pan: (r - l) / (r + l).max(1e-9), clues });
    }
    out
}
