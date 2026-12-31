//! The sounds of note blocks, read from the Minecraft that is installed on this computer. They are Mojang's, so none of them come
//! with this program.

use crate::audio;
use crate::json::Json;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// The rate that [`load`] gives the sounds at.
pub const RATE: u32 = 44100;

/// An instrument of a note block, in the order of the .nbs format's numbers.
pub struct Instrument {
    pub name: &'static str,
    /// Its MIDI pitch on key 45 (F#4), a note block's middle. The drums have none.
    pub middle: Option<u8>,
    file: &'static str,
}

const fn instrument(name: &'static str, file: &'static str, middle: Option<u8>) -> Instrument {
    Instrument { name, middle, file }
}

pub const INSTRUMENTS: [Instrument; 16] = [
    instrument("Harp", "note/harp2", Some(66)),
    instrument("Bass", "note/bassattack", Some(42)),
    instrument("Bass drum", "note/bd", None),
    instrument("Snare", "note/snare", None),
    instrument("Click", "note/hat", None),
    instrument("Guitar", "note/guitar", Some(54)),
    instrument("Flute", "note/flute", Some(78)),
    instrument("Bell", "note/bell", Some(90)),
    instrument("Chime", "note/icechime", Some(90)),
    instrument("Xylophone", "note/xylobone", Some(90)),
    instrument("Iron xylophone", "note/iron_xylophone", Some(66)),
    instrument("Cow bell", "note/cow_bell", Some(78)),
    instrument("Didgeridoo", "note/didgeridoo", Some(42)),
    instrument("Bit", "note/bit", Some(66)),
    instrument("Banjo", "note/banjo", Some(66)),
    instrument("Pling", "note/pling", Some(66)),
];

/// What the game, its commands and its plugins play a file as: `entity.experience_orb.pickup`.
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    pub name: String,
    /// The pitch and volume that it gives the file by itself.
    pub pitch: f64,
    pub volume: f64,
}

/// All that is known of an installed Minecraft's sounds.
#[derive(Clone, Default)]
pub struct Library {
    /// Those of [`INSTRUMENTS`] and then the [`ORB`]'s.
    pub notes: Vec<Vec<f32>>,
    /// All sounds: their names in Note Block Studio and where they lie.
    files: Vec<(String, PathBuf)>,
    /// What the game calls them, by the same names.
    events: HashMap<String, Vec<Event>>,
}

impl Library {
    /// One with only the sounds of note blocks.
    pub fn of(notes: Vec<Vec<f32>>) -> Self {
        Self { notes, ..Self::default() }
    }

    /// The events that play a file.
    pub fn events(&self, file: &str) -> &[Event] {
        self.events.get(file).map_or(&[], |e| e)
    }

    /// All sounds of the game but its music and what is as long as that: also those of note blocks.
    pub fn playable(&self) -> Vec<(String, PathBuf)> {
        let fits = |f: &&(String, PathBuf)| !["music/", "records/"].iter().any(|n| f.0.starts_with(&format!("minecraft/{n}"))) && std::fs::metadata(&f.1).is_ok_and(|m| m.len() < 250_000);
        self.files.iter().filter(fits).cloned().collect()
    }

    /// The sounds that are neither note blocks' nor music, nor so long that nobody would play them as notes.
    pub fn others(&self) -> Vec<(String, PathBuf)> {
        let not = ["note/", "music/", "records/", "ambient/"].map(|d| format!("minecraft/{d}"));
        let mut seen = std::collections::HashSet::new();
        let fits = |f: &&(String, PathBuf)| !not.iter().any(|n| f.0.starts_with(n)) && f.0 != ORB_FILE && std::fs::metadata(&f.1).is_ok_and(|m| m.len() < 60_000);
        self.files.iter().filter(fits).filter(|f| seen.insert(f.1.clone())).cloned().collect()
    }
}

pub const BELL: usize = 7;
/// The sound of picking up experience, which many songs use as one more bell. It has no number of its own in the format.
pub const ORB: usize = INSTRUMENTS.len();
pub const ORB_FILE: &str = "minecraft/random/orb.ogg";
/// How many keys higher a bell has the pitch of the [`ORB`].
pub const ORB_IS_HIGHER: i32 = 9;

/// The sounds of the newest Minecraft that has all of the note blocks'. None if there is none.
pub fn load() -> Option<Library> {
    let homes = [
        ("APPDATA", ".minecraft/assets"),
        ("APPDATA", "PrismLauncher/assets"),
        ("APPDATA", "ModrinthApp/meta/assets"),
        ("USERPROFILE", "curseforge/minecraft/Install/assets"),
        ("HOME", ".minecraft/assets"),
        ("HOME", ".local/share/PrismLauncher/assets"),
        ("HOME", "Library/Application Support/minecraft/assets"),
    ];
    homes.iter().filter_map(|(home, path)| Some(PathBuf::from(std::env::var_os(home)?).join(path))).find_map(|assets| load_from(&assets))
}

