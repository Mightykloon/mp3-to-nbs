//! The program: a black window that takes MP3s and gives .nbs files. Files given at the start (dropped onto the program's icon)
//! are converted right away.

#![cfg_attr(not(test), windows_subsystem = "windows")]

#[cfg(windows)]
mod window;

fn main() {
    let files = std::env::args_os().skip(1).map(Into::into).collect();
    #[cfg(windows)]
    window::run(files);
    #[cfg(not(windows))]
    for file in mp3_to_nbs::screen::music(files) {
        match mp3_to_nbs::convert::convert(&file, &Default::default(), &|_| true) {
            Ok(done) => println!("{}", done.map(|d| d.files[0].display().to_string()).unwrap_or_default()),
            Err(why) => eprintln!("{}: {why}", file.display()),
        }
    }
}
