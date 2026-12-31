//! Recordings of note blocks. Their sounds are known, so these needn't be guessed at: this works out which of the sounds, begun
//! when and how loud, add up to the recording.
//!
//! What is known of such recordings: everything on one tick begins (almost) at once; ticks are steady, but may be a video frame
//! early or late; and each key of an instrument may be some hundredths of a semitone off, always the same in one recording.

use crate::audio::{Audio, resample};
use crate::nbs::{Block, MIDDLE};
use crate::pace::Paces;
use crate::signal::{Fft, add, dot, faster, together};
use crate::ears::Ears;
use crate::effects::{self, Effect};
use crate::sounds::{self, BELL, INSTRUMENTS, Library, ORB, ORB_FILE, ORB_IS_HIGHER};
use crate::tempo::{FASTEST, Grid};
use crate::transcribe::{Drum, Hit, Music, Note};

const RATE: u32 = 22050;
/// The keys of an instrument, an octave to both sides of its middle.
const KEYS: usize = 25;
/// Instruments that are only noise, and the drum that is half a tone.
const NOISE: [usize; 2] = [3, 4];
const KICK: usize = 2;
/// How much of each sample is taken off the next. Basses are far stronger than the rest, and this evens it out.
const EMPHASIS: f32 = 0.9;
/// At most this many notes are looked for on one tick.
const MOST: usize = 14;
/// How long the pieces are for which it is decided what instruments play in them, in seconds.
const PART: f64 = 10.;
/// Silence put in front, so that nothing begins right at the edge.
const FRONT: usize = 1024;

#[derive(Clone, Debug)]
pub struct Tune {
    pub blocks: Vec<Block>,
    pub grid: Grid,
    /// The files of the sounds that aren't note blocks', numbered on from [`INSTRUMENTS`].
    pub own: Vec<String>,
}

impl Tune {
    /// The same as plain music, with the pitches that the blocks have.
    pub fn music(&self) -> Music {
        let mut music = Music::default();
        for b in &self.blocks {
            let at = self.grid.start + b.tick as f64 / self.grid.rate;
            let (volume, pan) = (b.volume, b.pan);
            // an orb is a high bell; the pitches of the other sounds aren't known
            let middle = match b.instrument as usize {
                ORB => INSTRUMENTS[BELL].middle.map(|m| m + ORB_IS_HIGHER as u8),
                i if i > ORB => continue,
                i => INSTRUMENTS[i].middle,
            };
            match middle {
                Some(middle) => music.notes.push(Note { start: at, end: at + 0.25, pitch: (middle as i32 + b.key as i32 - MIDDLE) as u8, volume, pan }),
                None => music.hits.push(Hit { at, drum: [Drum::Kick, Drum::Snare, Drum::Hat][b.instrument as usize - 2], volume, pan }),
            }
        }
        music
    }
}

pub enum Heard {
    Tune(Tune),
    /// Other music than that of note blocks.
    Other,
    Stopped,
}

/// What may be left of a loud other sound because it isn't quite as it is known, as a share of its energy.
const INEXACT: f32 = 0.003;

/// If more than this share of a recording is unexplained with all the sounds that were found, there are others.
const REST: f32 = 0.06;

/// The instruments that are noise: bass drum, snare and click.
const DRUMS: std::ops::RangeInclusive<usize> = 2..=4;

/// Whether a sound of the bank is one that no note block has.
fn is_effect(i: usize) -> bool {
    i / KEYS > ORB
}

/// Every instrument's sound on every key: number `instrument * KEYS + key`.
struct Bank {
    count: usize,
    /// Every instrument's sound as its file has it, at [`sounds::RATE`].
    files: Vec<Vec<f32>>,
    /// How long each wave is until it has died away.
    lengths: Vec<usize>,
    /// How many hundredths of a semitone the recording's are off.
    cents: Vec<f32>,
    /// As the recording has them, beginning on a sample and half a sample later.
    waves: [Vec<Vec<f32>>; 2],
    /// The products of all waves with each other.
    products: Vec<f32>,
}

/// Notes that begin together.
#[derive(Clone, Debug, Default)]
struct Strike {
    /// In half samples.
    at: usize,
    /// Sounds of the bank and their volumes.
    notes: Vec<(usize, f32)>,
}

/// What was found so far, and what is left of the recording without it.
struct Song {
    left: Vec<f32>,
    strikes: Vec<Strike>,
    /// The instruments that may play, for each [`PART`].
    playing: Vec<Vec<bool>>,
}

/// How a round of the search goes.
struct Round {
    /// The least a note must explain, as a share of a loud moment, and of what is around it.
    floor: f32,
    share: f32,
    /// The least of what is around a new strike must explain, and how far it must be from others, in samples.
    stands_out: f32,
    apart: usize,
}

const FIRST: [Round; 2] = [
    Round { floor: 0.02, share: 0.02, stands_out: 0.2, apart: 1100 },
    Round { floor: 0.01, share: 0.015, stands_out: 0.08, apart: 800 },
];
const LAST: [Round; 3] = [
    Round { floor: 0.004, share: 0.008, stands_out: 0.04, apart: 800 },
    Round { floor: 0.002, share: 0.005, stands_out: 0.04, apart: 500 },
    Round { floor: 0.001, share: 0.004, stands_out: 0.04, apart: 500 },
];

/// Finds the note blocks in a recording. `library` is that of [`crate::sounds::load`]. `strict` above 0 leaves out more of the
/// quiet notes, below 0 fewer.
pub fn listen(audio: &Audio, library: &Library, strict: f32, progress: &(dyn Fn(f32) -> bool + Sync)) -> Heard {
    let sides = together(2, |i| sharpen(&[vec![0.; FRONT], resample([&audio.left, &audio.right][i], audio.rate, RATE)].concat()));
    let whole: Vec<f32> = sides[0].iter().zip(&sides[1]).map(|(l, r)| (l + r) / 2.).collect();
    if loudness(&whole) <= 0. {
        return Heard::Other;
    }
    let energy = dot(&whole, &whole);
    let clear = |b: &Beginning| (b.pace.as_ref().is_some_and(|p| p.sure() >= 0.5) || b.song.explained(&whole) >= 0.93) && b.good;
    let Some(mut begun) = begin(&whole, library, &[], &|p| progress(0.4 * p)) else { return Heard::Stopped };
    let mut own: Vec<Effect> = Vec::new();
    // is there much that no note block explains?
    if !clear(&begun) || dot(&begun.song.left, &begun.song.left) > 0.15 * energy {
        let sure = clear(&begun);
        let ears = Ears::new(library);
        match effects::find(audio, &ears, false, &|p| progress(0.4 + 0.1 * p)) {
            effects::Found::Stopped => return Heard::Stopped,
            effects::Found::NoNotes if !sure => return Heard::Other,
            effects::Found::Effects(found) if !found.is_empty() || !sure => {
                own = found;
                let Some(mut again) = begin(&whole, library, &own, &|p| progress(0.5 + 0.03 * p)) else { return Heard::Stopped };
                // sounds that others drown show in what is left without these
                if dot(&again.song.left, &again.song.left) > REST * energy {
                    let effects::Found::Effects(mut more) = effects::find(&again.song.rest(), &ears, true, &|p| progress(0.53 + 0.05 * p)) else { return Heard::Stopped };
                    more.retain(|m| own.iter().all(|o| o.file != m.file));
                    if !more.is_empty() {
                        own.extend(more);
                        let Some(with) = begin(&whole, library, &own, &|p| progress(0.58 + 0.02 * p)) else { return Heard::Stopped };
                        again = with;
                    }
                }
                if crate::lab::num("SHOW", 0.) > 0. {
                    eprintln!("again: pace {:?} explained {:.3} good {} left {:.3}", again.pace.as_ref().map(|p| p.sure()), again.song.explained(&whole), again.good, dot(&again.song.left, &again.song.left) / energy);
                }
                // sounds of the game that keep no time are no song
                if !sure && !again.pace.as_ref().is_some_and(|p| p.sure() >= 0.5) {
                    return Heard::Other;
                }
                begun = again;
            }
            _ => (),
        }
    }
    let Beginning { mut bank, mut song, mut pace, loud, .. } = begun;
    song.only_ticks(&bank, pace.as_ref());
    song.improve(&bank, loud * FIRST[1].floor, FIRST[1].share, 4);
    if crate::lab::num("EARLY", 2.) > 0. {
        // noise fits only where it is exactly in tune
        for (reach, step) in [(2., 0.25), (1., 0.125)].into_iter().take(crate::lab::num("EARLY", 2.) as usize) {
            song.tune(&mut bank, 9000, reach, step);
            song.improve(&bank, loud * FIRST[1].floor, FIRST[1].share, 4);
        }
    }
    if let Some(found) = &mut pace
        && let Some(by) = found.missing(&song.soft_starts(&bank, loud))
        && let Some(faster) = found.faster(by)
    {
        *found = faster;
    }
    for turn in 0..2 {
        for (i, round) in LAST.iter().enumerate() {
            if !progress(0.6 + 0.04 * (3 * turn + i) as f32) {
                return Heard::Stopped;
            }
            let floor = loud * round.floor;
            song.find(&bank, floor, round);
            song.only_new_ticks(pace.as_ref());
            song.improve(&bank, floor, round.share, 0);
            song.improve(&bank, floor, round.share, 12);
            if let Some(pace) = &mut pace {
                pace.follow(&song.starts(&bank));
            }
            song.only_ticks(&bank, pace.as_ref());
            song.improve(&bank, floor, round.share, 4);
            if i < 2 {
                song.tune(&mut bank, 9000, 1.5, 0.125);
                song.improve(&bank, floor, round.share, 2);
            }
        }
        // now that nearly all is found that lies on ticks: is there something between them?
        match pace.as_ref().filter(|_| turn == 0).and_then(|p| p.faster(song.between(&bank, p)?)) {
            Some(faster) => pace = Some(faster),
            None => break,
        }
    }
    for again in 0..3 {
        if !progress(0.84 + 0.03 * again as f32) {
            return Heard::Stopped;
        }
        // all ticks together, each with what plays around it
        let times = pace.as_ref().map(|p| song.fill(&bank, p, loud * 0.3));
        song.offer(&bank, 0.45);
        if let Some(times) = &times {
            song.retime(&bank, times);
        }
        (0..30).for_each(|_| song.settle(&bank, 0));
        song.drop_faint(&bank, loud * 0.0001, 0.02);
        (0..8).for_each(|_| song.settle(&bank, 0));
        song.settle(&bank, 2);
        if again == 0 {
            song.tune(&mut bank, 9000, 1., 0.125);
            song.settle(&bank, 2);
            let changed = (0..3).map(|_| song.reconsider(&bank, loud * LAST[2].floor, LAST[2].share)).take_while(|n| *n > 0).sum::<usize>();
            if crate::lab::num("SHOW", 0.) > 0. {
                eprintln!("reconsidered {changed}");
            }
            song.settle(&bank, 2);
        }
    }
    for _ in 0..2 {
        song.drop_doubtful(&bank, 8. * 2f32.powf(strict));
        song.settle(&bank, 2);
        song.settle(&bank, 0);
    }
    if song.strikes.is_empty() {
        return Heard::Other;
    }
    if !progress(0.95) {
        return Heard::Stopped;
    }
    if crate::lab::num("SHOW", 0.) > 0. {
        song.report(&bank, energy, "end");
    }
    let volumes = song.volumes(&bank, &sides);
    let own = std::iter::once(ORB_FILE.to_string()).chain(own.into_iter().map(|e| e.file)).collect();
    Heard::Tune(written(&song, &volumes, pace.as_ref(), own, 0.04 * 2f32.powf(strict)))
}

