//! hear <recording> <out.nbs>
use mp3_to_nbs::{audio, blocks, nbs, sounds};
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let bank = sounds::load().unwrap();
    let mut sound = audio::read(std::path::Path::new(&a[1])).unwrap();
    // FROM and SECONDS: only a part of it
    let env = |name: &str, or: f64| (std::env::var(name).ok().and_then(|v| v.parse::<f64>().ok()).unwrap_or(or) * sound.rate as f64) as usize;
    let (from, seconds) = (env("FROM", 0.), env("SECONDS", 1e6));
    for side in [&mut sound.left, &mut sound.right] {
        *side = side[from..side.len().min(from + seconds)].to_vec();
    }
    match blocks::listen(&sound, &bank, 0., &|_| true) {
        blocks::Heard::Tune(t) => {
            let (bytes, notes, drums) = nbs::write(&t.blocks, t.grid.rate, "song", &t.own);
            std::fs::write(&a[2], bytes).unwrap();
            println!("{} rate {:.3} start {:.4} notes {notes} drums {drums}", a[2], t.grid.rate, t.grid.start);
        }
        _ => println!("{} OTHER", a[2]),
    }
}
