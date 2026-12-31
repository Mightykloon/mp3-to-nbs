//! sounds <recording>: the list of what is heard, for tools/score-sounds.js
use mp3_to_nbs::{audio, ears, sounds};
fn main() {
    let library = sounds::load().unwrap();
    let ears = ears::Ears::new(&library);
    for path in std::env::args().skip(1).map(std::path::PathBuf::from) {
        let t = std::time::Instant::now();
        let found = ears::hear(&audio::read(&path).unwrap(), &ears, (0., f64::MAX), &|_| true).unwrap();
        let text: String = found.iter().map(|f| format!("{:.4}\t{}\t{:.4}\t{:.3}\t{:.1}\t{:.3}\t{:.3}\t{}\n", f.at, ears.files(f.sound).join("|"), f.pitch, f.volume, f.proof, f.share, f.sure, f.also.iter().map(|&s| ears.files(s).join("|")).collect::<Vec<_>>().join("|"))).collect();
        std::fs::write(path.with_extension("got"), text).unwrap();
        eprintln!("{} {} found {:?}", path.display(), found.len(), t.elapsed());
    }
}
