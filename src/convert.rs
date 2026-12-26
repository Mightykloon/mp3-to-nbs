//! From a file to files.

use crate::tempo::Grid;
use crate::transcribe::{self, Music, Settings};
use crate::{audio, midi, nbs};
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

#[derive(Clone, Debug)]
pub struct Done {
    pub files: Vec<PathBuf>,
    pub notes: usize,
    pub drums: usize,
    pub grid: Grid,
    pub seconds: f64,
}

/// Turns a recording into an .nbs file beside it (and a .mid, if wanted). None if `progress` stopped it. Nothing is overwritten.
pub fn convert(from: &Path, options: &Options, progress: &(dyn Fn(f32) -> bool + Sync)) -> Result<Option<Done>, String> {
    progress(0.);
    let sound = audio::read(from)?;
    let strict = match options.detail {
        Detail::Less => 1.,
        Detail::Normal => 0.,
        Detail::More => -1.,
    };
    let Some(mut music) = transcribe::transcribe(&sound, &Settings { strict, ..Settings::default() }, &|p| progress(0.05 + 0.9 * p)) else { return Ok(None) };
    if !options.drums {
        music.hits.clear();
    }
    if music.notes.is_empty() && music.hits.is_empty() {
        return Err("no notes can be heard in it".into());
    }
    let grid = Grid::find(&music);
    level(&mut music);
    if !progress(0.97) {
        return Ok(None);
    }
    let title = from.file_stem().map_or("song".into(), |s| s.to_string_lossy().replace('_', " "));
    let (song, notes, drums) = nbs::write(&music, &grid, &title);
    let mut files = vec![save(from, "nbs", &song)?];
    if options.midi {
        files.push(save(from, "mid", &midi::write(&music, &grid, &title))?);
    }
    progress(1.);
    Ok(Some(Done { files, notes, drums, grid, seconds: music.seconds }))
}

/// Brings the volumes, so far just what was measured, to 0 to 1. The loudest tenth is at 1; the quietest stay audible.
fn level(music: &mut Music) {
    let scale = |all: &mut dyn Iterator<Item = &mut f32>, top: f32| {
        let mut all: Vec<&mut f32> = all.collect();
        all.sort_by(|a, b| a.total_cmp(b));
        let Some(full) = all.get(all.len() * 9 / 10).map(|v| v.max(1e-9)) else { return };
        for v in all {
            *v = top * (*v / full).clamp(0., 1.).powf(0.8).max(0.12);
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