/// What the first rounds find.
struct Beginning {
    bank: Bank,
    song: Song,
    pace: Option<Paces>,
    /// The energy in a tenth of a second where the notes are loud.
    loud: f32,
    /// Whether some places are exactly like a sound of the bank.
    good: bool,
}

/// The first rounds: the clear notes, the exact tuning, which instruments play, and the pace. None if `progress` stopped it.
fn begin(whole: &[f32], library: &Library, own: &[Effect], progress: &(dyn Fn(f32) -> bool + Sync)) -> Option<Beginning> {
    let sounds: Vec<&[f32]> = library.notes.iter().map(Vec::as_slice).chain(own.iter().map(|e| e.sound.as_slice())).collect();
    let mut bank = Bank::new(&sounds);
    let mut loud = loudness(whole);
    if !progress(0.1) {
        return None;
    }
    let good = bank.tune_to(&excerpts(whole, 6, 12), loud);
    let mut song = Song::new(whole.to_vec(), bank.count / KEYS);
    if !own.is_empty() {
        // they may be far louder than the notes, which shall be measured by themselves
        let round = &FIRST[0];
        song.playing.iter_mut().for_each(|p| p.iter_mut().enumerate().for_each(|(i, p)| *p = i > ORB));
        song.find(&bank, loud * round.floor, round);
        song.improve(&bank, loud * round.floor, round.share, 0);
        song.improve(&bank, loud * round.floor, round.share, 12);
        song.playing.iter_mut().for_each(|p| p.fill(true));
        loud = loudness(&song.left);
    }
    for (i, round) in FIRST.iter().enumerate() {
        let floor = loud * round.floor;
        for step in 0..3 {
            if !progress(0.2 + 0.1 * (3 * i + step) as f32) {
                return None;
            }
            match step {
                0 => song.find(&bank, floor, round),
                1 => song.improve(&bank, floor, round.share, 0),
                _ => song.improve(&bank, floor, round.share, 12),
            }
        }
    }
    if !progress(0.85) {
        return None;
    }
    song.tune(&mut bank, 3300, 20., 0.5);
    song.improve(&bank, loud * FIRST[1].floor, FIRST[1].share, 2);
    if !own.is_empty() {
        // other sounds may be long: a little out of tune, their later parts look like strikes of their own
        song.tune(&mut bank, 9000, 2., 0.25);
        song.improve(&bank, loud * FIRST[1].floor, FIRST[1].share, 2);
    }
    song.drop_doubtful(&bank, 12.);
    song.settle(&bank, 2);
    song.choose_instruments(&bank, loud * 0.02);
    let pace = Paces::find(&song.starts(&bank), whole.len() as f64 / RATE as f64);
    if crate::lab::num("SHOW", 0.) > 1. {
        let starts = song.starts(&bank);
        eprintln!("DBG pace {:?} of {} starts: {}", pace.as_ref().map(|p| (p.sure(), p.written(&[1., 2.]).1)), starts.len(), starts.iter().take(60).map(|s| format!("{:.3}/{:.1}", (s.0 - FRONT as f64 / RATE as f64 - 0.4) * 12., s.1 / loud.sqrt() as f64)).collect::<Vec<_>>().join(" "));
    }
    Some(Beginning { bank, song, pace, loud, good })
}

/// Takes most of the low tones off: see [`EMPHASIS`].
fn sharpen(sound: &[f32]) -> Vec<f32> {
    let mut last = 0.;
    sound.iter().map(|&v| v - EMPHASIS * std::mem::replace(&mut last, v)).collect()
}

/// The energy in a tenth of a second where it is loud.
fn loudness(sound: &[f32]) -> f32 {
    let mut all: Vec<f32> = sound.chunks(RATE as usize / 10).map(|c| dot(c, c)).collect();
    all.sort_by(f32::total_cmp);
    all.get(all.len() * 9 / 10).copied().unwrap_or(0.)
}

/// Pieces from all over a long sound, as one.
fn excerpts(sound: &[f32], count: usize, seconds: usize) -> Vec<f32> {
    let each = seconds * RATE as usize;
    if sound.len() <= count * each {
        return sound.to_vec();
    }
    (0..count).flat_map(|i| &sound[i * (sound.len() - each) / (count - 1)..][..each]).copied().collect()
}

/// The energies of all beginnings of a sound: the energy from a to b is `[b] - [a]`.
fn energies(sound: &[f32]) -> Vec<f64> {
    let mut sum = 0f64;
    std::iter::once(0.)
        .chain(sound.iter().map(|v| {
            sum += (v * v) as f64;
            sum
        }))
        .collect()
}

impl Bank {
    fn new(sounds: &[&[f32]]) -> Self {
        let count = sounds.len() * KEYS;
        let mut bank = Self { count, files: sounds.iter().map(|s| s.to_vec()).collect(), lengths: vec![usize::MAX; count], cents: vec![-4.; count], waves: Default::default(), products: Vec::new() };
        bank.lengths = together(count, |i| {
            let wave = bank.played(i, 0., 0, usize::MAX);
            let top = wave.iter().fold(0f32, |m, v| m.max(v.abs()));
            wave.iter().rposition(|v| v.abs() >= top * 0.001).map_or(0, |last| last + 1)
        });
        bank
    }

    /// A sound of the bank so many hundredths of a semitone off, `half` a sample later or not, `most` samples of it. It is made as the
    /// game makes it, from the file in one step: from a wave that is already in tune at [`RATE`] the highest tones would get lost, and
    /// what the recording has more of them would look like other notes.
    fn played(&self, i: usize, cents: f32, half: usize, most: usize) -> Vec<f32> {
        const TWICE: usize = (sounds::RATE / RATE) as usize;
        let speed = 2f64.powf((i % KEYS) as f64 / 12. - 1. + cents as f64 / 1200.);
        let length = self.lengths[i].min(most);
        let file = &self.files[i / KEYS];
        let need = ((length.min(file.len() * 2) + 40) * TWICE) as f64 * speed;
        let mut wave = vec![0.; half * TWICE / 2];
        wave.extend(faster(&file[..file.len().min(need as usize)], speed));
        let mut wave = resample(&wave, sounds::RATE, RATE);
        wave.truncate(length);
        if length == self.lengths[i] {
            let fade = wave.len().min(200);
            wave.iter_mut().rev().take(fade).enumerate().for_each(|(i, v)| *v *= i as f32 / fade as f32);
        }
        wave
    }

    /// The same as recordings are compared, beginning on a sample and half a sample later.
    fn waves(&self, i: usize, cents: f32, most: usize) -> [Vec<f32>; 2] {
        [0, 1].map(|half| sharpen(&self.played(i, cents, half, most)))
    }

    /// Makes the waves anew, after a change of `cents`.
    fn refresh(&mut self) {
        let n = self.count;
        let (even, odd) = together(n, |i| self.waves(i, self.cents[i], usize::MAX).into()).into_iter().unzip();
        self.waves = [even, odd];
        let rows = together(n, |i| (0..=i).map(|j| dot(&self.waves[0][i], &self.waves[0][j])).collect::<Vec<_>>());
        self.products = vec![0.; n * n];
        for (i, row) in rows.iter().enumerate() {
            for (j, &p) in row.iter().enumerate() {
                self.products[i * n + j] = p;
                self.products[j * n + i] = p;
            }
        }
    }

    /// Where a strike begins in samples, and the waves that begin there.
    fn at(&self, half: usize) -> (usize, &[Vec<f32>]) {
        (half / 2, &self.waves[half % 2])
    }

