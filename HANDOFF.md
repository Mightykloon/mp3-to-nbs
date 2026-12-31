# Handoff: hearing the game's other sounds, and 95% of the notes

Branch `fix/detect-game-sounds`, 30 December 2026. **Not merged, no release. `mp3-to-nbs.exe` is not rebuilt.** It compiles without
warnings, and all 23 tests pass (20 unit tests, 3 in `tests/convert.rs`; none was loosened).

## The goal

1. Recognise Minecraft's other sounds (not just note blocks), in songs and in the sound of videos.
2. At least 95% of a song's notes, counted note by note against songs whose notes are known.

## Where it stands

"Right" = written notes that are real, "found" = real notes that were written, F = the balance of both.

**Two real recordings with a known answer, no setting given by hand, first pass of each:**

| | at the start | now | right | found |
|---|---|---|---|---|
| Ambient Caves (97 s) | 95.6 | **97.4** | 99.2 | 95.7 |
| Abstract Ringing (142 s) | 76.1 (18 ticks instead of 12) | **96.4** | 98.3 | 94.7 |

The program's numbers were chosen by these two songs, so other songs may do worse. No third real song has been measured.

**Made-up songs with 2 to 4 other sounds beside the notes** (`examples/song.rs`). Seeds 31 to 36 (30 s each) were never used to change
anything. **Two of these six (31 and 34) are turned away as "no note blocks".** The other four:

| seed | right | found | F | other sounds: hits / missed / wrong |
|---|---|---|---|---|
| 32 | 68.2 | 93.8 | 79.0 | 123 / 0 / **168** |
| 33 | 85.4 | 67.6 | 75.5 | 85 / 30 / 0 |
| 35 | 98.8 | 99.3 | 99.0 | 154 / 0 / 4 |
| 36 | 99.7 | 100.0 | 99.8 | 32 / 0 / 0 |

Together 93% of the other sounds found and 70% of those written right, nearly all of the wrong ones in song 32. So good songs come out
almost complete, but **other sounds in songs are not reliable yet**.

**The list of sounds in a recording** (`game-sounds.exe`, for videos), on made-up recordings, at the usual 50% sure: 74% found (100 of
135) and 2% of the finds wrong; with loud note block music behind 57% (51 of 90) and 6%. Never measured on a real video or with voices.

## What was changed

- `ears.rs`: the search for any of the game's sounds. `bin/game-sounds.rs` lists them. `effects.rs` uses it for songs: three pieces of 10 s,
  three passes, up to 8 sounds.
- `blocks.rs`: `begin` runs once without and, if much is unexplained, once with the other sounds. `tune` lets a sound be a little earlier or
  later (a wrong tuning is as good as the right one if the strike is off too). `between` finds missing ticks by what strikes there explain.
  `strike` tries high tones some whole waves earlier and later.
- `pace.rs`: `missing` (an early look for ticks between), a pace too fast for a song is divided by up to 6.
- `random/orb` and `random/successful_hit` are exactly the same audio, so either name is right.

## What is broken or not proven, most important first

1. **Songs turned away** (31, 34). In 31 only `door_close` was found; long explosions hid the rest, and the pace was too unsure (0.38).
2. **Too few passes in `effects::find`.** With 6 instead of 3 song 23 went from 114 to 152 of 155 other sounds (F 80.2 to 85.7), but that takes
   longer. Tried on this one song only, so it is not in: measure it on all of them first (the number in `hear_piece(piece, &ears, 3, ...)`).
3. **Song 32:** 168 other sounds written that aren't there. Not looked into.
4. **Half the ticks** in song 23: with much left unexplained, `between` doesn't see the soft notes on the ticks between.
5. Notes on a sound's own keys are assumed: other sounds off the keys of a note block are left out of songs.
6. Real videos: compare a list with what is seen. MP4 can't be read, its sound has to be saved as WAV or MP3.
7. Before release: `src/lab.rs` and `SHOW`/`EARLY` go (`blocks.rs`, `effects.rs`, `pace.rs`), as does the `DBG` output; the .mid leaves out other sounds;
   the window with a real file; rebuild the .exe; the README's "0.94 alike" numbers and the times it takes are from the old version.

## How to measure

    cargo build --release --examples
    SECONDS=97 target/release/examples/hear.exe <recording.mp3> <out.nbs>    # SHOW=1 tells more
    node tools/score.js <known.nbs> <out.nbs>                                # also counts the other sounds by themselves
    node tools/where.js <known.nbs> <out.nbs> 45 14                          # tick by tick
    target/release/examples/song.exe <out.wav> <seed> 30 <sounds> <ticks>    # a made-up song and its .nbs; seed 31 to 36 were
                                                                             # made with seed%3+2 sounds and seed%5+8 ticks
    target/release/examples/mix.exe, sounds.exe, tools/score-sounds.js       # the same for the list of sounds

A song with other sounds takes 20 to 40 s on 12 cores. The real recordings and known songs are not in this repository.
