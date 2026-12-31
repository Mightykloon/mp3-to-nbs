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

It works offline and is a single file of 1.7 MB. Recordings of note blocks are recognised if Minecraft is installed, as their sounds
are compared with the game's; without it the program still runs, but treats them like any other music.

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

There are two ways, and the program finds out by itself which one a file needs.

```
                      .----------------------------------.
                      |  is it made of note blocks?      |
                      '----------------------------------'
                          | yes                   | no
                          v                       v
              .---------------------.   .---------------------.
              |  reads them off:    |   |  a best guess:      |
              |  which instrument,  |   |  which notes, which |
              |  key, tick, volume  |   |  drums, how loud    |
              '---------------------'   '---------------------'
                          |                       |
                          '-----------.-----------'
                                      v
                              song.nbs, song.mid
```

**A recording of note blocks**, from the game or from Note Block Studio, is taken apart into the sounds it was made of. All 16
instruments are known, and the experience orb, which becomes a bell. A song of five minutes takes 10 to 15 seconds.

**Any other music** goes through a network that hears notes. They are written for the instruments that reach that deep or high:

```
   F#1         F#2         F#3                     F#5                     F#7
    |---bass----|--guitar---|---------harp----------|---------bell----------|
```

From F#1 to F#7 every note keeps its pitch. Lower and higher ones are moved by octaves until they fit. Kick, snare and hat are
found too. A song of five minutes takes about 5 seconds.

Both ways find the song's speed, so that its notes fall on ticks. Where there is no steady one it is 20 ticks a second, the game's own
pace.

## [ how to use it ]

Build it (see below) and open `mp3-to-nbs.exe`. Then drop files or a folder on the window, or press `[ select a file ]`.
Dropping files on the program's icon works too.

```
   [x] drums                 also writes kick, snare and hat
   [ ] save a .mid too       also writes a MIDI file, with the original pitches

    fewer  (normal)  more    how sure it must be of a note:
      |                |
      |                '---  picks up quiet notes, and more wrong ones
      '--------------------  only what is certain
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

```
   .---------------------------.-------------------------------------------.
   | a recording of note       | sounds very much like it; what is lost    |
   | blocks                    | are the quietest notes under loud ones    |
   | a tune on one instrument  | comes out nearly complete                 |
   | a full song               | a sketch: many notes, but not all, and    |
   |                           | some wrong ones                           |
   | a voice                   | becomes notes, its words are lost         |
   | more than 50 minutes      | ( ;.;) too long                           |
   '---------------------------'-------------------------------------------'
```

Measured on 21 recordings of note block songs, by playing the results back and comparing the sound with the recording (1 is the same):

```
   the sound as a whole     0.94
   where notes begin        0.81
```

Other sounds in such a recording, like fireworks, cymbals or a voice, are left out. No program hears every note in a finished mix.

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
   audio.rs ........ reads the file
      |
      +-- made of note blocks ------------- anything else --.
      v                                                     v
   sounds.rs                                             model.rs
   reads the note blocks' sounds from the                Spotify's Basic Pitch network: how likely
   Minecraft that is installed                           does each piano key sound, and start?
      |                                                     |
      v                                                     v
   blocks.rs                                             transcribe.rs, drums.rs
   finds the sounds that together make the               where notes and drums may begin
   recording: what is left of it without                    |
   them gets as small as possible                           v
      |                                                  judge.rs
      v                                                  small networks decide which are real
   pace.rs                                                  |
   finds the ticks, also where a song                       v
   changes its speed                                     tempo.rs
      |                                                  finds the ticks
      '-----------------------.-----------------------------'
                              v
                       nbs.rs, midi.rs
```

A block's sound is always the same recording, only faster or slower. That is what makes reading them off possible: `blocks.rs` first
learns from the clearest notes how exactly in tune the recording is, then takes sound after sound out of it. A note stays only if it
explains more of the recording than chance would, and falls on a tick.

`convert.rs` holds it all together. `window.rs` is the window and `screen.rs` draws its characters: all that you see in it is ASCII.

## [ thanks to ]

- [Basic Pitch](https://github.com/spotify/basic-pitch) by Spotify, under the Apache License 2.0. Its weights are in this repository;
  [model/NOTICE.md](model/NOTICE.md) says what was changed.
- [Symphonia](https://github.com/pdeljanov/Symphonia), which reads the MP3s and
  Minecraft's sounds.
- Minecraft's sounds belong to Mojang. They aren't in this repository or in the program: it reads them where the game has put them.

```
                                                               /\_/\
   - - - - - - - - - - - - - - - - - - - - - - - - - - - d    ( -.- ) z Z z
                                                               > ^ <
```