    fn power(&self, i: usize) -> f32 {
        self.products[i * (self.count + 1)]
    }

    /// Finds how much off the recording's keys are, from the places where one sound stands alone. False if these don't seem to be its
    /// sounds: then there may be some that are like them, but no perfect ones.
    fn tune_to(&mut self, sound: &[f32], loud: f32) -> bool {
        const SHORT: usize = 1300;
        const LONG: usize = 3300;
        let energy = energies(sound);
        // (how much of the sound there it is, where)
        let mut places: Vec<Vec<(f32, usize)>> = vec![Vec::new(); self.count];
        for cents in [-13., -8., -3., 2.] {
            self.waves[0] = together(self.count, |i| sharpen(&self.played(i, cents, 0, SHORT)));
            for peak in peaks(sound, self, &|_, _| true, SHORT, loud * 0.001, 400) {
                if peak.at + LONG + 8 < sound.len() && peak.at > 8 {
                    let share = peak.gain / (energy[peak.at + SHORT] - energy[peak.at]) as f32;
                    if share > 0.35 {
                        places[peak.sound].push((share, peak.at));
                    }
                }
            }
        }
        let best = |noise: bool| {
            let mut all: Vec<(f32, usize)> = places.iter().enumerate().filter(|p| NOISE.contains(&(p.0 / KEYS)) == noise && p.0 / KEYS != KICK).flat_map(|p| p.1.iter().copied()).collect();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut best: Vec<(f32, usize)> = Vec::new();
            for place in all {
                if best.len() < 5 && best.iter().all(|b| b.1.abs_diff(place.1) > 800) {
                    best.push(place);
                }
            }
            best
        };
        // noise is never like other noise, but tones are easily alike
        let (noise, tones) = (best(true).first().map_or(0., |b| b.0), best(false).get(4).map_or(0., |b| b.0));
        let good = noise >= 0.4 || tones >= 0.89;
        let found = together(self.count, |i| {
            let mut all = places[i].clone();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            let mut best: Vec<usize> = Vec::new();
            for (_, at) in all {
                if best.len() < 10 && best.iter().all(|b| b.abs_diff(at) > 200) {
                    best.push(at);
                }
            }
            let mut now = (-6., 0.);
            for (length, reach, step) in [(SHORT, 26, 1.), (LONG, 10, 0.5)] {
                now = (-reach..=reach)
                    .map(|c| {
                        let cents = now.0 + c as f32 * step;
                        let waves = self.waves(i, cents, length);
                        let n = waves[0].len();
                        let power = dot(&waves[0][..n], &waves[0][..n]);
                        let fit = best.iter().map(|&at| {
                            let around = (energy[at + n] - energy[at]) as f32;
                            let near = (at - 4..=at + 4).flat_map(|at| waves.iter().map(move |w| dot(&sound[at..at + n], w).max(0.).powi(2)));
                            (near.fold(0., f32::max) / power / around).powi(2)
                        });
                        (cents, fit.sum::<f32>() * (1. - (cents + 5.).abs() * 0.002))
                    })
                    .max_by(|a, b| a.1.total_cmp(&b.1))
                    .unwrap();
            }
            (now.1 > 0.1 * best.len() as f32 && !best.is_empty()).then_some(now)
        });
        // what never stands alone is off as much as the keys beside it, by how keys usually are
        let (middle, steps) = usual(&found.iter().map(|f| f.unwrap_or((0., 0.))).collect::<Vec<_>>());
        let usual = |i: usize| middle + steps * ((i % KEYS) as f32 - 12.);
        for i in 0..self.count {
            let near = found.iter().enumerate().filter_map(|(j, f)| Some((j, (*f)?)));
            let (sum, weight) = near.fold((0., 0.02f32), |(sum, weight), (j, (cents, sure))| {
                let far = (j % KEYS).abs_diff(i % KEYS) as f32;
                let w = sure.min(2.) * (-far * far / 8.).exp() * if j / KEYS == i / KEYS { 1. } else { 0.15 };
                (sum + w * (cents - usual(j)), weight + w)
            });
            let guess = usual(i) + sum / weight;
            self.cents[i] = match found[i] {
                Some((cents, sure)) if sure >= 0.6 || (cents - guess).abs() <= 6. => cents,
                _ => guess,
            };
        }
        self.refresh();
        good
    }
}

/// How a sound of the recording is tuned.
#[derive(Clone, Debug)]
struct Tuned {
    cents: f32,
    /// 0 where nothing is known of it.
    sure: f32,
    /// How well it fits at each tuning that was tried, `(cents, share of its loudest notes that is explained, summed up)`.
    fits: Vec<(f32, f32)>,
}

impl Tuned {
    /// How well it fits at a tuning, by the nearest one that was tried.
    fn fit(&self, cents: f32) -> f32 {
        self.fits.iter().min_by(|a, b| (a.0 - cents).abs().total_cmp(&(b.0 - cents).abs())).map_or(0., |f| f.1)
    }
}

/// How much off keys usually are, as what is off on the middle key and how much more on each above it: in recordings from the game its
/// steps are a little more than a semitone, in others, likely straight from Note Block Studio, they are exact.
const USUAL: [(f32, f32); 2] = [(-7., 0.85), (0., 0.)];

/// Which of [`USUAL`] is nearest to what was found of the bank's sounds, `(cents, how sure)`.
fn usual(found: &[(f32, f32)]) -> (f32, f32) {
    let off = |(at, slope): (f32, f32)| {
        let tones = found.iter().enumerate().filter(|(i, _)| !NOISE.contains(&(i / KEYS)) && i / KEYS != KICK);
        tones.map(|(i, f)| f.1 * (f.0 - at - slope * ((i % KEYS) as f32 - 12.)).abs().min(6.)).sum::<f32>()
    };
    if off(USUAL[1]) < off(USUAL[0]) { USUAL[1] } else { USUAL[0] }
}

