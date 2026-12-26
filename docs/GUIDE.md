# Guide

- [Your microphone](#your-microphone)
- [Adding sounds](#adding-sounds)
- [Playing sounds](#playing-sounds)
- [Trimming and effects](#trimming-and-effects)
- [Hotkeys](#hotkeys)
- [Push to talk](#push-to-talk)
- [Voices](#voices)
- [The voice lab](#the-voice-lab)
- [Command line](#command-line)

## Your microphone

Open **Settings, Audio and mic**.

**Your real mic** (Windows) is the one to use. Pick your microphone, press **Connect** and accept the
permission prompt. In Discord, your game or OBS, keep that same microphone selected.

**A virtual mic** is for macOS, and for the rare device that does not accept the component. On
Windows and macOS you install a free virtual cable, choose it in Yapdeck, and then choose the other
end of it as the microphone in each program. On Linux Yapdeck creates "Yapdeck Mic" and makes it the
default while it runs.

**Just for me** plays sounds only in your headphones.

In Discord, turn off *Noise Suppression* and *Echo Cancellation*, or choose the *Studio* input
profile. They treat most sounds as noise and remove them.

## Adding sounds

| From | How |
|---|---|
| The web | **Discover**. The big button plays a result once without saving it, the scissors let you edit it first, the plus adds it as it is |
| A link | Paste it into the same search box. Playlists open a list where you choose what to import |
| Your computer | Drop files or folders anywhere in the window, or press **Add sounds** |
| Another soundboard | **Add sounds** offers Soundpad and Soundux when it finds them |
| Your microphone | **Add sounds, Record** |

YouTube, SoundCloud and matching songs from Spotify and similar services need one extra download,
yt-dlp. Yapdeck offers it the first time and keeps it up to date.

## Playing sounds

Click a pad, or press its hotkey. Right-click a pad for everything else.

**When pressed** decides what a second press does: start over, stop, overlap, play only while held,
or loop until pressed again. Set the default in **Settings, Playback** and exceptions per sound.

The two sliders at the bottom right are how loud sounds are for you and for others. They are
independent, so you can turn yours down without changing what others hear.

Start typing anywhere in the library to search it, and press Enter to play the first result.
Ctrl-click or Shift-click selects several pads. Drag pads onto a collection to file them.

## Trimming and effects

Choose **Trim and effects**. Drag the two handles, or drag the middle to move the selection. The
mouse wheel zooms, and Shift with the wheel scrolls. Pick a ready-made effect, or turn on
**Build your own effect** to chain any of the voice effects.

Edits never touch the original file. **Reset** brings it back.

## Hotkeys

Set them per sound, per voice and per collection (which plays a random sound from it), and for
actions such as *Stop all sounds* in **Settings, Hotkeys**. Middle and side mouse buttons work too.

Hotkeys do not take the key away from your game, and they still fire while you hold Shift or Ctrl to
run or crouch. If a game runs as administrator, Windows hides its keys from other programs: run
Yapdeck as administrator as well.

On Linux with Wayland, programs cannot see global keys. Bind the [command line](#command-line) in
your desktop's keyboard settings instead.

## Push to talk

If you use push to talk, turn on **Hold my talk key for me** and set the same key you use in Discord
or your game. Yapdeck keeps it pressed while a sound plays. Some games ignore simulated keys.

## Voices

Click a voice to use it. The switch at the bottom left turns effects on and off, and the ear lets you
hear yourself: use headphones for that.

Mark a few as favourites, then set *Next favorite voice* in the hotkeys to flip through them mid-call.

## The voice lab

**Customize** opens the effects of a voice. They run in order, and you can drag them, switch them off
one by one, or add more. Double-click a slider to put it back. Everything you change is heard at
once.

Saving a changed preset keeps it under the same name, and **Back to the original** undoes it.
**Share as a file** writes a small `.yapvoice` that others can drop into their window.

## Command line

A second launch passes its request to the running app:

```sh
yapdeck --play "Air horn"
yapdeck --stop
yapdeck --voice helium
yapdeck --voice off
```
