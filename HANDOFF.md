# Handoff: hearing the game's other sounds, and 95% of the notes

Branch `fix/detect-game-sounds`, 31 December 2026. **Not merged, no release. `mp3-to-nbs.exe` and `game-sounds.exe` are not rebuilt.** It
compiles without warnings, and all 25 tests pass (22 unit tests, 2 of them new, and 3 in `tests/convert.rs`; none was loosened).

## The goal

1. Recognise Minecraft's other sounds (not just note blocks), in songs and in the sound of videos.
2. At least 95% of a song's notes, counted note by note against songs whose notes are known.

## Where it stands

"Right" = written notes that are real, "found" = real notes that were written, F = the balance of both.

F before is that of the build of 30 December, measured again on the same day as the new one: it gave the numbers of the last handoff.

| | F before | F now | right | found | other sounds: hits / missed / wrong (before) |
|---|---|---|---|---|---|
| Ambient Caves (97 s) | 97.4 | **97.5** | 99.3 | 95.9 | none |
| Abstract Ringing (142 s) | 96.4 | **97.4** | 98.7 | 96.0 | 120 / 0 / 0 (116 / 4 / 1) |
| made-up 31 | turned away | **100** | 100 | 100 | 40 / 0 / 0 |
| 32 | 79.0 | **99.4** | 99.5 | 99.3 | 123 / 0 / 2 (123 / 0 / 168) |
| 33 | 75.5 | **100** | 100 | 100 | 115 / 0 / 0 (85 / 30 / 0) |
| 34 | turned away | **100** | 100 | 100 | 74 / 0 / 0 |
| 35 | 99.0 | **99.6** | 99.8 | 99.5 | 153 / 1 / 1 (154 / 0 / 4) |
| 36 | 99.8 | **100** | 100 | 100 | 32 / 0 / 0 (32 / 0 / 0) |
| 23 | 80.2 | **100** | 100 | 100 | 155 / 0 / 0 (114 / 41 / 0) |

All of these were used to choose what is in the program, so they are no proof any more. **Fresh seeds, looked at only after the last change:**

| seed | F before | F now | right | found | other sounds: hits / missed / wrong (before) |
|---|---|---|---|---|---|
| 41 | turned away | **87.2** | 98.3 | 78.3 | 95 / 0 / 0 |
| 42 | 99.3 | **100** | 100 | 100 | 27 / 0 / 0 (27 / 0 / 0) |
| 43 | 98.1 | **100** | 100 | 100 | 96 / 0 / 0 (96 / 0 / 5) |
| 44 | 94.3 | **98.7** | 98.2 | 99.1 | 148 / 0 / 8 (147 / 1 / 13) |
| 45 | 99.3 | **100** | 100 | 100 | 35 / 0 / 0 (35 / 0 / 0) |
| 46 | 70.2 | **90.5** | 86.9 | 94.5 | 111 / 0 / 1 (104 / 7 / 101) |

**Read these with care.** `examples/song.rs` makes its sound with the same functions the program now compares with, so made-up songs come out
better than a recording from the game can. The real ones gained 0.1 and 1.0. There are only two of them, and both were used for choosing.

**The list of sounds in a recording** (`game-sounds.exe`, for videos; not measured again since 30 December), on made-up recordings, at the usual 50% sure: 74% found (100 of
135) and 2% of the finds wrong; with loud note block music behind 57% (51 of 90) and 6%. Never measured on a real video or with voices.

## What was changed on 31 December

- **The cause of song 32's 168 wrong sounds:** `blocks.rs` took waves that were already at 22050 a second and put them in tune from there, which
  loses their highest tones, and its steps of an eighth of a hundredth were too coarse for long sounds. What was left over was written down as
  orbs and level-ups. `Bank::played` now makes each wave from the file in one step, and `tune` halves its steps down to about 0.01.
