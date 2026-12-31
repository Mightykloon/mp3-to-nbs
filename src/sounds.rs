//! The sounds of note blocks, read from the Minecraft that is installed on this computer. They are Mojang's, so none of them come
//! with this program.

use crate::audio;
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

pub const BELL: usize = 7;
/// The sound of picking up experience, which many songs use as one more bell. It has no number of its own in the format.
pub const ORB: usize = INSTRUMENTS.len();
/// How many keys higher a bell has the pitch of the [`ORB`].
pub const ORB_IS_HIGHER: i32 = 10;

/// All instruments' sounds and then the [`ORB`]'s. None if there is no Minecraft with all of them.
pub fn load() -> Option<Vec<Vec<f32>>> {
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
fn load_from(assets: &Path) -> Option<Vec<Vec<f32>>> {
    let mut lists: Vec<PathBuf> = std::fs::read_dir(assets.join("indexes")).ok()?.filter_map(|f| Some(f.ok()?.path())).collect();
    // the newest version first
    lists.sort_by_key(|l| std::cmp::Reverse(std::fs::metadata(l).and_then(|m| m.modified()).ok()));
    lists.iter().find_map(|list| {
        let names = std::fs::read_to_string(list).ok()?;
        INSTRUMENTS.iter().map(|i| i.file).chain(["random/orb"]).map(|file| sound(&assets.join("objects").join(place(&names, file)?))).collect()
    })
}

/// Where in the objects a sound lies.
fn place(names: &str, file: &str) -> Option<PathBuf> {
    let entry = &names[names.find(&format!("\"minecraft/sounds/{file}.ogg\""))?..];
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
