```
                 _____     _                 _
 _ __ ___  _ __ |___ /    | |_ ___     _ __ | |__  ___
| '_ ` _ \| '_ \  |_ \    | __/ _ \   | '_ \| '_ \/ __|
| | | | | | |_) |___) |   | || (_) |  | | | | |_) \__ \
|_| |_| |_| .__/|____/     \__\___/   |_| |_|_.__/|___/
          |_|
                    - - d - - ->                      (\(\
     drop a song in, get note blocks out              ( o.o)
                                                      o_(")(")
```

**mp3 to nbs** is a small Windows program that listens to an MP3 (or WAV) and writes it down as a song for
[Note Block Studio](https://noteblock.studio), the editor for Minecraft's note blocks. Drop a file on its window, and the `.nbs`
is saved beside the original.

It works offline, is a single file of 1.2 MB, and needs nothing installed. A song of five minutes takes 2 to 3 seconds.

```
                            mp3  -d- ->  nbs


        -  --  --  --  --  --  --  --  --  --  --  --  --  --  -
        |                                                      |

                (\(\         drag and drop an mp3 here
        |       ( o.o)                                         |
        |       o_(")(")     or                                |

                             [ select a file ]
        |                                                      |
        |                                                      |

         --  --  --  --  --  --  --  --  --  --  --  --  --  --


         [x] drums                 how many notes to pick up

         [ ] save a .mid too        fewer  (normal)  more
                                                                 z
                                                          /\_/\
                                                         ( -.- )
                                                          > ^ <
```

## [ what it does ]

```
   .-----------.        .------------------------.        .-----------.
   | song.mp3  |        |  which notes?          |        | song.nbs  |
   | song.wav  | -d- -> |  how loud, how long?   | -d- -> | song.mid  |
   |           |        |  which drums?          |        | (if you   |
   '-----------'        |  what speed?           |        |  want it) |
                        '------------------------'        '-----------'
```

- **Finds the notes** of the whole mix, with their volume and their place between left and right.
- **Finds the drums**: kick, snare and hat.
- **Finds the speed.** A song with a steady beat gets ticks of its own, so that its notes fall on them. Otherwise it is 20 ticks a
  second, the game's own pace.
- **Only uses keys that a note block has.** The instrument tells how deep a note is:

```
   F#1         F#2         F#3                     F#5                     F#7
    |---bass----|--guitar---|---------harp----------|---------bell----------|
```

From F#1 to F#7 every note keeps its pitch. Lower and higher ones are moved by octaves until they fit.

## [ how to use it ]

Build it (see below) and open `mp3-to-nbs.exe`. Then drop files or a folder on the window, or press `[ select a file ]`.
Dropping files on the program's icon works too.

```
   [x] drums                 also writes kick, snare and hat
   [ ] save a .mid too       also writes a MIDI file, with the original pitches

    fewer  (normal)  more    how sure it must be of a note:
      |                |
      |                '---  picks up quiet notes, and some wrong ones
      '--------------------  a clean result
```

Nothing is ever overwritten: a second try becomes `song (2).nbs`.

```
                          A Song.mp3  (2 of 3)



                                          o
            o o             o       o o o | o
            | |             | o     | | | | |             o
          o | |           o | |   o | | | | |     o o   o |
          | | | o   o o o | | | o | | | | | | o   | | o | | o
          | | | | o | | | | | | | | | | | | | | o | | | | | |

                             (\(\
                             ( ^.^)
                             o_(")(")

          [#######################>..........................]  47%

          - listening for notes
                                                          /\_/\
                                                       d ( o.o )
          [ cancel ]                                      > ^ <
```

## [ what to expect ]

No program hears every note in a finished mix.

```
   .---------------------------.-------------------------------------------.
   | a tune on one instrument  | comes out nearly complete                 |
   | a full song               | loud notes are found, many quiet ones not |
   | a voice                   | becomes notes, its words are lost         |
   | more than 50 minutes      | ( ;.;) too long                           |
   '---------------------------'-------------------------------------------'
```

## [ how to build it ]

With a recent [Rust](https://rustup.rs) (1.101 was used) on Windows:

```
cargo build --release
cargo test
```

The program is then `target/release/mp3-to-nbs.exe`.

## [ how it works ]

```
   song.mp3
      |
      v
   audio.rs ........ reads the file, brings it to 22,050 samples a second
      |
      v
   model.rs ........ Spotify's Basic Pitch network: how likely does each piano
      |              key sound, and start? 86 times a second, in two looks:
      |              at everything, and at the loud part only
      |
      +----------------------------.
      v                            v
   transcribe.rs                drums.rs
   where notes may begin        where drums may be hit
      |                            |
      +----------------------------'
      v
   judge.rs ........ small networks decide which of these are real
      |
      v
   tempo.rs ........ finds the song's ticks
      |
      +----------------------------.
      v                            v
   nbs.rs                       midi.rs
   song.nbs                     song.mid
```

`convert.rs` holds it all together. `window.rs` is the window and `screen.rs` draws its characters: all that you see in it is ASCII.

## [ thanks to ]

- [Basic Pitch](https://github.com/spotify/basic-pitch) by Spotify, under the Apache License 2.0. Its weights are in this repository;
  [model/NOTICE.md](model/NOTICE.md) says what was changed.
- [Symphonia](https://github.com/pdeljanov/Symphonia), which reads the MP3s.

```
                                                               /\_/\
   - - - - - - - - - - - - - - - - - - - - - - - - - - - d    ( -.- ) z Z z
                                                               > ^ <
```