/// Brings the tunings of the bank's sounds onto a curve that all instruments share. A key leaves it only if `exact`, and if all
/// that is heard of it fits clearly better elsewhere.
fn curved(tuned: &[Tuned], exact: bool) -> Vec<f32> {
    let found: Vec<(f32, f32)> = tuned.iter().map(|t| (t.cents, t.sure)).collect();
    let (middle, steps) = usual(&found);
    // around every key the line that most of the sure ones are near to
    let curve: Vec<f32> = (0..KEYS)
        .map(|key| {
            let near: Vec<(f32, f32, f32)> = found
                .iter()
                .enumerate()
                .filter(|(i, f)| f.1 > 0. && !NOISE.contains(&(i / KEYS)) && i / KEYS != KICK)
                .map(|(i, f)| ((i % KEYS) as f32 - key as f32, f.0, f.1))
                .filter(|n| n.0.abs() <= 6.)
                .map(|(far, cents, sure)| (far, cents, sure * (-far * far / 8.).exp()))
                .collect();
            let off = |at: f32, slope: f32| near.iter().map(|n| n.2 * (n.1 - at - slope * n.0).abs().min(4.)).sum::<f32>() + 0.02 * ((at - middle - steps * (key as f32 - 12.)).abs() + 5. * (slope - steps).abs());
            let mut best = (f32::MAX, 0., 0.);
            for at in (-80..=40).map(|a| a as f32 / 4.) {
                for slope in (-6..=8).map(|s| s as f32 / 4.) {
                    let off = off(at, slope);
                    if off < best.0 {
                        best = (off, at, slope);
                    }
                }
            }
            // a key that is heard for the first time later on has only this to be known by
            let (_, middle, steps) = best;
            for at in (-10..=10).map(|a| middle + a as f32 / 40.) {
                for slope in (-5..=5).map(|s| steps + s as f32 / 20.) {
                    let off = off(at, slope);
                    if off < best.0 {
                        best = (off, at, slope);
                    }
                }
            }
            best.1
        })
        .collect();
    let centre: Vec<f32> = (0..KEYS)
        .map(|key| {
            let all: Vec<&Tuned> = (key..tuned.len()).step_by(KEYS).filter(|i| !NOISE.contains(&(i / KEYS)) && i / KEYS != KICK).map(|i| &tuned[i]).collect();
            let fit = |cents: f32| all.iter().map(|t| t.fit(cents)).sum::<f32>() - 0.002 * (cents - curve[key]).powi(2);
            let tries = all.iter().filter(|_| exact).flat_map(|t| t.fits.iter().map(|f| f.0)).chain([curve[key]]);
            tries.map(|cents| (cents, fit(cents))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0
        })
        .collect();
    // the first, inexact time each sound may still be anywhere near
    found.iter().enumerate().map(|(i, f)| if f.1 > 0. && (f.0 - centre[i % KEYS]).abs() <= if exact { 1. } else { 8. } { f.0 } else { centre[i % KEYS] }).collect()
}

/// Where one sound explains more than anywhere near.
struct Peak {
    at: usize,
    sound: usize,
    /// The energy it explains.
    gain: f32,
}

/// Tries every sound at every sample of a recording. `may(second, instrument)` tells what is worth trying.
fn peaks(sound: &[f32], bank: &Bank, may: &(dyn Fn(f64, usize) -> bool + Sync), longest: usize, floor: f32, apart: usize) -> Vec<Peak> {
    const SIZE: usize = 32768;
    let fft = Fft::new(SIZE);
    // correlations are products of spectra; two real waves fit in one complex transform
    let pairs = together(bank.count.div_ceil(2), |p| {
        let (mut re, mut im) = (vec![0f32; SIZE], vec![0f32; SIZE]);
        let mut scale = [0f32; 2];
        for (k, to) in [&mut re, &mut im].into_iter().enumerate() {
            if let Some(wave) = bank.waves[0].get(2 * p + k) {
                let wave = &wave[..wave.len().min(longest)];
                to[..wave.len()].copy_from_slice(wave);
                scale[k] = 1. / dot(wave, wave) / (SIZE * SIZE) as f32;
            }
        }
        fft.run(&mut re, &mut im);
        (re, im, scale)
    });
    // the samples at both ends of a block only show whether those beside them are peaks
    let hop = SIZE - longest - 2;
    let found = together(sound.len().div_ceil(hop), |b| {
        let from = b * hop;
        let here = &sound[from..sound.len().min(from + SIZE)];
        let count = here.len().min(hop + 2);
        let open: Vec<bool> = (0..bank.count / KEYS).map(|i| [from, from + count / 2, from + count].iter().any(|&at| may(at as f64 / RATE as f64, i))).collect();
        let (mut xr, mut xi) = (vec![0f32; SIZE], vec![0f32; SIZE]);
        xr[..here.len()].copy_from_slice(here);
        fft.run(&mut xr, &mut xi);
        let (mut re, mut im) = (vec![0f32; SIZE], vec![0f32; SIZE]);
        let mut best = vec![(0f32, 0usize); count];
        for (p, (wr, wi, scale)) in pairs.iter().enumerate() {
            if ![2 * p, (2 * p + 1).min(bank.count - 1)].iter().any(|i| open[i / KEYS]) {
                continue;
            }
            for i in 0..SIZE {
                re[i] = xr[i] * wr[i] + xi[i] * wi[i];
                im[i] = xr[i] * wi[i] - xi[i] * wr[i];
            }
            fft.run(&mut re, &mut im);
            for (k, part) in [&re, &im].into_iter().enumerate() {
                let i = 2 * p + k;
                if i < bank.count && open[i / KEYS] {
                    for (best, v) in best.iter_mut().zip(part) {
                        let gain = v.max(0.) * v.max(0.) * scale[k];
                        if gain > best.0 {
                            *best = (gain, i);
                        }
                    }
                }
            }
        }
        let mut here: Vec<Peak> = (1..count.saturating_sub(1)).filter(|&i| best[i].0 > floor && best[i].0 >= best[i - 1].0 && best[i].0 > best[i + 1].0).map(|i| Peak { at: from + i, sound: best[i].1, gain: best[i].0 }).collect();
        thin(&mut here, apart);
        here
    });
    let mut all = found.into_iter().flatten().collect();
    thin(&mut all, apart);
    all
}

/// Keeps the strongest peaks, none closer than `apart` to a stronger one.
fn thin(peaks: &mut Vec<Peak>, apart: usize) {
    peaks.sort_by(|a, b| b.gain.total_cmp(&a.gain));
    let mut taken = std::collections::BTreeSet::new();
    peaks.retain(|p| taken.range(p.at.saturating_sub(apart) + 1..p.at + apart).next().is_none() && taken.insert(p.at));
    peaks.sort_by_key(|p| p.at);
}

/// The few notes that together explain a place best. `products` are those of the recording there with every sound of the bank,
/// `least` is the energy a note must explain that the others can't, `noise` that of a drum: what is left of another sound is like one.
fn choose(products: Vec<f32>, bank: &Bank, playing: &[bool], least: f32, noise: f32) -> Vec<(usize, f32)> {
    let n = bank.count;
    let row = |i: usize| &bank.products[i * n..][..n];
    let mut left = products;
    let mut notes: Vec<(usize, f32)> = Vec::new();
    // the volumes that fit best together, none below 0
    let solve = |notes: &mut [(usize, f32)], left: &mut [f32]| {
        for _ in 0..40 {
            let mut moved = 0f32;
            for note in notes.iter_mut() {
                let power = bank.power(note.0);
                let volume = (note.1 + left[note.0] / power).max(0.);
                let change = volume - note.1;
                if change != 0. {
                    add(left, row(note.0), -change);
                    note.1 = volume;
                    moved = moved.max(change * change * power);
                }
            }
            if moved < least * 1e-3 {
                break;
            }
        }
    };
    let mut banned = vec![false; n];
    for _ in 0..2 * MOST {
        let gain = |i: usize| left[i].max(0.).powi(2) / bank.power(i);
        let enough = |i: usize| if DRUMS.contains(&(i / KEYS)) { least.max(noise) } else { least };
        let next = (0..n).filter(|&i| playing[i / KEYS] && !banned[i] && notes.iter().all(|s| s.0 != i)).max_by(|&a, &b| (gain(a) / enough(a)).total_cmp(&(gain(b) / enough(b))));
        let Some(next) = next.filter(|&i| gain(i) > enough(i) && notes.len() < MOST) else { break };
        notes.push((next, 0.));
        solve(&mut notes, &mut left);
        // what the others have made needless goes
        while let Some((i, loss)) = (0..notes.len()).map(|i| (i, notes[i].1.powi(2) * own(&notes, i, bank) / enough(notes[i].0))).min_by(|a, b| a.1.total_cmp(&b.1)) {
            if loss >= 0.8 {
                break;
            }
            let (gone, volume) = notes.remove(i);
            add(&mut left, row(gone), volume);
            banned[gone] |= gone == next;
            solve(&mut notes, &mut left);
        }
    }
    notes.retain(|n| n.1 > 0.);
    notes
}

/// The energy of a note's wave that no mix of the others' can stand in for.
fn own(notes: &[(usize, f32)], which: usize, bank: &Bank) -> f32 {
    let me = notes[which].0;
    let others: Vec<usize> = notes.iter().map(|n| n.0).filter(|&i| i != me).collect();
    let n = others.len();
    let product = |a: usize, b: usize| bank.products[a * bank.count + b] as f64;
    // by a Cholesky decomposition of the others' products
    let (mut lower, mut mine) = (vec![0f64; n * n], vec![0f64; n]);
    let mut rest = product(me, me);
    for r in 0..n {
        for c in 0..=r {
            let sum: f64 = (0..c).map(|k| lower[r * n + k] * lower[c * n + k]).sum();
            let value = product(others[r], others[c]) - sum;
            lower[r * n + c] = if r == c { (value + 1e-4 * product(others[r], others[r])).max(1e-12).sqrt() } else { value / lower[c * n + c] };
        }
        let sum: f64 = (0..r).map(|k| lower[r * n + k] * mine[k]).sum();
        mine[r] = (product(others[r], me) - sum) / lower[r * n + r];
        rest -= mine[r] * mine[r];
    }
    rest.max(0.) as f32
}

/// The volumes that fit best for notes that are known, and the energy they explain. `products`: of the recording with each note.
fn fit(notes: &mut [(usize, f32)], products: &[f32], bank: &Bank, rounds: usize) -> f32 {
    let product = |a: usize, b: usize| bank.products[a * bank.count + b];
    for _ in 0..rounds {
        for i in 0..notes.len() {
            let others: f32 = (0..notes.len()).filter(|&j| j != i).map(|j| product(notes[i].0, notes[j].0) * notes[j].1).sum();
            notes[i].1 = ((products[i] - others) / bank.power(notes[i].0)).max(0.);
        }
    }
    notes.iter().zip(products).map(|(a, p)| a.1 * (2. * p - notes.iter().map(|b| product(a.0, b.0) * b.1).sum::<f32>())).sum()
}

impl Song {
    fn new(sound: Vec<f32>, instruments: usize) -> Self {
        let parts = (sound.len() as f64 / RATE as f64 / PART).ceil() as usize;
        Self { left: sound, strikes: Vec::new(), playing: vec![vec![true; instruments]; parts.max(1)] }
    }

    /// What is left as a recording: see [`sharpen`].
    fn rest(&self) -> Audio {
        let mut last = 0.;
        let sound: Vec<f32> = self.left[FRONT..].iter().map(|v| {
            last = v + EMPHASIS * last;
            last
        }).collect();
        Audio { rate: RATE, left: sound.clone(), right: sound }
    }

    /// Adds empty strikes where what is left still holds a sound.
    fn find(&mut self, bank: &Bank, floor: f32, round: &Round) {
        let energy = energies(&self.left);
        let playing = &self.playing;
        let may = |second: f64, instrument: usize| playing[((second / PART) as usize).min(playing.len() - 1)][instrument];
        for peak in peaks(&self.left, bank, &may, 4000, floor, round.apart) {
            let around = energy[(peak.at + 3000).min(self.left.len())] - energy[peak.at];
            let at = 2 * peak.at;
            let i = self.strikes.partition_point(|s| s.at < at);
            // right beside another one it is that one, which will take the note
            let near = |s: Option<&Strike>| s.is_some_and(|s| s.at.abs_diff(at) < 80);
            if peak.gain as f64 > round.stands_out as f64 * around && !near(self.strikes.get(i)) && !near(i.checked_sub(1).map(|i| &self.strikes[i])) {
                self.strikes.insert(i, Strike { at, notes: Vec::new() });
            }
        }
    }

    /// Chooses every strike's notes anew while the others stand, and lets it begin up to `slide` half samples earlier or later.
    fn improve(&mut self, bank: &Bank, floor: f32, share: f32, slide: usize) {
        self.sweep(bank, slide, Some((floor, share)));
    }

    /// The same, but the notes stay and only their volumes change.
    fn settle(&mut self, bank: &Bank, slide: usize) {
        self.sweep(bank, slide, None);
    }

    /// When all strikes begin, in seconds, and how strong they are, with the soft ones wherever they are: also between the ticks.
    fn soft_starts(&self, bank: &Bank, loud: f32) -> Vec<(f64, f64)> {
        let mut song = Song { left: self.left.clone(), strikes: self.strikes.clone(), playing: self.playing.clone() };
        let [round, ..] = &LAST;
        let floor = loud * round.floor;
        song.find(bank, floor, round);
        song.improve(bank, floor, round.share, 0);
        song.improve(bank, floor, round.share, 12);
        song.strikes.iter().map(|s| (s.at as f64 / 2. / RATE as f64, (s.notes.iter().map(|n| n.1 * n.1 * bank.power(n.0)).sum::<f32>() / loud).sqrt() as f64)).collect()
    }

    /// How many times as many ticks the song has, if it has more than are known. Soft notes on ticks that no loud one is on are found
    /// by how much more is explained with strikes there than with some a little beside, where nothing begins.
    fn between(&self, bank: &Bank, pace: &Paces) -> Option<f64> {
        // some of the song is enough: from its middle, as it plays there with all it has
        const LONG: usize = 24 * RATE as usize;
        let from = (self.left.len().saturating_sub(LONG)) / 2;
        let to = (from + LONG).min(self.left.len());
        let strikes: Vec<Strike> = self.strikes.iter().filter(|s| (from..to).contains(&(s.at / 2))).map(|s| Strike { at: s.at - 2 * from, notes: s.notes.clone() }).collect();
        let ticks: Vec<f64> = pace.all(self.left.len() as f64 / RATE as f64).iter().map(|t| t.0 * RATE as f64 - from as f64).collect();
        let explained = |part: Option<f64>| {
            let mut song = Song { left: self.left[from..to].to_vec(), strikes: strikes.clone(), playing: self.playing.clone() };
            if let Some(part) = part {
                let new = ticks.windows(2).map(|t| t[0] + part * (t[1] - t[0])).filter(|at| *at >= 0. && *at + 2000. < LONG as f64);
                song.strikes.extend(new.map(|at| Strike { at: (2. * at) as usize, notes: Vec::new() }));
                song.strikes.sort_by_key(|s| s.at);
            }
            let old: std::collections::HashSet<usize> = strikes.iter().map(|s| s.at).collect();
            song.offer(bank, 0.45);
            // what is left of noise is like noise wherever that is put
            song.strikes.iter_mut().filter(|s| !old.contains(&s.at)).for_each(|s| s.notes.retain(|n| !DRUMS.contains(&(n.0 / KEYS)) && n.0 / KEYS < ORB));
            let times: Vec<Option<(f64, f64, f64)>> = song.strikes.iter().map(|s| (!old.contains(&s.at)).then_some((s.at as f64 / 2., 0.006 * RATE as f64, 0.003 * RATE as f64))).collect();
            song.retime(bank, &times);
            (0..12).for_each(|_| song.settle(bank, 0));
            dot(&song.left, &song.left)
        };
        let without = explained(None);
        let gain = |part: f64| without - explained(Some(part));
        let [quarter, third, half, two_thirds, three_quarters] = [1. / 4., 1. / 3., 1. / 2., 2. / 3., 3. / 4.].map(gain);
        let twice = half / quarter.max(three_quarters).max(1e-9);
        // a swinging song may have only the last of three
        let thrice = third.max(two_thirds) / half.max(quarter.min(three_quarters)).max(1e-9);
        if crate::lab::num("SHOW", 0.) > 0. {
            eprintln!("between: twice {twice:.2} thrice {thrice:.2} of {without:.3}: {quarter:.3} {third:.3} {half:.3} {two_thirds:.3} {three_quarters:.3}");
        }
        // where all is explained already, nothing is left that could tell
        let least = 0.02 * without;
        if twice > 1.3 && half > least { Some(2.) } else { (thrice > 1.3 && third.max(two_thirds) > least).then_some(3.) }
    }

    /// Gives every strike the notes that are played up to `seconds` from it, silent so far. A soft note that comes back on every tick
    /// is easily taken for the end of the one before it: only when all of them may play does it show which do.
    fn offer(&mut self, bank: &Bank, seconds: f64) {
        let far = (seconds * 2. * RATE as f64) as usize;
        let more: Vec<Vec<(usize, f32)>> = (0..self.strikes.len())
            .map(|i| {
                let at = self.strikes[i].at;
                let mut seen = vec![false; bank.count];
                self.strikes[i].notes.iter().for_each(|n| seen[n.0] = true);
                let before = self.strikes[..i].iter().rev().take_while(|s| at - s.at <= far);
                let after = self.strikes[i + 1..].iter().take_while(|s| s.at - at <= far);
                before.chain(after).flat_map(|s| &s.notes).filter(|n| !std::mem::replace(&mut seen[n.0], true)).map(|n| (n.0, 0.)).collect()
            })
            .collect();
        self.strikes.iter_mut().zip(more).for_each(|(s, more)| s.notes.extend(more));
    }

    /// Puts a strike on every tick that has none. Gives for all strikes when they should begin by the clear ones around, how far they
    /// may be from there and how far they usually are, in samples. Clear strikes stay where they are.
    fn fill(&mut self, bank: &Bank, pace: &Paces, clear: f32) -> Vec<Option<(f64, f64, f64)>> {
        let second = |s: &Strike| s.at as f64 / 2. / RATE as f64;
        let energy = |s: &Strike| s.notes.iter().map(|n| n.1 * n.1 * bank.power(n.0)).sum::<f32>();
        let sure: Vec<(f64, f64)> = self.strikes.iter().filter(|s| energy(s) > clear).map(|s| (second(s), pace.nearest(second(s)).1)).collect();
        // how far off their ticks the clear ones around a moment are, in the middle
        let middle = |mut all: Vec<f64>| {
            all.sort_by(f64::total_cmp);
            all.get(all.len() / 2).copied()
        };
        let off = |at: f64| {
            let near = sure.partition_point(|s| s.0 < at);
            let around = &sure[near.saturating_sub(5)..(near + 5).min(sure.len())];
            middle(around.iter().filter(|s| (s.0 - at).abs() < 4.).map(|s| s.1).collect()).unwrap_or(0.)
        };
        let usual = (1.5 * middle(together(sure.len(), |i| (sure[i].1 - off(sure[i].0)).abs())).unwrap_or(0.004)).clamp(0.0005, 0.01);
        let taken: std::collections::HashSet<(usize, i64)> = self.strikes.iter().map(|s| pace.nearest(second(s)).0).collect();
        let ticks = pace.all(self.left.len() as f64 / RATE as f64);
        let near = ticks.first().map_or(0.0125, |t| t.1);
        for (at, _) in ticks {
            if !taken.contains(&pace.nearest(at).0) {
                self.strikes.push(Strike { at: ((at + off(at)).max(0.) * 2. * RATE as f64) as usize, notes: Vec::new() });
            }
        }
        self.strikes.sort_by_key(|s| s.at);
        let samples = RATE as f64;
        together(self.strikes.len(), |i| {
            let s = &self.strikes[i];
            let at = second(s);
            (energy(s) <= clear).then(|| ((at - pace.nearest(at).1 + off(at)) * samples, near * samples, usual * samples))
        })
    }

    /// Moves the strikes to where their notes fit best, not far from where they should be: see [`Song::fill`].
    fn retime(&mut self, bank: &Bank, times: &[Option<(f64, f64, f64)>]) {
        const SIZE: usize = 8192;
        const LENGTH: usize = 4096;
        let fft = Fft::new(SIZE);
        let short: Vec<&[f32]> = bank.waves[0].iter().map(|w| &w[..w.len().min(LENGTH)]).collect();
        let spectra = together(bank.count, |i| {
            let (mut re, mut im) = (vec![0f32; SIZE], vec![0f32; SIZE]);
            re[..short[i].len()].copy_from_slice(short[i]);
            fft.run(&mut re, &mut im);
            (re, im)
        });
        // the strikes are looked at each for itself, with the others as they were
                let found = together(self.strikes.len(), |i| {
            let s = &self.strikes[i];
            let (should, near, usual) = times[i]?;
            if s.notes.is_empty() {
                return None;
            }
            let from = (should - near).max(0.) as usize;
            let reach = (2. * near) as usize;
            let end = (from + SIZE).min(self.left.len());
            if from + LENGTH + reach >= end {
                return None;
            }
            let mut here = self.left[from.saturating_sub(64)..end].to_vec();
            put(&mut here, from.saturating_sub(64), bank, s, 1.);
            here.drain(..from.min(64));
            let (mut xr, mut xi) = (here.clone(), vec![0f32; SIZE]);
            xr.resize(SIZE, 0.);
            fft.run(&mut xr, &mut xi);
            let tracks: Vec<Vec<f32>> = s
                .notes
                .iter()
                .map(|n| {
                    let (wr, wi) = &spectra[n.0];
                    // the inverse transform by a forward one of the conjugate
                    let mut re: Vec<f32> = (0..SIZE).map(|k| xr[k] * wr[k] + xi[k] * wi[k]).collect();
                    let mut im: Vec<f32> = (0..SIZE).map(|k| xr[k] * wi[k] - xi[k] * wr[k]).collect();
                    fft.run(&mut re, &mut im);
                    re.truncate(reach + 1);
                    re.iter_mut().for_each(|v| *v /= SIZE as f32);
                    re
                })
                .collect();
            let n = s.notes.len();
            let products: Vec<f32> = (0..n * n).map(|p| dot(short[s.notes[p / n].0], short[s.notes[p % n].0])).collect();
            let mut volumes = vec![0f32; n];
            let gains: Vec<f32> = (0..=reach)
                .map(|t| {
                    for _ in 0..3 {
                        for a in 0..n {
                            let others: f32 = (0..n).map(|b| products[a * n + b] * volumes[b]).sum::<f32>() - products[a * n + a] * volumes[a];
                            volumes[a] = ((tracks[a][t] - others) / products[a * n + a]).max(0.);
                        }
                    }
                    (0..n).map(|a| volumes[a] * (2. * tracks[a][t] - (0..n).map(|b| products[a * n + b] * volumes[b]).sum::<f32>())).sum()
                })
                .collect();
            let best = gains.iter().copied().fold(0f32, f32::max);
            let noise = (dot(&here[..LENGTH], &here[..LENGTH]) - best).max(1e-9) / LENGTH as f32 * 6.;
            let score = |t: usize| gains[t] / (2. * noise) - ((from + t) as f32 - should as f32).powi(2) / (2. * (usual * usual) as f32);
            (0..=reach).max_by(|&a, &b| score(a).total_cmp(&score(b))).map(|t| 2 * (from + t))
        });
        for (i, at) in found.into_iter().enumerate() {
            if let Some(at) = at {
                put(&mut self.left, 0, bank, &self.strikes[i], 1.);
                self.strikes[i].at = at;
                self.strikes[i].notes.iter_mut().for_each(|n| n.1 = 0.);
            }
        }
        self.strikes.sort_by_key(|s| s.at);
    }

    /// For trying things out: how each sound that plays is tuned, beside how examples/song.rs makes it. Goes before release.
    fn report(&self, bank: &Bank, energy: f32, when: &str) {
        eprintln!("REPORT {when}: left {:.4}, {} strikes", dot(&self.left, &self.left) / energy, self.strikes.len());
        if crate::lab::num("SHOW", 0.) > 2. {
            for s in &self.strikes {
                let part = &self.left[s.at / 2..(s.at / 2 + 2205).min(self.left.len())];
                let notes = s.notes.iter().map(|n| format!("{}/{}:{:.2}", n.0 / KEYS, n.0 % KEYS + 33, n.1)).collect::<Vec<_>>().join(" ");
                eprintln!("  at {:.4} left {:.2} {notes}", s.at as f64 / 2. / RATE as f64 - FRONT as f64 / RATE as f64 - 0.4, dot(part, part));
            }
        }
        for i in (0..bank.count).filter(|_| crate::lab::num("SHOW", 0.) > 1.) {
            let all: Vec<f32> = self.strikes.iter().flat_map(|s| &s.notes).filter(|n| n.0 == i).map(|n| n.1).collect();
            if !all.is_empty() {
                eprintln!("  sound {} key {} x{} cents {:.2} (made with {:.2}) long {:.2} s power {:.3} volume {:.2}", i / KEYS, i % KEYS + 33, all.len(), bank.cents[i], -6. + 0.8 * ((i % KEYS) as f32 - 12.), bank.lengths[i] as f32 / RATE as f32, bank.power(i), all.iter().sum::<f32>() / all.len() as f32);
            }
        }
    }

    /// Takes away the notes that hold less energy than `floor`, or than a `share` of the loudest of their strike.
    fn drop_faint(&mut self, bank: &Bank, floor: f32, share: f32) {
        for i in 0..self.strikes.len() {
            let energy = |n: &(usize, f32)| n.1 * n.1 * bank.power(n.0);
            let top = self.strikes[i].notes.iter().filter(|n| !is_effect(n.0)).map(energy).fold(0f32, f32::max);
            let (stay, go) = self.strikes[i].notes.iter().partition(|n| energy(n) >= floor.max(share * share * top));
            let gone = Strike { at: self.strikes[i].at, notes: go };
            put(&mut self.left, 0, bank, &gone, 1.);
            self.strikes[i].notes = stay;
        }
        self.strikes.retain(|s| !s.notes.is_empty());
    }

    fn sweep(&mut self, bank: &Bank, slide: usize, anew: Option<(f32, f32)>) {
        // pieces that are no neighbours don't touch each other's sound, so half of them can be worked on at a time
        const PIECE: usize = 8 * RATE as usize;
        // the game's longest sounds take that long on the lowest keys
        const TAIL: usize = PIECE - 64;
        let count = self.left.len().div_ceil(PIECE);
        for odd in 0..2 {
            let pieces: Vec<usize> = (odd..count).step_by(2).collect();
            let done = together(pieces.len(), |p| {
                let from = pieces[p] * PIECE;
                let first = self.strikes.partition_point(|s| s.at < 2 * from);
                let end = self.strikes.partition_point(|s| s.at < 2 * (from + PIECE));
                let start = from.saturating_sub(64);
                let mut left = self.left[start..(from + PIECE + TAIL).min(self.left.len())].to_vec();
                let mut mine = self.strikes[first..end].to_vec();
                for i in 0..mine.len() {
                    let before = if i > 0 { mine[i - 1].at + 8 } else { 2 * from };
                    let after = mine.get(i + 1).map_or(usize::MAX, |s| s.at);
                    self.strike(bank, &mut mine[i], &mut left, start, (before, after), slide, anew);
                }
                (first, start, left, mine)
            });
            for (first, start, left, mine) in done {
                self.left[start..start + left.len()].copy_from_slice(&left);
                for (i, strike) in mine.into_iter().enumerate() {
                    self.strikes[first + i] = strike;
                }
            }
        }
        self.strikes.retain(|s| !s.notes.is_empty());
        self.strikes.sort_by_key(|s| s.at);
    }

    /// Works on one strike. `left` begins at the sample `start`.
    #[allow(clippy::too_many_arguments)]
    fn strike(&self, bank: &Bank, strike: &mut Strike, left: &mut [f32], start: usize, (before, after): (usize, usize), slide: usize, anew: Option<(f32, f32)>) {
        put(left, start, bank, strike, 1.);
        let products = |at: usize, notes: &[(usize, f32)]| {
            let (from, waves) = bank.at(at);
            notes.iter().map(|n| dot(&left[(from - start).min(left.len())..], &waves[n.0])).collect::<Vec<f32>>()
        };
        // a high tone fits nearly as well some whole waves earlier or later, but then the notes beside it don't
        let high = slide >= 12 && anew.is_some() && strike.notes.iter().any(|n| n.0 / KEYS >= ORB);
        let slide = if high { 32 } else { slide };
        // the places it may be at, best first
        let mut places = vec![(strike.at, 0.)];
        if slide > 0 && !strike.notes.is_empty() {
            let all = strike.at.saturating_sub(slide).max(before).max(2 * start)..=(strike.at + slide).min(after.saturating_sub(8));
            let fits: Vec<(usize, f32)> = all.map(|at| (at, fit(&mut strike.notes.clone(), &products(at, &strike.notes), bank, 6))).collect();
            let at = |i: usize| fits.get(i).map_or(f32::MIN, |f| f.1);
            let mut tops: Vec<(usize, f32)> = (0..fits.len()).filter(|&i| at(i) >= at(i + 1) && (i == 0 || at(i) >= at(i - 1))).map(|i| fits[i]).collect();
            tops.sort_by(|a, b| b.1.total_cmp(&a.1));
            if !tops.is_empty() {
                places = tops;
            }
        }
        strike.at = places[0].0;
        let room = |at: usize| left.len().saturating_sub(bank.at(at).0 - start);
        if room(strike.at) < 200 {
            strike.notes.clear();
            return;
        }
        if let Some((floor, share)) = anew {
            let least = if high { 0.7 * places[0].1 } else { f32::MAX };
            let tries = places.iter().enumerate().filter(|(i, p)| *i == 0 || *i < 7 && p.1 > least && room(p.0) >= 200);
            let found = tries.map(|(_, &(at, _))| {
                let (from, waves) = bank.at(at);
                let here = &left[from - start..];
                // a loud sound of another kind doesn't make the notes beside it less clear
                let mut around = here[..here.len().min(RATE as usize / 10)].to_vec();
                strike.notes.iter().filter(|n| is_effect(n.0)).for_each(|n| add(&mut around, &waves[n.0], -n.1));
                let loud: f32 = strike.notes.iter().filter(|n| is_effect(n.0)).map(|n| n.1 * n.1 * bank.power(n.0)).sum();
                let part = ((from as f64 / RATE as f64 / PART) as usize).min(self.playing.len() - 1);
                let all: Vec<f32> = waves.iter().map(|w| dot(here, w)).collect();
                let mut notes = choose(all.clone(), bank, &self.playing[part], floor.max(share * dot(&around, &around)), INEXACT * loud);
                let own: Vec<f32> = notes.iter().map(|n| all[n.0]).collect();
                let explained = fit(&mut notes, &own, bank, 1);
                (at, notes, explained)
            });
            let best = found.max_by(|a, b| a.2.total_cmp(&b.2)).unwrap();
            (strike.at, strike.notes) = (best.0, best.1);
        } else {
            let products = products(strike.at, &strike.notes);
            fit(&mut strike.notes, &products, bank, 20);
        }
        put(left, start, bank, strike, -1.);
    }

    /// Chooses the notes of strikes anew that leave much of what is there: with each sound beginning where it fits best, as noise fits
    /// nowhere else, and without each of the notes they have, which may keep the right ones away. Tells how many were changed.
    fn reconsider(&mut self, bank: &Bank, floor: f32, share: f32) -> usize {
        const LENGTH: usize = 2205;
        /// No more strikes than these, and how far they may move, in samples.
        const COUNT: usize = 40;
        const FAR: usize = 170;
        let rest = |song: &Self, s: &Strike| {
            let part = &song.left[(s.at / 2).min(song.left.len())..(s.at / 2 + LENGTH).min(song.left.len())];
            dot(part, part)
        };
        let mut worst: Vec<(f32, usize)> = self.strikes.iter().map(|s| (rest(self, s), s.at)).filter(|w| w.0 > 10. * floor).collect();
        worst.sort_by(|a, b| b.0.total_cmp(&a.0));
        worst.truncate(COUNT);
        let mut changed = 0;
        for (_, at) in worst {
            let Some(i) = self.strikes.iter().position(|s| s.at == at) else { continue };
            // the one before it may have been changed since
            let rest = rest(self, &self.strikes[i]);
            let strike = self.strikes[i].clone();
            put(&mut self.left, 0, bank, &strike, 1.);
            let first = (at / 2).saturating_sub(FAR);
            let whole = dot(&self.left[at / 2..(at / 2 + LENGTH).min(self.left.len())], &self.left[at / 2..]);
            let mut best = None;
            if rest > 0.05 * whole {
                let part = ((at as f64 / 2. / RATE as f64 / PART) as usize).min(self.playing.len() - 1);
                let least = floor.max(share * whole);
                let around = &self.left[first..(first + 2 * FAR + 4000).min(self.left.len())];
                let mut places = peaks(around, bank, &|_, instrument| self.playing[part][instrument], 2000, least, 3);
                places.retain(|p| p.at <= 2 * FAR);
                places.sort_by(|a, b| b.gain.total_cmp(&a.gain));
                let from = i.checked_sub(1).map_or(0, |i| self.strikes[i].at + 8);
                let to = self.strikes.get(i + 1).map_or(usize::MAX, |s| s.at - 8);
                let mut tries: Vec<(usize, Option<usize>)> = (0..=strike.notes.len()).map(|n| (at, strike.notes.get(n).map(|n| n.0))).collect();
                // and half a sample to both sides of the places
                let new = places.iter().take(12).flat_map(|p| [0, 1, 2].map(|half| (2 * (first + p.at) + half).saturating_sub(1)));
                tries.extend(new.filter(|at| (from..=to).contains(at)).map(|at| (at, None)));
                let loud: f32 = strike.notes.iter().filter(|n| is_effect(n.0)).map(|n| n.1 * n.1 * bank.power(n.0)).sum();
                let worth = |at: usize, notes: &[(usize, f32)]| {
                    let (from, waves) = bank.at(at);
                    let products: Vec<f32> = notes.iter().map(|n| dot(&self.left[from..], &waves[n.0])).collect();
                    fit(&mut notes.to_vec(), &products, bank, 20) - least * notes.len() as f32
                };
                let now = worth(at, &strike.notes);
                let found = together(tries.len(), |t| {
                    let (at, without) = tries[t];
                    let (from, waves) = bank.at(at);
                    // what explains nothing isn't chosen
                    let products = waves.iter().enumerate().map(|(n, wave)| if Some(n) == without { f32::MIN } else { dot(&self.left[from..], wave) }).collect();
                    let notes = choose(products, bank, &self.playing[part], least, INEXACT * loud);
                    (worth(at, &notes), Strike { at, notes })
                });
                best = found.into_iter().max_by(|a, b| a.0.total_cmp(&b.0)).filter(|b| b.0 > now + 0.25 * rest && !b.1.notes.is_empty());
            }
            changed += usize::from(best.is_some());
            let strike = best.map_or(strike, |b| b.1);
            put(&mut self.left, 0, bank, &strike, -1.);
            self.strikes[i] = strike;
        }
        self.strikes.sort_by_key(|s| s.at);
        changed
    }

    /// Finds how much off every sound in use is, by `length` samples of its loudest notes. A key is as much off on all instruments,
    /// and neither are its neighbours far from it: what strays from their curve was misheard.
    fn tune(&mut self, bank: &mut Bank, length: usize, reach: f32, step: f32) {
        let mut uses: Vec<Vec<(f32, usize)>> = vec![Vec::new(); bank.count];
        for s in &self.strikes {
            s.notes.iter().for_each(|n| uses[n.0].push((n.1, s.at)));
        }
        let cents = together(bank.count, |i| {
            let mut all = uses[i].clone();
            all.sort_by(|a, b| b.0.total_cmp(&a.0));
            let n = length.min(bank.waves[0][i].len());
            // a wrong tuning is as good as the right one if the strike is off too: it is tried a little earlier and later
            let slide = 4;
            let places: Vec<(usize, Vec<f32>)> = all
                .iter()
                .filter(|(_, at)| *at >= slide && (at + slide) / 2 + n < self.left.len())
                .take(16)
                .map(|&(volume, at)| {
                    let first = (at - slide) / 2;
                    let mut alone = self.left[first..(at + slide) / 2 + n].to_vec();
                    let (from, waves) = bank.at(at);
                    add(&mut alone[from - first..], &waves[i], volume);
                    ((at - slide) % 2, alone)
                })
                .collect();
            let old = bank.cents[i];
            let fit = |cents: f32| {
                let waves = bank.waves(i, cents, n);
                let power = dot(&waves[0], &waves[0]);
                let best = |half: usize, alone: &[f32]| (half..=half + 2 * slide).map(|h| dot(&alone[h / 2..][..n], &waves[h % 2])).fold(0f32, f32::max);
                places.iter().map(|(half, alone)| best(*half, alone).powi(2)).sum::<f32>() / power * (1. - (cents - old).abs() * 0.0003)
            };
            if places.is_empty() {
                return Tuned { cents: old, sure: 0., fits: Vec::new() };
            }
            let tries: Vec<f32> = (0..=(2. * reach / step) as usize).map(|k| old - reach + k as f32 * step).filter(|c| (-26. ..=14.).contains(c)).collect();
            let all: Vec<f32> = tries.iter().map(|&c| fit(c)).collect();
            let best = (0..all.len()).max_by(|&a, &b| all[a].total_cmp(&all[b])).unwrap();
            // a long sound goes out of step even by a twentieth of that
            let (mut cents, mut most, mut far) = (tries[best], all[best], step / 2.);
            while far > 0.01 {
                for near in [cents - far, cents + far] {
                    let fit = fit(near);
                    if fit > most {
                        (cents, most) = (near, fit);
                    }
                }
                far /= 2.;
            }
            // sure if it fits well there and worse a little beside
            let own: f32 = places.iter().map(|(_, alone)| dot(&alone[..n], alone)).sum();
            let count = places.len() as f32;
            let fits = tries.iter().zip(&all).map(|(&c, fit)| (c, fit / own.max(1e-12) * count)).collect();
            Tuned { cents, sure: (all[best] / own.max(1e-12)).powi(2) * count, fits }
        });
        // by short pieces, what sounds along with a note bends its tuning
        let cents = curved(&cents, length > 5000);
        for s in &self.strikes {
            put(&mut self.left, 0, bank, s, 1.);
        }
        bank.cents = cents;
        bank.refresh();
        for s in &self.strikes {
            put(&mut self.left, 0, bank, s, -1.);
        }
    }

    /// Takes away the notes that don't explain `times` as much as their sound does a little earlier and later, where it isn't.
    fn drop_doubtful(&mut self, bank: &Bank, times: f32) {
        let good = together(self.strikes.len(), |i| {
            let s = &self.strikes[i];
            let from = s.at / 2;
            let sure = |&(i, volume): &(usize, f32)| {
                let wave = &bank.waves[0][i];
                let places = (1..=18).map(|k| k * 71).flat_map(|far| [from.checked_sub(far), Some(from + far)]).flatten().filter(|at| at + 400 < self.left.len());
                let (sum, count) = places.map(|at| dot(&self.left[at..], wave).powi(2)).fold((0f32, 0f32), |(sum, count), v| (sum + v, count + 1.));
                let power = bank.power(i);
                volume * volume * power >= times * sum / count.max(1.) / power
            };
            s.notes.iter().map(sure).collect::<Vec<bool>>()
        });
        for (s, good) in self.strikes.iter_mut().zip(good) {
            let (stay, go): (Vec<_>, Vec<_>) = s.notes.iter().zip(good).partition(|n| n.1);
            let gone = Strike { at: s.at, notes: go.into_iter().map(|n| *n.0).collect() };
            let stay = stay.into_iter().map(|n| *n.0).collect();
            put(&mut self.left, 0, bank, &gone, 1.);
            s.notes = stay;
        }
        self.strikes.retain(|s| !s.notes.is_empty());
    }

    /// Instruments that only ever add a little beside others aren't played: they patch up what the real ones left.
    fn choose_instruments(&mut self, bank: &Bank, clear: f32) {
        let count = bank.count / KEYS;
        // for each part and instrument, the energy that only it explains, and how many notes are clearly it
        let mut worth = vec![vec![(0f32, 0f32); count]; self.playing.len()];
        let each = together(self.strikes.len(), |i| {
            let notes = &self.strikes[i].notes;
            (0..notes.len()).map(|n| (notes[n].0 / KEYS, notes[n].1.powi(2) * own(notes, n, bank))).collect::<Vec<_>>()
        });
        for (s, each) in self.strikes.iter().zip(&each) {
            let whole: f32 = s.notes.iter().filter(|n| !is_effect(n.0)).map(|n| n.1 * n.1 * bank.power(n.0)).sum();
            let part = ((s.at as f64 / 2. / RATE as f64 / PART) as usize).min(worth.len() - 1);
            for &(instrument, energy) in each.iter().filter(|e| e.0 <= ORB) {
                worth[part][instrument].0 += energy;
                worth[part][instrument].1 += f32::from(energy > clear && energy > 0.12 * whole);
            }
        }
        for part in 0..worth.len() {
            let near = &worth[part.saturating_sub(1)..(part + 2).min(worth.len())];
            let sum: Vec<(f32, f32)> = (0..count).map(|i| near.iter().fold((0., 0.), |s, w| (s.0 + w[i].0, s.1 + w[i].1))).collect();
            let all = sum.iter().fold((0., 0.), |s, w| (s.0 + w.0, s.1 + w.1));
            self.playing[part] = sum.iter().enumerate().map(|(i, w)| i > ORB || w.0 >= 0.012 * all.0 || w.0 >= 0.005 * all.0 && w.1 >= 0.02 * all.1).collect();
        }
    }

    /// How much of the energy right after a strike is explained where that went best: a tenth of the stronger strikes is above it.
    fn explained(&self, whole: &[f32]) -> f32 {
        const LENGTH: usize = 1300;
        let mut all: Vec<(f32, f32)> = self
            .strikes
            .iter()
            .filter(|s| s.at / 2 + LENGTH < whole.len())
            .map(|s| {
                let [before, after] = [whole, &self.left].map(|sound| &sound[s.at / 2..][..LENGTH]).map(|sound| dot(sound, sound));
                (before, 1. - after / before.max(1e-12))
            })
            .collect();
        all.sort_by(|a, b| b.0.total_cmp(&a.0));
        all.truncate(all.len().div_ceil(2));
        all.sort_by(|a, b| a.1.total_cmp(&b.1));
        all.get(all.len() * 9 / 10).map_or(0., |s| s.1)
    }

    /// When strikes begin, in seconds, and how strong they are, without the weak ones.
    fn starts(&self, bank: &Bank) -> Vec<(f64, f64)> {
        // other sounds may be far louder than the notes: they count as much as a strike of these does
        let energy = |s: &Strike, effects: bool| s.notes.iter().filter(|n| is_effect(n.0) == effects).map(|n| (n.1 * n.1 * bank.power(n.0)) as f64).sum::<f64>().sqrt();
        let mut notes: Vec<f64> = self.strikes.iter().map(|s| energy(s, false)).filter(|e| *e > 0.).collect();
        notes.sort_by(f64::total_cmp);
        let usual = notes.get(notes.len() / 2).copied().unwrap_or(f64::MAX);
        let all: Vec<(f64, f64)> = self.strikes.iter().map(|s| (s.at as f64 / 2. / RATE as f64, energy(s, false).max(energy(s, true).min(usual)))).collect();
        let mut sorted: Vec<f64> = all.iter().map(|s| s.1).collect();
        sorted.sort_by(f64::total_cmp);
        let strong = sorted.get(sorted.len() * 9 / 10).map_or(0., |s| s * 0.2);
        all.into_iter().filter(|s| s.1 > strong).collect()
    }

    /// Takes away the empty strikes that are on no tick, or on one that has notes.
    fn only_new_ticks(&mut self, pace: Option<&Paces>) {
        let Some(pace) = pace else { return };
        let place = |s: &Strike| pace.place(s.at as f64 / 2. / RATE as f64);
        let taken: std::collections::HashSet<(usize, i64)> = self.strikes.iter().filter(|s| !s.notes.is_empty()).filter_map(place).collect();
        self.strikes.retain(|s| !s.notes.is_empty() || place(s).is_some_and(|tick| !taken.contains(&tick)));
    }

    /// Takes away the strikes that are on no tick, and all but the strongest on each.
    fn only_ticks(&mut self, bank: &Bank, pace: Option<&Paces>) {
        let Some(pace) = pace else { return };
        let mut stay: Vec<((usize, i64), f32, Strike)> = Vec::new();
        for s in std::mem::take(&mut self.strikes) {
            let energy: f32 = s.notes.iter().map(|n| n.1 * n.1 * bank.power(n.0)).sum();
            let gone = match (pace.place(s.at as f64 / 2. / RATE as f64), stay.last_mut()) {
                (None, _) => s,
                (Some(tick), Some(last)) if last.0 == tick => {
                    if energy > last.1 {
                        last.1 = energy;
                        std::mem::replace(&mut last.2, s)
                    } else {
                        s
                    }
                }
                (Some(tick), _) => {
                    stay.push((tick, energy, s));
                    continue;
                }
            };
            put(&mut self.left, 0, bank, &gone, 1.);
        }
        self.strikes = stay.into_iter().map(|s| s.2).collect();
    }

    /// Every note's volume on both sides.
    fn volumes(&self, bank: &Bank, sides: &[Vec<f32>]) -> Vec<Vec<[f32; 2]>> {
        let difference: Vec<f32> = sides[0].iter().zip(&sides[1]).map(|(l, r)| l - r).collect();
        if dot(&difference, &difference) < 1e-3 * dot(&sides[0], &sides[0]).max(dot(&sides[1], &sides[1])) {
            return self.strikes.iter().map(|s| s.notes.iter().map(|n| [n.1; 2]).collect()).collect();
        }
        let each = together(2, |side| {
            let mut song = Song { left: sides[side].clone(), strikes: self.strikes.clone(), playing: self.playing.clone() };
            for s in &song.strikes {
                put(&mut song.left, 0, bank, s, -1.);
            }
            let mut volumes: Vec<Vec<f32>> = Vec::new();
            for _ in 0..3 {
                volumes.clear();
                for i in 0..song.strikes.len() {
                    let mut s = std::mem::take(&mut song.strikes[i]);
                    put(&mut song.left, 0, bank, &s, 1.);
                    let (from, waves) = bank.at(s.at);
                    let products: Vec<f32> = s.notes.iter().map(|n| dot(&song.left[from..], &waves[n.0])).collect();
                    fit(&mut s.notes, &products, bank, 20);
                    put(&mut song.left, 0, bank, &s, -1.);
                    volumes.push(s.notes.iter().map(|n| n.1).collect());
                    song.strikes[i] = s;
                }
            }
            volumes
        });
        each[0].iter().zip(&each[1]).map(|(l, r)| l.iter().zip(r).map(|(&l, &r)| [l, r]).collect()).collect()
    }
}

/// Adds a strike `times` to a sound that begins at the sample `start`.
fn put(sound: &mut [f32], start: usize, bank: &Bank, strike: &Strike, times: f32) {
    let (from, waves) = bank.at(strike.at);
    let from = (from - start).min(sound.len());
    for (i, volume) in strike.notes.iter().filter(|n| n.1 > 0.) {
        add(&mut sound[from..], &waves[*i], times * volume);
    }
}

/// The song as note blocks on ticks.
fn written(song: &Song, volumes: &[Vec<[f32; 2]>], pace: Option<&Paces>, own: Vec<String>, least: f32) -> Tune {
    let times: Vec<f64> = song.strikes.iter().map(|s| s.at as f64 / 2. / RATE as f64).collect();
    let start = times[0];
    // without a pace, Minecraft's own ticks
    let (ticks, rate) = pace.map_or_else(|| (times.iter().map(|t| ((t - start) * FASTEST).round() as i64).collect(), FASTEST), |p| p.written(&times));
    let first = ticks.iter().copied().min().unwrap_or(0);
    let mut blocks: Vec<Block> = Vec::new();
    for ((s, volumes), tick) in song.strikes.iter().zip(volumes).zip(ticks) {
        let tick = (tick - first) as u32;
        for (&(i, _), &[l, r]) in s.notes.iter().zip(volumes) {
            let (instrument, key) = (i / KEYS, (i % KEYS) as i32);
            let volume = l.max(r);
            let block = Block { tick, instrument: instrument as u8, key: (MIDDLE - 12 + key) as u8, volume, pan: (r - l) / l.max(r).max(1e-9) };
            match blocks.iter_mut().rev().take_while(|b| b.tick == tick).find(|b| (b.instrument, b.key) == (block.instrument, block.key)) {
                Some(b) => b.volume = b.volume.max(volume),
                None => blocks.push(block),
            }
        }
    }
    // the loudest are at full volume, but for a few that may stand out
    let mut sorted: Vec<f32> = blocks.iter().map(|b| b.volume).collect();
    sorted.sort_by(f32::total_cmp);
    let full = sorted.get(sorted.len() * 98 / 100).map_or(1., |v| v.max(1e-9));
    blocks.iter_mut().for_each(|b| b.volume = (b.volume / full).min(1.));
    blocks.retain(|b| b.volume >= least);
    Tune { blocks, grid: Grid { rate, start: start - FRONT as f64 / RATE as f64, steady: pace.is_some() }, own }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wave_out_of_tune_keeps_its_high_tones() {
        let mut z = 1u64;
        let noise: Vec<f32> = (0..30000).map(|i| {
            z = z.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((z >> 33) as f32 / (1u64 << 31) as f32 - 0.5) * (-i as f32 / 8000.).exp()
        }).collect();
        let bank = Bank::new(&[&noise]);
        for (key, cents) in [(3, -14.3), (12, -7.1), (20, 3.3)] {
            let recorded = sharpen(&resample(&faster(&noise, 2f64.powf(key as f64 / 12. - 1. + cents as f64 / 1200.)), sounds::RATE, RATE));
            let [wave, _] = bank.waves(key, cents, usize::MAX);
            let alike = dot(&recorded, &wave).powi(2) / dot(&recorded, &recorded) / dot(&wave, &wave);
            assert!(alike > 0.999, "key {key}: only {alike} of it");
        }
    }

    #[test]
    fn keys_are_off_as_in_the_game_or_not_at_all() {
        let tuned = |at: f32, slope: f32| (0..KEYS).map(|k| if k % 6 == 0 { (at + slope * (k as f32 - 12.), 1.) } else { (0., 0.) }).collect::<Vec<_>>();
        assert_eq!(usual(&tuned(-6., 0.8)), USUAL[0]);
        assert_eq!(usual(&tuned(0.2, 0.)), USUAL[1]);
    }
}