- `USUAL`: how far keys are off in recordings from the game (the same in all three looked at) or not at all (two, likely straight from Note Block Studio).
  Keys that are seldom heard are guessed by the nearer of the two.
- `begin` tunes other sounds by a longer piece before it looks for the pace: their later parts looked like strikes of their own.
- `reconsider`: the up to 40 strikes that leave the most are chosen anew, also a little earlier and later and without each of their notes.
- `effects.rs`: 6 passes instead of 3. A sound heard once counts if it is beyond doubt. If over 6% is unexplained (`REST`), what is left is
  listened to once more. The last two are why 31 isn't turned away any more, the passes why 34 isn't.
- `between`: no more ticks if hardly anything is left to tell by (song 31 came out at 27 ticks a second instead of 9).
- `sweep` keeps sounds of over 3 s whole. `audio.rs`: the same sum, faster.

**Time:** the two real songs 13 to 14 s and 16 to 20 s, songs with other sounds 28 to 51 s before and 36 to 65 s now, two running at once.

**6 passes by themselves**, before anything else was changed: only song 23 gained (80.2 to 85.7), all others stayed the same. With the better waves they
matter more: with 3, 23 was turned away, with 6 it had 99.3.

**Tried and dropped:** tuning once more after `reconsider` (Abstract Ringing 97.0 to 96.7, together with the first form of that); a rule in `pace.rs` against 5 or 7 ticks between strikes (all 15 songs came out the same to the last byte without it).

## What was there before

- `ears.rs`: the search for any of the game's sounds. `bin/game-sounds.rs` lists them. `effects.rs` uses it for songs: three pieces of 10 s, up to
  8 sounds.
- `blocks.rs`: `between` finds missing ticks by what strikes there explain. `strike` tries high tones some whole waves earlier and later.
- `pace.rs`: `missing` (an early look for ticks between), a pace too fast for a song is divided by up to 6.
- `random/orb` and `random/successful_hit` are exactly the same audio, so either name is right.

## What is broken or not proven, most important first

1. **The wrong number of ticks**, the only big fault left in made-up songs. 41 gets half of them (4.5 instead of 9; `between` says 1.13, it takes
   1.3), 46 gets 13.5 instead of 9: all loud strikes are 4 ticks apart there, 2.25 a second, slower than `SLOWEST`, so three times that fits as
   well as twice. An idea, not tried: offer `between` both and take what explains more. 41 and 46 are no fresh seeds then.
2. **A third real song with known notes** is needed: nothing else shows whether 97% holds.
3. The numbers `REST` (6%), 1000 for a sound heard once, and 2% in `between` were chosen by one to nine songs.
4. In song 44, 8 orbs are written that aren't there, all soft. Not looked into.
5. Notes on a sound's own keys are assumed: other sounds off the keys of a note block are left out of songs.
6. Real videos: compare a list with what is seen. MP4 can't be read, its sound has to be saved as WAV or MP3.
7. Before release: `src/lab.rs` and `SHOW`/`EARLY` go (`blocks.rs`, `effects.rs`, `pace.rs`), as do the `DBG` output and `Song::report`; the .mid leaves out other sounds;
   the window with a real file; rebuild the .exe; the README's "0.94 alike" numbers and the times it takes are from the old version.

## How to measure

    cargo build --release --examples
    SECONDS=97 target/release/examples/hear.exe <recording.mp3> <out.nbs>    # SHOW=1 to 3 tells more
    node tools/score.js <known.nbs> <out.nbs>                                # also counts the other sounds by themselves
    node tools/where.js <known.nbs> <out.nbs> 45 14                          # tick by tick
    target/release/examples/song.exe <out.wav> <seed> 30 <sounds> <ticks>    # a made-up song and its .nbs; all seeds were
                                                                             # made with seed%3+2 sounds and seed%5+8 ticks
    target/release/examples/mix.exe, sounds.exe, tools/score-sounds.js       # the same for the list of sounds

The real recordings and known songs are not in this repository.