/// Minecraft keeps its files under the hashes of what is in them, and lists of the names, one for each version it has run.
fn load_from(assets: &Path) -> Option<Library> {
    let mut lists: Vec<PathBuf> = std::fs::read_dir(assets.join("indexes")).ok()?.filter_map(|f| Some(f.ok()?.path())).collect();
    // the newest version first
    lists.sort_by_key(|l| std::cmp::Reverse(std::fs::metadata(l).and_then(|m| m.modified()).ok()));
    lists.iter().find_map(|list| {
        let names = std::fs::read_to_string(list).ok()?;
        let notes = INSTRUMENTS.iter().map(|i| i.file).chain(["random/orb"]).map(|file| sound(&assets.join("objects").join(place(&names, file)?))).collect::<Option<_>>()?;
        let files = names.split("\"minecraft/sounds/").skip(1).filter_map(|rest| {
            let name = &rest[..rest.find(".ogg\"")?];
            Some((format!("minecraft/{name}.ogg"), assets.join("objects").join(hash(rest)?)))
        });
        let files = files.collect();
        let events = hash(&names[names.find("\"minecraft/sounds.json\"").unwrap_or(names.len())..]).and_then(|at| std::fs::read_to_string(assets.join("objects").join(at)).ok());
        Some(Library { notes, files, events: events.map(|text| events_of(&text)).unwrap_or_default() })
    })
}

/// Reads the game's list of events, the other way round: for each file what plays it.
fn events_of(text: &str) -> HashMap<String, Vec<Event>> {
    let mut all: HashMap<String, Vec<Event>> = HashMap::new();
    let Some(Json::Object(events)) = Json::read(text) else { return all };
    for (name, event) in &events {
        let Some(Json::List(sounds)) = event.get("sounds") else { continue };
        for sound in sounds {
            // an entry may also be another event, which has its files itself
            if sound.get("type").and_then(Json::text) == Some("event") {
                continue;
            }
            let Some(file) = sound.text().or_else(|| sound.get("name")?.text()) else { continue };
            let number = |what: &str| sound.get(what).and_then(Json::number).unwrap_or(1.);
            let event = Event { name: name.clone(), pitch: number("pitch"), volume: number("volume") };
            let known = all.entry(format!("minecraft/{}.ogg", file.trim_start_matches("minecraft:"))).or_default();
            if !known.contains(&event) {
                known.push(event);
            }
        }
    }
    all
}

/// Where in the objects a sound lies.
fn place(names: &str, file: &str) -> Option<PathBuf> {
    hash(&names[names.find(&format!("\"minecraft/sounds/{file}.ogg\""))?..])
}

/// The place that the first entry of a list names.
fn hash(entry: &str) -> Option<PathBuf> {
    let entry = &entry[..entry.find('}')?];
    let hash = entry[entry.find("\"hash\"")? + 6..].split('"').nth(1)?;
    (hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then(|| Path::new(&hash[..2]).join(hash))
}

fn sound(path: &Path) -> Option<Vec<f32>> {
    let audio = audio::read(path).ok()?;
    let mut sound = audio::resample(&audio.left, audio.rate, RATE);
    sound.truncate(3 * RATE as usize);
    Some(sound)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_knows_what_plays_it() {
        let events = events_of(r#"{"a.hit": {"sounds": ["x/one", {"name": "minecraft:x/two", "pitch": 0.5}]}, "b": {"sounds": [{"name": "x/one"}, {"name": "a.hit", "type": "event"}]}}"#);
        let of = |file: &str| events.get(file).map(|e| e.iter().map(|e| (e.name.as_str(), e.pitch)).collect::<Vec<_>>());
        assert_eq!(of("minecraft/x/one.ogg"), Some(vec![("a.hit", 1.), ("b", 1.)]));
        assert_eq!(of("minecraft/x/two.ogg"), Some(vec![("a.hit", 0.5)]));
        assert_eq!(events.len(), 2);
        assert!(events_of("no list").is_empty());
    }

    #[test]
    fn sounds_are_found_in_minecrafts_lists() {
        let hash = "0123456789abcdef0123456789abcdef01234567";
        let list = format!("{{\"objects\": {{\"minecraft/sounds/note/bd.ogg\": {{\"hash\": \"{hash}\", \"size\": 5}}, \"minecraft/sounds/note/hat.ogg\": {{\"hash\": \"../../x\", \"size\": 5}}}}}}");
        assert_eq!(place(&list, "note/bd"), Some(Path::new("01").join(hash)));
        // a list never leads out of its folder
        assert_eq!(place(&list, "note/hat"), None);
        assert_eq!(place(&list, "note/pling"), None);
        assert!(load_from(Path::new("no such folder")).is_none());
    }
}
