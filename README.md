<p align="center">
  <img src="docs/images/icon.svg" width="104" alt="">
</p>
<h1 align="center">Yapdeck</h1>
<p align="center">
  A free, open-source soundboard and real-time voice changer<br>
  that plays through the microphone you already use.
</p>
<p align="center">
  <a href="https://github.com/Maxi23-1/yapdeck/releases">Download</a> ·
  <a href="docs/GUIDE.md">Guide</a> ·
  <a href="docs/TROUBLESHOOTING.md">Troubleshooting</a> ·
  <a href="CONTRIBUTING.md">Contribute</a>
</p>

![The Yapdeck sound library: a grid of solid colour pads](docs/images/sounds.png)

> **Status:** the first release is being finished. Until it is on the releases page, you can
> [build it yourself](#build-it-yourself).

## What it does

**Sounds**

- Plays into your **real microphone** on Windows. There is nothing to change in Discord or in your
  games, and nobody has to pick a virtual device.
- Finds sounds on MyInstants, YouTube, SoundCloud, Voicemod, the Internet Archive, Wikimedia and the
  BBC. Try one without saving it, trim it, give it an effect, then add it.
- Takes a link to a whole playlist from YouTube, Spotify, Apple Music, SoundCloud, Deezer or Tidal
  and lets you choose what to import.
- Brings your library over from Soundpad and Soundux, hotkeys included.
- Global hotkeys that work inside games, for the keyboard and the side buttons of your mouse.
- Evens out loudness, so no sound is ten times louder than the next.

**Voices**

- More than 140 voices, from Helium and Nervous Goat to Late-Night DJ.
- A voice lab with pitch, formants, autotune, vocoder, harmonies, reverb, distortion and some twenty
  more effects. Change any preset or build your own, and share it as a file.
- Your voice stays on your computer. There is no account, no cloud and no tracking.

**Everything else**

- Your phone as a wall of buttons: scan a code, nothing to install. See [the phone guide](docs/PHONE.md).
- A [Stream Deck plugin](docs/STREAM-DECK.md).
- 25 languages.

![The voices: one animated creature for each](docs/images/voices.png)

## It stays out of the way

The audio engine is Rust and sleeps when nothing plays. When you close the window to the tray, the
window is really gone and so is its memory.

Measured on a Ryzen 7 5800X with Windows 11, with the release build:

| | CPU, of one core | Memory |
|---|---|---|
| In the tray | 0% | 12 MB |
| In the tray, playing a song | 0.2% | 12 MB |
| In the tray, changing your voice live | 0.8% | 12 MB |
| Window open, nothing happening | 0% | 220 MB, nearly all of it the system's web view |

The heaviest voice of all takes about 2% of a core.

## Install

| System | File | Real microphone |
|---|---|---|
| Windows 10 and 11 | `.exe` installer | Yes |
| Linux | `.AppImage`, `.deb`, `.rpm` | Yapdeck creates a virtual microphone that you pick in each app |
| macOS 12 or later | `.dmg` | Yapdeck installs a virtual microphone that you pick in each app |

The installers are not signed yet, because certificates cost money this project does not have.

- **Windows** shows "Windows protected your PC". Choose *More info*, then *Run anyway*.
- **macOS** refuses the first time. Open *System Settings, Privacy & Security* and choose *Open Anyway*.

If you would rather not trust a stranger's build, every release is built in the open by
[GitHub Actions](.github/workflows), and you can build it yourself.

## Five minutes to your first air horn

1. Open Yapdeck and pick your microphone in the welcome tour.
2. On Windows, press **Connect** and accept the permission prompt. Audio pauses for a few seconds.
3. Add the starter pack, or search for something in **Discover**.
4. Join a call and press a pad.

The [guide](docs/GUIDE.md) covers hotkeys, push to talk, the editor and the voice lab.

## How the real microphone works

Windows lets a small component process the audio of a recording device. Yapdeck installs one on the
microphone you choose. It mixes in what the app sends and does nothing else: no effects, no network,
no decisions. When only sounds are playing, your voice goes through untouched and with no added delay.
If Yapdeck closes or crashes, your microphone carries on as normal.

Disconnecting from the settings, or uninstalling, puts the device back exactly as it was. The
[architecture notes](docs/ARCHITECTURE.md) have the details.

macOS offers no way to do this, so there Yapdeck installs *Yapdeck Mic*, a virtual microphone built from
[BlackHole](https://github.com/ExistentialAudio/BlackHole). On Linux it asks PulseAudio or PipeWire for
one, which goes away when Yapdeck closes.

## Build it yourself

You need [Rust](https://rustup.rs), [Bun](https://bun.sh) and CMake. On Linux, also the
[Tauri packages](https://v2.tauri.app/start/prerequisites/#linux) and `libasound2-dev`.

```sh
git clone https://github.com/Maxi23-1/yapdeck
cd yapdeck
cargo install tauri-cli --version "^2" --locked
cargo build --release -p yapdeck-apo   # Windows only: the microphone component
cd ui && bun install && cd ../app
cargo tauri dev                        # or: cargo tauri build
```

## Be decent

You are responsible for what you download and what you play. Use sounds you have the right to use,
follow the rules of the sites you get them from, and do not use a changed voice to deceive or harass
people. Yapdeck does not break copy protection: for services like Spotify it reads the public track
list and looks for each song elsewhere.

Yapdeck is not affiliated with any of the services or programs named here.

## License

[GPL-3.0-or-later](LICENSE). You can use, study, change and share it, and any version you hand to
others has to stay just as open.
