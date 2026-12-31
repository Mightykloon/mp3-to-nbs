//! What the window shows, drawn in ASCII. Nothing here knows about Windows.

use crate::convert::{Detail, Done, Options, Way};
use std::path::PathBuf;

pub const COLUMNS: usize = 72;
pub const ROWS: usize = 26;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Ink {
    #[default]
    Dim,
    Plain,
    Bright,
    Green,
    Pink,
    Red,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Select,
    Drums,
    Midi,
    Less,
    Normal,
    More,
    Cancel,
    Show,
    Again,
}

/// A page of characters, each with its ink, and where it can be clicked.
#[derive(Clone, PartialEq)]
pub struct Page {
    pub cells: Vec<(u8, Ink)>,
    pub buttons: Vec<(usize, usize, usize, Action)>,
}

impl Page {
    fn new() -> Self {
        Self { cells: vec![(b' ', Ink::Dim); COLUMNS * ROWS], buttons: Vec::new() }
    }

    fn put(&mut self, column: isize, row: isize, text: &str, ink: Ink) {
        for (i, c) in text.chars().enumerate() {
            let x = column + i as isize;
            if (0..COLUMNS as isize).contains(&x) && (0..ROWS as isize).contains(&row) {
                self.cells[row as usize * COLUMNS + x as usize] = (if c.is_ascii_graphic() || c == ' ' { c as u8 } else { b'?' }, ink);
            }
        }
    }

    fn middle(&mut self, row: isize, text: &str, ink: Ink) {
        self.put((COLUMNS as isize - text.chars().count() as isize) / 2, row, text, ink);
    }

    fn picture(&mut self, column: isize, row: isize, lines: &[&str], ink: Ink) {
        for (i, line) in lines.iter().enumerate() {
            self.put(column, row + i as isize, line, ink);
        }
    }

    fn button(&mut self, column: usize, row: usize, text: &str, ink: Ink, action: Action) {
        self.put(column as isize, row as isize, text, ink);
        self.buttons.push((column, row, text.len(), action));
    }

    pub fn clicked(&self, column: usize, row: usize) -> Option<Action> {
        self.buttons.iter().find(|b| row == b.1 && (b.0..b.0 + b.2).contains(&column)).map(|b| b.3)
    }
}

/// How one file went.
pub struct Finished {
    pub name: String,
    pub result: Result<Done, String>,
}

