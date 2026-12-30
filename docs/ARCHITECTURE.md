# Architecture

Yapdeck is a Rust audio engine with a disposable window. The engine runs for as long as the app
does; the window (Tauri 2 + Svelte 5) is destroyed when you close it to the tray, so nothing but
the engine stays in memory.

```
crates/dsp       Effects, voice presets, clip rendering. Pure Rust, no I/O.
crates/sources   Search, downloads, playlist links, library importers. Async, no UI.
crates/bus       Shared-memory layout between the app and the Windows microphone component.
crates/strong    The strong noise filter, a library that is downloaded on demand.
crates/apo       Windows Audio Processing Object. Mixes the app's audio into the real microphone.
crates/engine    Playback, mixing, devices, live voice chain.
crates/studio    The sound editor: projects, their mixer, export and repairs.
crates/beat      Listens to a song: tempo, beats, key, loudness and parts.
crates/stretch   Changes tempo and pitch independently, live or for a whole recording.
crates/dj        Up to four decks and a mixer: sync, scratching, effects, transitions, live mashups.
crates/stems     Takes a song apart into voice, drums, bass and the rest.
crates/mashup    Makes one song out of two to four.
app              Tauri shell: commands, library, hotkeys, remote server, tray.
ui               Svelte front end.
integrations     Stream Deck plugin.
```

The page is made of pieces that are loaded when they are opened, and only the sounds are there from the
start. While the window is open but nobody uses it, the browser engine is asked to save memory. If it has
grown far beyond what it took at first, the page is loaded again and goes back to where it was, unless that
could lose something (`app/src/window/idle.rs`, `ui/src/lib/rest.ts`).

## Audio rules

- Everything inside the engine is `f32` at 48 kHz.
- Code reachable from an audio callback never allocates, locks, logs or panics.
- A playing sound streams from disk through a small ring buffer, so a ten-minute track costs the
  same memory as a one-second clip.
- Every sound is fed to two independent outputs: *monitor* (what you hear) and *mic* (what others
  hear). Each output has its own volume and its own clock, so there is no drift to correct.

## The queue

`app/src/queue/list.rs` decides what plays next and knows nothing about sound. `app/src/queue/mod.rs` carries it
out, behind the same lock as everything else that plays, and moves on when the engine reports the end of a sound.
To mix two sounds it asks the engine for a cue some seconds before the end. The thread that feeds the sounds is
awake then anyway, so there is no timer, and the cue stays right after a pause or a jump. The long fades happen in
the outlets, sample by sample.

## The real microphone (Windows)

`yapdeck_apo.dll` is loaded by the Windows audio engine on the capture device you choose. It holds
no effects and makes no decisions. Each block it does one of three things:

| Mode | Output | Added voice latency |
|---|---|---|
| Pass | microphone | none |
| Mix | microphone + app audio | none |
| Replace | app audio (the voice after noise suppression and effects, plus sounds) | about one block plus the filter and the effects |

Windows has several places for such a component, and drivers differ in which ones they honour. The setup
tries them from best to worst: once per device, after and then before the effects of others, per mode, per
stream, and the way of Windows 7. After each one it records from the microphone like a recorder, like a chat
and like a chat that wants no processing, and looks for the component's heartbeat, so "connected" means that
it was seen working. If nothing works, the device is put back as it was.

Programs can ask Windows for a microphone without any processing (`AUDCLNT_STREAMOPTIONS_RAW`), and then only
the effects that sit on the whole device run. Discord does so with "Bypass System Audio Input Processing". If
that place is taken, the setup settles for the best other one, and the app watches: when a program has a
recording session on the microphone and the component shows no sign of life, the window names the program and
explains what to change in it (`app/src/mixer/windows/listeners.rs`, `find_bypass` in `app/src/mic.rs`).
Yapdeck never edits the settings of another program.

If the app stops answering, the component fades back to the plain microphone.

If the component stays silent instead, the app listens to the microphone itself for what it needs: recording,
hearing yourself and the level meter. The component takes over again as soon as it delivers
(`Turns` in `crates/engine/src/mic.rs`).

