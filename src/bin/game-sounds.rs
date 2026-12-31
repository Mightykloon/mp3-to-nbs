//! Lists which of Minecraft's sounds are in a recording and when: the sound of a video, say. See the README.

use mp3_to_nbs::ears::{Ears, Found};
use mp3_to_nbs::json::quoted;
use mp3_to_nbs::sounds::{self, Event, Library};
use mp3_to_nbs::audio;
use std::fmt::Write;
use std::path::PathBuf;

const HELP: &str = "game-sounds <recording.wav or .mp3> [options]

Lists which of Minecraft's sounds are in a recording, at which second, how high and how loud.
Minecraft must be installed here: its sounds are what the recording is compared with.

  --json          one object for each sound, in a list
  --out <file>    writes the list there instead of here
  --from <s>      only from this second on
  --to <s>        only up to this second
  --sure <n>      leaves out what is less sure than n percent (50 if not given; 0 shows all)
  --notes no      leaves out the sounds of note blocks";

struct Wanted {
    file: PathBuf,
    json: bool,
    out: Option<PathBuf>,
    from: f64,
    to: f64,
    sure: f32,
    notes: bool,
}

fn wanted(mut args: impl Iterator<Item = String>) -> Result<Wanted, String> {
    let mut wanted = Wanted { file: PathBuf::new(), json: false, out: None, from: 0., to: f64::MAX, sure: 50., notes: true };
    while let Some(arg) = args.next() {
        let mut value = || args.next().ok_or(format!("{arg} needs a value"));
        let number = |v: String| v.parse::<f64>().ok().filter(|v| *v >= 0.).ok_or(format!("{v} is no number"));
        match arg.as_str() {
            "--json" => wanted.json = true,
            "--out" => wanted.out = Some(value()?.into()),
            "--from" => wanted.from = number(value()?)?,
            "--to" => wanted.to = number(value()?)?,
            "--sure" => wanted.sure = number(value()?)? as f32,
            "--notes" => wanted.notes = value()? != "no",
            _ if arg.starts_with("--") || wanted.file.as_os_str().len() > 0 => return Err(format!("{arg} isn't known")),
            _ => wanted.file = arg.into(),
        }
    }
    if wanted.file.as_os_str().is_empty() { Err("no recording is given".into()) } else { Ok(wanted) }
}

/// "minecraft/random/orb.ogg" is "random/orb".
fn short(file: &str) -> &str {
    file.trim_start_matches("minecraft/").trim_end_matches(".ogg")
}

/// The files of a sound and what plays them.
fn names<'a>(sound: usize, ears: &'a Ears, library: &'a Library) -> (Vec<&'a str>, Vec<&'a Event>) {
    let files = ears.files(sound);
    (files.iter().map(|f| short(f)).collect(), files.iter().flat_map(|f| library.events(f)).collect())
}

fn text(found: &[Found], ears: &Ears, library: &Library) -> String {
    let mut out = format!("{:>9}  {:>6}  {:>6}  {:>5}  {:>4}  sound\n", "second", "pitch", "volume", "pan", "sure");
    for f in found {
        let (files, events) = names(f.sound, ears, library);
        let mut named: Vec<&str> = events.iter().map(|e| e.name.as_str()).collect();
        named.dedup();
        let more = if named.len() > 3 { format!(" and {} more", named.len() - 3) } else { String::new() };
        named.truncate(3);
        let also: Vec<&str> = f.also.iter().flat_map(|s| ears.files(*s)).map(|f| short(f)).collect();
        let or = if also.is_empty() { String::new() } else { format!(", or {}", also.join(", ")) };
        writeln!(out, "{:9.3}  {:6.3}  {:6.3}  {:5.2}  {:3.0}%  {}{or}{}", f.at, f.pitch, f.volume, f.pan, f.sure.min(0.99) * 100., files.join(" = "), if named.is_empty() { String::new() } else { format!("  ({}{more})", named.join(", ")) }).unwrap();
    }
    out
}

fn json(found: &[Found], ears: &Ears, library: &Library) -> String {
    let list = |all: Vec<String>| format!("[{}]", all.join(", "));
    let lines: Vec<String> = found
        .iter()
        .map(|f| {
            let (files, events) = names(f.sound, ears, library);
            // the pitch to give the event, whose file may have one of its own
            let events = events.iter().map(|e| format!("{{\"event\": {}, \"pitch\": {:.4}, \"volume\": {:.3}}}", quoted(&e.name), f.pitch / e.pitch.max(0.01), f.volume as f64 / e.volume.max(0.01))).collect();
            let also = f.also.iter().flat_map(|s| ears.files(*s)).map(|f| quoted(short(f))).collect();
            let files = files.iter().map(|f| quoted(f)).collect();
            format!("  {{\"second\": {:.4}, \"files\": {}, \"or\": {}, \"pitch\": {:.4}, \"volume\": {:.3}, \"pan\": {:.2}, \"sure\": {:.2}, \"events\": {}}}", f.at, list(files), list(also), f.pitch, f.volume, f.pan, f.sure.min(0.99), list(events))
        })
        .collect();
    format!("[\n{}\n]\n", lines.join(",\n"))
}

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() || args.iter().any(|a| a == "--help" || a == "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let wanted = wanted(args.into_iter())?;
    let sound = audio::read(&wanted.file)?;
    let library = sounds::load().ok_or("no installed Minecraft was found, and without its sounds there is nothing to compare with")?;
    let ears = Ears::new(&library);
    let last = std::sync::atomic::AtomicU32::new(u32::MAX);
    let progress = |p: f32| {
        let p = (p * 100.) as u32;
        if last.swap(p, std::sync::atomic::Ordering::Relaxed) != p {
            eprint!("\r{p}%  ");
        }
        true
    };
    let mut found = mp3_to_nbs::ears::hear(&sound, &ears, (wanted.from, wanted.to), &progress).unwrap_or_default();
    eprint!("\r      \r");
    found.retain(|f| f.sure * 100. >= wanted.sure && (wanted.notes || !ears.files(f.sound).iter().all(|f| short(f).starts_with("note/"))));
    let list = if wanted.json { json(&found, &ears, &library) } else { text(&found, &ears, &library) };
    match wanted.out {
        Some(file) => std::fs::write(&file, list).map_err(|e| format!("can't write {}: {e}", file.display()))?,
        None => print!("{list}"),
    }
    eprintln!("{} sounds", found.len());
    Ok(())
}

fn main() {
    if let Err(why) = run() {
        eprintln!("{why}\n\n{HELP}");
        std::process::exit(1);
    }
}
