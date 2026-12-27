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
app              Tauri shell: commands, library, hotkeys, remote server, tray.
ui               Svelte front end.
integrations     Stream Deck plugin.
```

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

Recordings are decoded once to files in the cache, next to an overview that the waveforms are drawn from. The
mixer (`mixer.rs`) reads the stretches it needs while it plays, so an hour of audio costs no more memory than a
second. Clips, tracks and the mix can all have effects. Each stage reads ahead by the lag of its own effects,
which keeps everything in time. A change while it plays builds the new arrangement and blends into it. Exporting
runs the same mixer without waiting for the clock.

Another speed or pitch is rendered in the background and kept in the cache; until it is ready, a rough version
plays. The project is dropped from memory when the window closes, and the page is only loaded when it is opened.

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
