//! From a file to files.

use crate::blocks::{self, Heard};
use crate::nbs::{self, Block};
use crate::tempo::Grid;
use crate::transcribe::{self, Music, Settings};
use crate::{audio, midi, sounds};
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Detail {
    Less,
    Normal,
    More,
}

#[derive(Clone, Copy, Debug)]
pub struct Options {
    pub midi: bool,
    pub drums: bool,
    pub detail: Detail,
}

impl Default for Options {
    fn default() -> Self {
        Self { midi: false, drums: true, detail: Detail::Normal }
    }
}

/// How the notes were found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    /// The recording is of note blocks, and these are they.
    Blocks,
    /// It is other music, written down for note blocks.
    Listening,
    /// The same, but it might be of note blocks: there is no Minecraft here to compare their sounds with.
    NoSounds,
}

#[derive(Clone, Debug)]
pub struct Done {
    pub files: Vec<PathBuf>,
    pub notes: usize,
    pub drums: usize,
    pub grid: Grid,
    pub seconds: f64,
    pub way: Way,
}

/// Turns a recording into an .nbs file beside it (and a .mid, if wanted). None if `progress` stopped it. Nothing is overwritten.
pub fn convert(from: &Path, options: &Options, progress: &(dyn Fn(f32) -> bool + Sync)) -> Result<Option<Done>, String> {
    convert_with(from, options, sounds::load().as_ref(), progress)
}

/// The same, with other sounds of note blocks than Minecraft's or none.
pub fn convert_with(from: &Path, options: &Options, sounds: Option<&sounds::Library>, progress: &(dyn Fn(f32) -> bool + Sync)) -> Result<Option<Done>, String> {
    progress(0.);
    let sound = audio::read(from)?;
    let seconds = sound.left.len() as f64 / sound.rate as f64;
    let strict = match options.detail {
        Detail::Less => 1.,
        Detail::Normal => 0.,
        Detail::More => -1.,
    };
    // how far it got while trying note blocks: the bar never goes back
    let tried = std::sync::Mutex::new(0.02f32);
    let heard = sounds.map(|sounds| {
        blocks::listen(&sound, sounds, strict, &|p| {
            let p = 0.02 + 0.94 * p;
            *tried.lock().unwrap() = p;
            progress(p)
        })
    });
    let (mut found, mut music, grid, way, own) = match heard {
        Some(Heard::Stopped) => return Ok(None),
        Some(Heard::Tune(tune)) => {
            let music = tune.music();
            (tune.blocks, music, tune.grid, Way::Blocks, tune.own)
        }
        other => {
            let tried = *tried.lock().unwrap();
            // a wrong note is worse than a missing one: at 0 it would find the most, but with twice as many wrong ones
            let settings = Settings { strict: 0.75 * (1. + strict), ..Settings::default() };
            let Some(mut music) = transcribe::transcribe(&sound, &settings, &|p| progress(tried + (0.96 - tried) * p)) else { return Ok(None) };
            let grid = Grid::find(&music);
            level(&mut music);
            (nbs::arrange(&music, &grid), music, grid, if other.is_some() { Way::Listening } else { Way::NoSounds }, Vec::new())
        }
    };
    if !options.drums {
        found.retain(|b: &Block| !nbs::is_drum(b.instrument));
        music.hits.clear();
    }
    if found.is_empty() {
        return Err("no notes can be heard in it".into());
    }
    if !progress(0.97) {
        return Ok(None);
    }
    let title = from.file_stem().map_or("song".into(), |s| s.to_string_lossy().replace('_', " "));
    let (song, notes, drums) = nbs::write(&found, grid.rate, &title, &own);
    let mut files = vec![save(from, "nbs", &song)?];
    if options.midi {
        files.push(save(from, "mid", &midi::write(&music, &grid, &title))?);
    }
    progress(1.);
    Ok(Some(Done { files, notes, drums, grid, seconds, way }))
}

/// Brings the volumes, so far just what was measured, to 0 to 1. The loudest tenth is at 1; the quietest stay just audible.
fn level(music: &mut Music) {
    let scale = |all: &mut dyn Iterator<Item = &mut f32>, top: f32| {
        let mut all: Vec<&mut f32> = all.collect();
        all.sort_by(|a, b| a.total_cmp(b));
        let Some(full) = all.get(all.len() * 9 / 10).map(|v| v.max(1e-9)) else { return };
        for v in all {
            *v = top * (*v / full).clamp(0.05, 1.);
        }
    };
    scale(&mut music.notes.iter_mut().map(|n| &mut n.volume), 1.);
    for drum in [transcribe::Drum::Kick, transcribe::Drum::Snare, transcribe::Drum::Hat] {
        scale(&mut music.hits.iter_mut().filter(|h| h.drum == drum).map(|h| &mut h.volume), if drum == transcribe::Drum::Hat { 0.5 } else { 0.9 });
    }
}

/// Writes beside the recording, as "song (2).nbs" if there is a song.nbs already: somebody may have worked on that one.
fn save(beside: &Path, ending: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let name = beside.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    for n in 1..1000 {
        let path = beside.with_file_name(if n == 1 { format!("{name}.{ending}") } else { format!("{name} ({n}).{ending}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => return file.write_all(bytes).map(|_| path).map_err(|e| format!("can't write the .{ending} file: {e}")),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(format!("can't save beside it: {e}")),
        }
    }
    Err(format!("there are too many .{ending} files of that name already"))
}
