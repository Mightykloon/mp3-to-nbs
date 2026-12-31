# Where the numbers in this folder come from

`basic-pitch.f32` holds the weights of **Basic Pitch**, Copyright 2022 Spotify AB, licensed under the Apache License 2.0
(see `LICENSE` in this folder): https://github.com/spotify/basic-pitch

Changed from the original: the weights were taken out of its `nmp.onnx` and written one after another as 32-bit floats. The code that
uses them, `src/model.rs`, is new. `reference.f32` is what the original network answers to a short test sound; a test compares
`src/model.rs` with it.

`judges.f32` was trained for this program. It decides which of the network's candidates are notes, and which hits are drums.

# Libraries inside the program

- symphonia (reads MP3, WAV and Minecraft's OGG sounds), Mozilla Public License 2.0: https://github.com/pdeljanov/Symphonia
- windows-sys (the window), MIT or Apache License 2.0: https://github.com/microsoft/windows-rs
