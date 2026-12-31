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
instruments are known, and the experience orb. Other sounds of the game that a song plays are looked for too and written as
instruments of their own, but not reliably yet: see below.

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

## [ which game sounds are in it ]

`game-sounds.exe` is a second, small program without a window. It lists which of Minecraft's sounds a recording holds, any of the
almost 5,000 but its music, and when: in the sound of a video for example, also while note blocks play. It takes MP3 and WAV, mono or
stereo, at any sample rate. Minecraft has to be installed.

```
game-sounds recording.wav                      a table
game-sounds recording.wav --json               one object for each sound, in a list
game-sounds recording.wav --out list.txt       into a file
game-sounds recording.wav --from 60 --to 90    only a part of it, in seconds
game-sounds recording.wav --sure 80            only what is at least 80% sure; 50 if not given, 0 shows all
game-sounds recording.wav --notes no           without note blocks

   second   pitch  volume    pan  sure  sound
    2.387   1.934   0.235  -0.18   99%  mob/wither/idle1  (entity.wither.ambient)
    5.240   1.217   0.215  -0.24   99%  random/eat1  (entity.generic.eat)
```

- **pitch**: 1 is as the file is, 2 an octave higher. **volume**: 1 is as loud as the file is, so it depends on how loud the video is.
- **sound**: the file, and in brackets the events that play it. `a = b` are files that hold exactly the same sound, `a, or b` such that
  can't be told apart there.
- Sounds that the installed version doesn't have, such as those of a server's resource pack, can't be found.

Measured on made-up recordings with known sounds (half of them any of the game's, at pitches of 0.5 to 2, one and a half a second, some
nearly silent, and noise as a video's compression adds it):

| | of the sounds there, found | of those found, wrong |
|---|---|---|
| nothing else to be heard | 74% (100 of 135) | 2% |
| with a loud recording of note block music behind | 57% (51 of 90) | 6% |

What it misses is mostly quiet or right under something louder. With voices, or on the sound of a real video, it isn't measured yet.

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

These two numbers are from an older version. Since then it is counted note by note, for two recordings whose notes are known:

| | of the notes written, right | of the real notes, found |
|---|---|---|
| Ambient Caves | 99% | 96% |
| Abstract Ringing | 99% | 96% |

In made-up songs that also play some of the game's other sounds it is less sure: of six that nothing was adjusted to, four came out
almost complete, and two with about one in ten to one in five notes wrong or missing. Voices are left out. No program hears every note in a
finished mix.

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