## Threads that audio waits for

The device callbacks and the thread that fills their buffers ask Windows for its *Pro Audio* priority
(`crates/engine/src/priority.rs`), so that a busy window or game does not make them late. The buffers of the
editor are short, because changes should be heard at once. If one runs dry all the same, more is made ahead of
time from then on. Long work, such as decoding, runs at the lowest priority.

## Noise suppression

`crates/engine/src/noise.rs` puts three open-source filters behind one interface that takes 10 ms at 48 kHz:
WebRTC's suppressor ([sonora](https://crates.io/crates/sonora)), RNNoise
([nnnoiseless](https://crates.io/crates/nnnoiseless)) and DeepFilterNet 3
([deep-filter-rt](https://crates.io/crates/deep-filter-rt)). The last one weighs more than the rest of the app,
so it is a library of its own, `crates/strong`, that `crates/sources` downloads from a release of this
repository when somebody chooses it, and checks against a pinned checksum. All of this runs on the
microphone thread, before the effects. A filter is made on a thread of its own, because loading the large
model takes a moment, and dropped as soon as it is switched off.

## The sound editor

A project (`crates/studio/src/project.rs`) only says what goes where: clips point at stretches of recordings,
and nothing that is done to them changes a file. The window owns the project, keeps its history and sends it
whole after every change, so undo is a list of earlier projects.

Recordings are decoded once to files in the cache, next to an overview that the waveforms are drawn from. They
are named after a hash of the original file, so the same recording is never decoded twice and a changed one is
never mistaken for it (very large files skip the hash and get a name of their own). They stay for the next time, up to 1 GB, and those not used for longest go first
(`Store::tidy`). What is decoded already can be heard and seen while the rest is on its way. The mixer
(`mixer.rs`) reads the stretches it needs while it plays, so an hour of audio costs no more memory than a second.
A thread of its own fetches the next seconds from the disk, so a slow one is not heard. Clips, tracks and the mix can all have effects. Each stage reads ahead by the lag of its own effects,
which keeps everything in time. A change while it plays builds the new arrangement and blends into it. Exporting
runs the same mixer without waiting for the clock.

Another speed or pitch is rendered in the background and kept in the cache; until it is ready, a rough version
plays. The project is dropped from memory when the window closes, and the page is only loaded when it is opened.

The timeline is a canvas that is only painted when something changed (`ui/src/studio/frames.ts`). Waveforms are
drawn once into tiles for a few fixed zoom levels and stretched in between (`tiles.ts`), so moving around costs
the same with ten pieces and with hundreds. The line that shows what is playing is an element of its own, and
moving it paints nothing.

A clip has three lines over time: volume, filter (`sweep`) and bass. Mixes and drops are made of nothing else than
these lines, cuts and a few recordings, so whatever they do can be changed by hand afterwards
(`crates/studio/src/dj`). `mix` and `drop` are plain functions: a project and what `crates/beat` knows about its
songs go in, another project comes out, with recipes for the recordings it still needs (`sounds.rs`: risers, rolls,
impacts, a stretch that glides from one tempo to another, a few beats played by the mixer itself). Beats are laid
over each other by fitting a line through all of them, not only at the first. A song that comes in parts, or was cut
into pieces, is found again by where its recording would begin (`tune.rs`).

`app/src/studio_dj.rs` listens to the songs, makes these recordings and gives the project back without opening it.
The window decides whether to keep it (`ui/src/studio/dj`). It remembers what the project was before, so another
style is worked out from there and takes the place of the last step, and undo always leads back to the start.

## Trying an edit

The dialog for trimming and effects renders nothing until somebody saves. The recording is decoded once to the cache
when the dialog opens (`app/src/trying.rs`), and a `Tryout` (`crates/studio/src/trial.rs`) plays it with whatever the
edit is at that moment. Pitch, speed, fades and the knobs of effects change on the way. What cannot, such as another
chain of effects, starts next to the old one and takes over within 20 ms. Saving evens out the loudness, so this does
too: it compares what goes into the effects with what comes out.

## The decks

`crates/dj` has two layers. The `Rig` knows nothing about sound cards: it takes actions and makes blocks of 128
frames, so all of it is tested without playing anything. The `Desk` runs one on a thread of its own, which exists
only while something is on the decks, and writes to a ring that is kept nearly empty (`Feed`), so a hand on a
record is heard at once. What others hear is a second ring next to it.

A song is decoded once to the cache and listened to once (`crates/beat`). What was learned stays in the data
folder in `dj`, together with cues and corrected beats. Decoded songs stay in the cache, up to 3 GB while the app
runs and 1 GB after it. The page never sends more than an action, and asks for the state with every frame it draws.

Two decks exist from the start, C and D from the moment somebody asks for them. A way from one song to another
(`blend.rs`) is a picture of the whole mixer for every moment, written in beats, so that everything changes on a
bar line; `mix.rs` puts the hands where the picture wants them, and `choose.rs` picks one that fits the songs and
the evening. A drop (`drop.rs`) is tension, silence, the best strong part, a phrase in which the song is more than
itself, and a landing at its end. The weave (`weave.rs`) plays up to four songs as one and hands their parts
around every eight bars. Drops and weaves work on a layer of their own (`knob.rs`), so the knobs of the user stay
where they are. What they need to know about a song, such as where somebody sings, is found out once while the
file is read ahead (`study.rs`).

The rig makes no difference between playing and testing, and while it makes sound it never asks the system for
memory: a test counts. Whatever is done with goes into a bin that another thread empties. Effects for a whole deck
(`look.rs`) are made before they are handed over, and a deck reads ahead by as much as they answer late, so it
stays on the beat. A finished mashup plays through the same rig, next to the decks, so whoever hears them hears it.

Synced decks do not chase each other: the follower takes its place from the beat grid of the leader and
corrects the last thousandths by changing its speed a little. Tempo changes go through a time stretcher, and
scratching goes around it, straight to the recording.

The voice, the drums and the bass of a song are kept with 16 bits in one file next to it. The rest is the song
minus those three, worked out while reading (`crates/studio/src/parts.rs`). So a song whose parts are all on is
exactly the original, and turning a part down subtracts it. The network that does the work comes as a separate
download (`app/src/stems.rs`) and is dropped from memory soon after the last song. On Windows it runs on the graphics
card, in a second process of Yapdeck (`crates/stems/src/helper.rs`): if a driver crashes, hangs or gives wrong numbers,
only that process goes, and the song goes on on the processor.

## Files for other programs

Dragging a sound out of the window, or copying it, hands over a file with the sound's own name from the cache
(`app/src/share.rs`). Large recordings go out as MP3, because chats refuse them otherwise.

## Shared collections

A `.yappack` is a zip file with a `pack.json` and the audio (`app/src/packs.rs`). It may come from anybody:
names in it are only looked up inside the zip and never become paths, every file has to decode as audio,
and nothing is added before the user has seen the list. `.yappack` and `.yapvoice` files open Yapdeck,
which hands them to its window.

## The mixer

The system already keeps a volume, a mute and an output for every program; the mixer shows and changes
those (`app/src/mixer`, Windows only). One thread owns all of its COM objects and sleeps while the page
is closed. The output of a program goes through the internal interface that the Windows settings use,
because there is no public one.

Letting others hear a program records what that program and its children play (process loopback, Windows
10 2004 or later) and hands it to the microphone thread as a live feed. It follows the microphone's clock
like your own voice does when you hear yourself. The recording is taken after the program's volume, so
that volume is divided out again.

No program goes above 100% in Windows. For more than that, or for effects, Yapdeck takes the program over: it
turns it down by 60 dB, records it, undoes that, applies the effects, and plays the result on the same
device. Windows remembers volumes, so before touching one Yapdeck writes it down, and a second tiny process
puts it back if the app ends without doing so (`app/src/mixer/windows/guard.rs`).
