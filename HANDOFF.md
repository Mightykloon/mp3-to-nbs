# Handoff: hearing the game's other sounds, and 95% of the notes

Branch `fix/detect-game-sounds`, 30 December 2026. **Work in progress: not ready to merge, and the .exe is not rebuilt.**

## The goal

1. Recognise Minecraft's other sounds (not just note blocks) and write them into the .nbs as themselves.
2. At least 95% accurate songs. Counted note by note against songs whose notes are known, not by how alike it sounds: files that were
   "0.94 alike" had only 49% and 74% of their notes right.

## Where it stands

F = the balance of "right" (written notes that are real) and "found" (real notes that were written). Two real recordings have a known answer:

| | before | tempo given by hand | now, by itself |
|---|---|---|---|
| Ambient Caves (9.98 ticks a second) | 74.2 | 95.9 | **95.6** |
| Abstract Ringing (11.98) | 49.1 | 91.4 (92.0 with `FAINT=0.0001 BESIDE=0.02`) | **76.1: it takes 18 ticks instead of 12** |

"Before" is the whole recording, the others its first pass. Only these two songs are measured; nothing is known for any other.

## What was changed (`src/blocks.rs` unless named)

- `curved`: all instruments share one tuning curve by key; keys far off it were misheard. `tune` compares longer stretches.
- `fill`, `retime`: every tick gets a strike where the clear ones around say it is, instead of up to 32 ms off.
- `offer`, `settle`, `drop_faint`: neighbouring ticks are solved together, so soft repeated notes aren't lost in the one before.
- `unexplained_at`, `Paces::faster` (`pace.rs`): tries two and three times the ticks.
- `effects.rs`: compares what is left over with every sound of the installed game (4,961 files, less music, ambience and long ones).
- `sounds.rs`: `Library` in place of a list. `nbs.rs`: the song's own instruments, as `minecraft/random/orb.ogg`. The orb is now itself and no
  longer a bell (that was a semitone too high).

## What is broken or not proven, most important first

1. **The tempo:** Abstract Ringing takes 3x (unexplained 24.7, then 16.3) where 2x is right. More ticks always fit a little better. Idea, not
   tried: prefer 2x unless 3x is much better, and take the faster one only if the ticks between hold clear notes.
2. **A failing test:** `a_song_of_note_blocks_comes_back_block_for_block` finds 354 of 449 (97% wanted). Its recording detunes each key at
   random, against the shared curve: with `STRAY=8` (keys may be 8 hundredths off the curve, now 1) it passes. What that does to the two
   real songs isn't measured: do that before changing the number or the test.
3. **Other sounds aren't proven.** Necron Doom (20 to 80 s) still has 58% unexplained and *no* sound was found in it. In the two known songs
   `random/successful_hit` was found 59 times where the truth has orbs (53 orbs missed): a wrong find, the same bell-like sound. Not
   tried: made-up songs with known effects, which is the first thing to build. Suspects: the thresholds in `effects::find` (0.6, 0.25, 0.12),
   and noise that was already patched up with snares and clicks before the search.
4. Flutes are heard that aren't there (159 in Abstract Ringing): instruments that only ever play softly should be doubted.
5. Before release: `src/lab.rs`, the environment variables (`SHOW LEFT STARTS PROBE RATE ...`) and `examples/hear.rs`' use of them go; README
   (it says other sounds are left out) and its numbers; the .mid leaves out effects; the window with a real file; the .exe.

## How to measure

    cargo build --release --example hear
    SECONDS=97 target/release/examples/hear.exe <recording.mp3> <out.nbs>    # SHOW=1 tells more, RATE=11.98 forces the ticks
    node tools/score.js <known.nbs> <out.nbs>                                # follows a slow drift between the two
    node tools/where.js <known.nbs> <out.nbs> 45 14                          # tick by tick; or: 0 0 pos

A run of both songs takes about 20 to 40 seconds. The recordings and the known songs are not in this repository.

Tests on this branch: 16 of 16 unit tests pass, 2 of 3 in `tests/convert.rs`.