pub enum Scene<'a> {
    Waiting,
    /// `shown` is where the bar is; `at` and `of` count the files.
    Working { name: &'a str, shown: f32, at: usize, of: usize },
    Finished(&'a [Finished]),
}

/// The page for a scene. `beat` counts up, about 15 times a second, and moves everything.
pub fn draw(scene: &Scene, options: &Options, beat: u64) -> Page {
    let mut page = Page::new();
    page.middle(1, "mp3  - - ->  nbs", Ink::Bright);
    let arrow = 5 + (beat / 3 % 6) as isize;
    page.put(28 + arrow, 1, "d", Ink::Green);
    match scene {
        Scene::Waiting => waiting(&mut page, options, beat),
        Scene::Working { name, shown, at, of } => working(&mut page, name, *shown, *at, *of, beat),
        Scene::Finished(all) => finished(&mut page, all, beat),
    }
    page
}

fn bunny(page: &mut Page, column: isize, row: isize, face: &str, beat: u64) {
    // an ear twitches now and then
    let ears = if beat % 47 < 3 { r"(\(/" } else { r"(\(\" };
    page.picture(column, row, &[ears, &format!("( {face})"), "o_(\")(\")"], Ink::Bright);
    page.put(column + 3, row + 1, &face[1..2], Ink::Pink);
}

fn waiting(page: &mut Page, options: &Options, beat: u64) {
    let (left, right, top, bottom) = (8, 63, 4, 15);
    // a dashed frame that crawls around
    let step = beat / 4;
    let dash = |i: usize| (i as u64 + step) % 4 < 2;
    let wide = right - left;
    let tall = bottom - top;
    for i in 0..=wide {
        if dash(i) {
            page.put((left + i) as isize, top as isize, "-", Ink::Dim);
        }
        if dash(i + wide + tall) {
            page.put((right - i) as isize, bottom as isize, "-", Ink::Dim);
        }
    }
    for i in 1..tall {
        if dash(wide + i) {
            page.put(right as isize, (top + i) as isize, "|", Ink::Dim);
        }
        if dash(2 * wide + tall + i) {
            page.put(left as isize, (bottom - i) as isize, "|", Ink::Dim);
        }
    }
    let face = if beat % 60 < 3 { "-.-" } else { "o.o" };
    bunny(page, 16, 7, face, beat);
    page.put(29, 7, "drag and drop an mp3 here", Ink::Bright);
    page.put(29, 9, "or", Ink::Dim);
    page.button(29, 11, "[ select a file ]", Ink::Green, Action::Select);

    let tick = |on: bool| if on { "[x]" } else { "[ ]" };
    let ink = |on: bool| if on { Ink::Plain } else { Ink::Dim };
    page.button(9, 18, &format!("{} drums", tick(options.drums)), ink(options.drums), Action::Drums);
    page.button(9, 20, &format!("{} save a .mid too", tick(options.midi)), ink(options.midi), Action::Midi);
    page.put(35, 18, "how many notes to pick up", Ink::Dim);
    let mut column = 35;
    for (text, detail, action) in [("fewer", Detail::Less, Action::Less), ("normal", Detail::Normal, Action::Normal), ("more", Detail::More, Action::More)] {
        let on = options.detail == detail;
        let text = if on { format!("({text})") } else { format!(" {text} ") };
        page.button(column, 20, &text, ink(on), action);
        column += text.len() + 1;
    }
    // the cat sleeps until there is something to hear
    page.picture(57, 22, &[r" /\_/\", "( -.- )", " > ^ <"], Ink::Dim);
    let sleep = ["", "z", "z Z", "z Z z"][(beat / 12 % 4) as usize];
    page.put(65, 21, sleep, Ink::Dim);
}

fn working(page: &mut Page, name: &str, shown: f32, at: usize, of: usize, beat: u64) {
    let of = if of > 1 { format!("  ({at} of {of})") } else { String::new() };
    page.middle(3, &format!("{}{of}", short(name, 50)), Ink::Plain);

    // bars that dance, made of a few waves that never quite meet
    let (left, wide, base, tall) = (10usize, 52usize, 12isize, 7.);
    for i in 0..wide / 2 {
        let (x, t) = (i as f32, beat as f32);
        let wave = (x * 0.9 + t * 0.31).sin() + (x * 0.37 - t * 0.47).sin() + (x * 1.7 + t * 0.83).sin();
        let high = ((wave / 6. + 0.5) * tall).round().clamp(1., tall) as isize;
        for h in 0..high {
            page.put((left + 2 * i) as isize, base - h, if h == high - 1 { "o" } else { "|" }, if h == high - 1 { Ink::Green } else { Ink::Dim });
        }
    }

    // the bunny hops along on the bar
    let inner = wide - 2;
    let filled = (shown.clamp(0., 1.) * inner as f32) as usize;
    let hop = beat / 2 % 4;
    let row = 15 - isize::from(hop == 1 || hop == 2);
    bunny(page, (left + filled) as isize - 4, row, if hop == 0 { "o.o" } else { "^.^" }, 9);
    let bar: String = (0..inner).map(|i| if i < filled { '#' } else if i == filled { '>' } else { '.' }).collect();
    page.put(left as isize, 18, &format!("[{bar}]"), Ink::Dim);
    page.put(left as isize + 1, 18, &bar[..(filled + 1).min(inner)], Ink::Green);
    page.put((left + wide) as isize + 1, 18, &format!("{:>3}%", (shown * 100.) as u32), Ink::Bright);

    let what = match shown {
        s if s < 0.06 => "opening the file",
        s if s < 0.94 => "listening for notes",
        _ => "placing note blocks",
    };
    let spin = ["|", "/", "-", "\\"][(beat / 2 % 4) as usize];
    page.put(left as isize, 20, spin, Ink::Green);
    page.put(left as isize + 2, 20, &format!("{what}{}", &"..."[..(beat / 5 % 4) as usize]), Ink::Plain);
    page.button(left, 23, "[ cancel ]", Ink::Dim, Action::Cancel);
    // the cat nods along
    let nod = (beat / 4 % 2) as isize;
    page.picture(56 + nod, 21, &[r" /\_/\", "( o.o )", " > ^ <"], Ink::Dim);
    page.put(64 - 9 * nod, 21 + nod, "d", Ink::Green);
}

fn finished(page: &mut Page, all: &[Finished], beat: u64) {
    let good = all.iter().filter(|f| f.result.is_ok()).count();
    if good > 0 {
        // notes rain down behind the text
        for i in 0..26u64 {
            let column = (i * 29 + 7) % COLUMNS as u64;
            let row = (beat / 3 + i * 11) % (ROWS as u64 + 6);
            // the title stays free
            if row == 1 && (26..46).contains(&column) {
                continue;
            }
            page.put(column as isize, row as isize, ["d", "b", ".", "*"][(i % 4) as usize], if i % 5 == 0 { Ink::Green } else { Ink::Dim });
        }
    }
    let hop = isize::from(good > 0 && beat / 4 % 4 == 1);
    clear(page, 4, 3, 14, 5);
    bunny(page, 5, 5 - hop, if good > 0 { "^.^" } else { ";.;" }, beat);
    let head = match (good, all.len()) {
        (0, 1) => "that didn't work".into(),
        (1, 1) => "done!".into(),
        (g, n) if g == n => format!("done! all {n} of them"),
        (g, n) => format!("{g} of {n} worked"),
    };
    clear(page, 18, 4, head.len() as isize + 3, 3);
    page.put(19, 5, &head, Ink::Bright);

    let mut row = 9;
    let room = if all.len() == 1 { 1 } else { 5 };
    // what failed comes first, so that it can't be overlooked
    let (bad, fine): (Vec<_>, Vec<_>) = all.iter().partition(|f| f.result.is_err());
    for f in bad.into_iter().chain(fine).take(room) {
        let (first, second, ink) = match &f.result {
            Ok(done) => {
                let files: Vec<String> = done.files.iter().filter_map(|f| f.file_name()).map(|f| f.to_string_lossy().into_owned()).collect();
                let drums = if done.drums > 0 { format!(", {} drum hit{}", thousands(done.drums), if done.drums == 1 { "" } else { "s" }) } else { String::new() };
                let long = done.seconds as u64;
                (files.join(" and "), format!("{} notes{drums}, {:.2} ticks a second, {}:{:02} long", thousands(done.notes), done.grid.rate, long / 60, long % 60), Ink::Green)
            }
            Err(why) => (f.name.clone(), why.clone(), Ink::Red),
        };
        clear(page, 4, row, 64, 2);
        page.put(5, row, &short(&first, 62), ink);
        page.put(5, row + 1, &short(&second, 62), Ink::Plain);
        row += if all.len() == 1 { 3 } else { 2 };
    }
    if all.len() > room {
        clear(page, 4, row, 64, 1);
        page.put(5, row, &format!("and {} more", all.len() - room), Ink::Dim);
        row += 1;
    }
    let guesses = all.iter().filter(|f| f.result.as_ref().is_ok_and(|d| d.way != Way::Blocks)).count();
    if all.len() > 1 && guesses > 0 {
        clear(page, 4, row, 64, 1);
        page.put(5, row, &format!("{guesses} of {}, not made of note blocks, i could only guess", all.len()), Ink::Dim);
    }
    if all.len() == 1 && good == 1 {
        clear(page, 4, row, 64, 2);
        let way = match all[0].result.as_ref().map(|d| d.way) {
            Ok(Way::Blocks) => "it was made of note blocks, so i read them off",
            Ok(Way::NoSounds) => "my best guess: without minecraft i don't know its sounds",
            _ => "it isn't made of note blocks, so this is my best guess",
        };
        page.put(5, row, way, Ink::Plain);
        page.put(5, row + 1, "saved next to the original", Ink::Dim);
    }
    clear(page, 4, 21, 64, 3);
    let mut column = 5;
    if good > 0 {
        page.button(column, 22, "[ show in folder ]", Ink::Green, Action::Show);
        column += 21;
    }
    page.button(column, 22, "[ convert another ]", if good > 0 { Ink::Plain } else { Ink::Green }, Action::Again);
}

fn clear(page: &mut Page, column: isize, row: isize, wide: isize, tall: isize) {
    for r in row..row + tall {
        page.put(column, r, &" ".repeat(wide as usize), Ink::Dim);
    }
}

fn short(text: &str, most: usize) -> String {
    let count = text.chars().count();
    if count <= most { text.into() } else { text.chars().take(most - 11).chain("...".chars()).chain(text.chars().skip(count - 8)).collect() }
}

fn thousands(n: usize) -> String {
    let plain = n.to_string();
    plain.chars().enumerate().flat_map(|(i, c)| (i > 0 && (plain.len() - i).is_multiple_of(3)).then_some(',').into_iter().chain([c])).collect()
}

/// The music among what was dropped: files as they are (so that a wrong one gets its answer), folders by what is in them.
pub fn music(dropped: Vec<PathBuf>) -> Vec<PathBuf> {
    dropped
        .into_iter()
        .flat_map(|path| {
            if !path.is_dir() {
                return vec![path];
            }
            let mut inside: Vec<PathBuf> = std::fs::read_dir(path).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| ["mp3", "wav"].iter().any(|k| e.eq_ignore_ascii_case(k)))).collect();
            inside.sort();
            inside
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tempo::Grid;

    fn text(page: &Page) -> String {
        page.cells.chunks(COLUMNS).map(|r| r.iter().map(|c| c.0 as char).collect::<String>().trim_end().to_string() + "\n").collect()
    }

    fn done(name: &str, way: Way) -> Finished {
        let grid = Grid { rate: 9.5, start: 0., steady: true };
        Finished { name: name.into(), result: Ok(Done { files: vec![format!("C:/music/{name}.nbs").into()], notes: 5847, drums: 1636, grid, seconds: 279., way }) }
    }

    /// Run with --nocapture to look at the pages.
    #[test]
    fn every_page_says_what_it_must_and_its_buttons_can_be_clicked() {
        let options = Options::default();
        let failed = || Finished { name: "notes.txt".into(), result: Err("it isn't an MP3 or WAV file".into()) };
        let many: Vec<Finished> = (0..9).map(|i| if i == 7 { failed() } else { done(&format!("a very long name {i} ").repeat(6), if i < 3 { Way::Listening } else { Way::Blocks }) }).collect();
        let pages = [
            (Scene::Waiting, vec!["drag and drop an mp3 here", "[ select a file ]", "[x] drums", "(normal)"], vec![Action::Select, Action::Drums, Action::Midi, Action::Less, Action::Normal, Action::More]),
            (Scene::Working { name: "A Song.mp3", shown: 0.47, at: 2, of: 3 }, vec!["A Song.mp3  (2 of 3)", "47%", "####>..."], vec![Action::Cancel]),
            (Scene::Finished(&[done("song", Way::Blocks)]), vec!["done!", "song.nbs", "5,847 notes, 1,636 drum hits, 9.50 ticks a second, 4:39 long", "i read them off"], vec![Action::Show, Action::Again]),
            (Scene::Finished(&[done("song", Way::Listening)]), vec!["done!", "it isn't made of note blocks, so this is my best guess"], vec![Action::Show, Action::Again]),
            (Scene::Finished(&[done("song", Way::NoSounds)]), vec!["done!", "without minecraft i don't know its sounds"], vec![Action::Show, Action::Again]),
            (Scene::Finished(&[failed()]), vec!["that didn't work", "it isn't an MP3 or WAV file", ";.;"], vec![Action::Again]),
            (Scene::Finished(&many), vec!["8 of 9 worked", "notes.txt", "and 4 more", "3 of 9, not made of note blocks, i could only guess", " mp3  ", "  nbs"], vec![Action::Show, Action::Again]),
        ];
        for (scene, says, can) in pages {
            for beat in 0..300 {
                let page = draw(&scene, &options, beat);
                let shown = text(&page);
                for s in &says {
                    assert!(shown.contains(s), "no {s:?} in\n{shown}");
                }
                assert_eq!(page.buttons.iter().map(|b| b.3).collect::<Vec<_>>(), can);
                for b in &page.buttons {
                    assert!(b.0 + b.2 <= COLUMNS && page.clicked(b.0, b.1) == Some(b.3) && page.clicked(b.0 + b.2 - 1, b.1) == Some(b.3));
                }
                assert_eq!(page.clicked(0, 0), None);
            }
            println!("{}", text(&draw(&scene, &options, 21)));
        }
    }

    #[test]
    fn the_bar_fits_from_start_to_end() {
        for i in 0..=1000 {
            let page = text(&draw(&Scene::Working { name: "x", shown: i as f32 / 1000., at: 1, of: 1 }, &Options::default(), i));
            let bar = page.lines().nth(18).unwrap();
            assert!(bar.starts_with("          [") && bar.find(']') == Some(61), "{bar}");
        }
    }
}
