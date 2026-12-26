# Architecture

Yapdeck is a Rust audio engine with a disposable window. The engine runs for as long as the app
does; the window (Tauri 2 + Svelte 5) is destroyed when you close it to the tray, so nothing but
the engine stays in memory.

```
crates/dsp       Effects, voice presets, clip rendering. Pure Rust, no I/O.
crates/sources   Search, downloads, playlist links, library importers. Async, no UI.
crates/bus       Shared-memory layout between the app and the Windows microphone component.
crates/apo       Windows Audio Processing Object. Mixes the app's audio into the real microphone.
crates/engine    Playback, mixing, devices, live voice chain.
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

## The real microphone (Windows)

`yapdeck_apo.dll` is loaded by the Windows audio engine on the capture device you choose. It holds
no effects and makes no decisions. Each block it does one of three things:

| Mode | Output | Added voice latency |
|---|---|---|
| Pass | microphone | none |
| Mix | microphone + app audio | none |
| Replace | app audio (the voice after effects, plus sounds) | about one block plus the effects |

If the app stops answering, the component fades back to the plain microphone.
