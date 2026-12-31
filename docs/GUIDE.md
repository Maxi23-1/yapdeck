# Guide

- [Your microphone](#your-microphone)
- [Noise suppression](#noise-suppression)
- [Adding sounds](#adding-sounds)
- [Playing sounds](#playing-sounds)
- [The queue](#the-queue)
- [Sharing a collection](#sharing-a-collection)
- [Changing many sounds at once](#changing-many-sounds-at-once)
- [Trimming and effects](#trimming-and-effects)
- [Hotkeys](#hotkeys)
- [Push to talk](#push-to-talk)
- [Voices](#voices)
- [The voice lab](#the-voice-lab)
- [The mixer](#the-mixer)
- [DJ](#dj)
- [Portable version](#portable-version)
- [Command line](#command-line)

## Your microphone

Open **Settings, Audio and mic**.

**Your real mic** (Windows) is the one to use. Pick your microphone, press **Connect** and accept the
permission prompt. In Discord, your game or OBS, keep that same microphone selected.

Yapdeck then records for a moment to see whether Windows really lets it in, and tries other ways to
connect if it does not. Press **Test** to repeat that check at any time. In the rare case that a
microphone takes none of them, everything is put back as it was and you can use a virtual mic.

**A virtual mic** is for macOS, and for the rare device that does not accept the component. On
Windows and macOS you install a free virtual cable (the settings link to them), choose it in Yapdeck,
and then choose the other end of it as the microphone in each program. On Linux Yapdeck creates "Yapdeck Mic" and makes it the
default while it runs.

**Just for me** plays sounds only in your headphones.

### Discord

Open **User Settings, Voice & Video** in Discord:

1. **Input Device**: the same microphone as in Yapdeck.
2. **Input Profile**: *Custom*, which shows the options below.
3. **Bypass System Audio Input Processing**: off. While it is on, Discord takes the microphone before
   Yapdeck can add anything, on microphones where another program holds the best place. The *Studio* profile
   turns it on.
4. **Noise Suppression**: *None*. It takes most sounds for noise and removes them. Turn *Echo Cancellation* off
   too if you use headphones.

You do not have to remember this. When a program records and leaves Yapdeck out, the bottom of the window says
which one it is, and **Fix it** first looks for a better way into your microphone and then shows these steps,
with a light that turns green as soon as your sounds get through. **Others can't hear you?** in **Settings,
Audio and mic** opens the same window.

## Noise suppression

It is off by default. Turn it on in **Settings, Audio and mic**, or with the button under your mic in the
mixer. It cleans your voice before the effects and never touches your sounds.

| Filter | Good for | Delay | Technology |
|---|---|---|---|
| Light | Fans, hum and other steady noise | 17 ms | The noise suppressor of WebRTC, which browsers use in calls |
| Balanced | Most noises | 20 ms | RNNoise, a small neural network |
| Strong | Keyboards, dogs, traffic | 40 ms | DeepFilterNet 3, a larger neural network. Yapdeck downloads it the first time you choose it, about 15 MB |

- **Noise to remove** leaves some of the noise when you lower it, which sounds more natural.
- **Silence when I'm not talking** closes the microphone between sentences.
- Turn on **Hear yourself** to compare them, with headphones.

Use one noise suppression at a time: turn off the one in Discord. It cannot tell your sounds from noise,
while Yapdeck adds them after the filter. People talking next to you are voices too, and no filter here
removes them.

## Adding sounds

| From | How |
|---|---|
| The web | **Discover**. The big button plays a result once without saving it, the scissors let you edit it first, the plus adds it as it is |
| A link | Paste it into the same search box. Playlists open a list where you choose what to import |
| Your computer | Drop files or folders anywhere in the window, or press **Add sounds** |
| A friend | Double-click the `.yappack` file they sent you, or drop it in the window |
| Another soundboard | **Add sounds** offers Soundpad and Soundux when it finds them |
| Your microphone | **Add sounds, Record** |

TikTok gives the sound of a video. If that is a song, you get the song, up to a minute of it. DuckDuckGo does the
searching there, so it gets to see what you look for.

YouTube, TikTok and SoundCloud work right away. When one of them refuses, or for links to other sites, Yapdeck
offers one extra download, yt-dlp, and then tries again.

## Playing sounds

Click a pad, or press its hotkey. Right-click a pad for everything else.

**When pressed** decides what a second press does: start over, stop, overlap, play only while held,
or loop until pressed again. Set the default in **Settings, Playback** and exceptions per sound.

The two sliders at the bottom right are how loud sounds are for you and for others. They are
independent, so you can turn yours down without changing what others hear. The middle is the normal
level and the far end is five times that. A limiter keeps loud sounds from breaking up.

Start typing anywhere in the library to search it, and press Enter to play the first result.
Drag pads onto a collection to file them.

**Duplicate** makes a copy that you can edit on its own, for a second version with another effect.

While a sound plays, its pad shows two buttons: pause, and stop. With several at once, the button with their
number at the bottom lists all of them, each with its own pause, stop and position.

To use a sound somewhere else, drag its pad out of the window and drop it into a chat or a folder. Ctrl+C on
a selected sound copies it as a file, and Ctrl+V in the library adds files you copied elsewhere.

Move the mouse along the bar at the bottom to see the time under it. Click to jump there, or drag.

## The queue

The queue plays sounds one after another while your pads keep working on top. Right-click a sound, several
selected ones or a whole collection and choose **Play next** or **Add to queue**, or drag sounds onto the button at the
bottom right. That button opens the queue: press a sound to jump to it, drag it to another place, or remove it.

- **Between sounds** mixes the end of each sound into the next one, or leaves a pause. Short sounds mix for less
  time, so that each is still heard.
- **Stop all sounds** also stops the queue. It keeps its place, and a long sound goes on where it was.
- A sound that is set to stop the others holds the queue only while it plays.
- A sound that cannot be played is skipped and marked.
- The queue is still there after a restart, but does not start by itself.

**Play all** in a collection plays its sounds one after another. That takes the place of the queue, and **Undo**
brings the old queue back.

In the queue, the arrow keys move between sounds, Alt with an arrow moves the sound itself, and Del removes it.
**Settings, Hotkeys** has keys for next, previous and pause that work inside games.

## Sharing a collection

Open a collection and press **Share**. Yapdeck saves one `.yappack` file with all of its sounds, their
emoji, colors and volumes. Send it however you like. Whoever opens it sees what is inside before anything is
added, and sounds they already have are skipped.

Hotkeys are not included. Trimmed sounds are shared the way you hear them, without the part you cut off.

## Changing many sounds at once

Press **Select several**, or Ctrl-click and Shift-click pads. With two or more selected, the panel on
the right changes all of them together: collections, color, emoji, volume, effect, what a press does
and who hears them. Right-click any of them for the same actions.

## Trimming and effects

Choose **Trim and effects**. Drag the two handles to choose the part you keep, or the bar between them to move all of
it. Click anywhere in the sound, or drag the white line, and it plays from there. The mouse wheel zooms. Zoomed in, drag
the small picture of the whole sound below, or the sound itself with the middle button, to move around. **Space** plays
and pauses. Pick a ready-made effect, or turn on **Build your own effect** to chain any of the voice effects.

Press **Listen** and change whatever you like while it plays: the pitch, the speed, any knob of any effect, the two
handles, even playing it backwards. You hear it at once, however long the sound is. The button next to **Listen**
repeats it until you stop it. Only **Save** makes the finished sound.

**Only me** and **Me and others** decide who hears it while you try it out. With **Me and others** it also goes through
your mic, and a line below tells you whether they are hearing it right now, or what is missing for that.

**Copy effects** takes everything you have done to a sound with you, its speed and pitch too. **Paste effects** puts it
on another one: on one or many sounds with a right click, on pieces, tracks or everything in the editor
(**Ctrl+Alt+C** and **Ctrl+Alt+V**), on a voice, on a song of the DJ or on an app in the mixer. The small button on an
effect copies only that one.

Edits never touch the original file. **Reset** brings it back.

## The sound editor

Right-click a sound and choose **Edit in the editor**, or open the **Editor** tab and drag something onto it: a
sound from the list on the right, a result from one of the services, or files from any folder.

The **+** next to a sound puts it exactly where the line is, and so do pasting and recording your voice. That works
while it plays too: press **+** again and again, and the sounds land one after the other as the line moves on. Nothing
that is already there gets cut or moved.

While you record, the rest keeps playing for you, and only for you. **Space** pauses it and brings it back in the
right place, and the recording goes on either way. Wear headphones, or the song ends up in your recording.

Sounds you play from your soundboard while you record are kept too. Each one becomes a piece of its own, at the moment
you played it, so you can still move it, turn it down or take it out.

| To | Do this |
|---|---|
| Choose a part | Drag over the sound. Drag across several tracks to choose all of them |
| Choose whole pieces | Drag along their names, also down over other tracks. **Ctrl** or **Shift** adds more |
| Take the part out | **Del**. The rest moves together. **Shift+Del** leaves silence instead |
| Move a piece | Click its name, then drag it. It snaps to its neighbours, and overlapping a little blends the two |
| Make it shorter or longer | Drag its edges. Nothing you trim is lost |
| Fade in or out | Drag the white dots in its corners |
| Cut in two | **S**, at the cursor or around the chosen part |
| Change the volume over time | **V**, then click to add points and drag them |
| Cut, copy, paste, duplicate | **Ctrl+X**, **C**, **V**, **D**. Pasting takes files from other programs too |
| Undo and redo | **Ctrl+Z**, **Ctrl+Y** |
| Play and stop | **Space**. It plays from the beginning, or from where you put the line on the ruler. After a pause it goes on from there |
| Play only a part | Choose a part, or one or more pieces, and only that plays. The bar on the ruler shows it. Click next to the pieces to hear everything again |
| Repeat | **L**, also while it plays. It goes around what is chosen, or around everything |
| Zoom | Ctrl with the mouse wheel. **F** shows everything |
| Move around | The mouse wheel, dragging with the middle button, or the strip above the tracks |
| Make room | **P** hides and shows the panel on the right |
| Set the tempo | **T**, then press **T** in time with the music, or type it. Beats and bars appear, and pieces snap to them |

**Adjust** changes what is chosen, its track, or everything: volume, speed, pitch, any ready-made effect, any
voice, or a chain of your own. Below, **Clean up** has the repairs. When the noise is unusual, choose a moment
where only the noise is heard and press **This part is the noise**.

**Karaoke** takes the singer out of a song and leaves the music as it was. It takes the song apart like the DJ does, so it
needs the same download of about 35 MB the first time, and about a minute per song.

### DJ

Put songs one after the other and press **DJ** (or **D**). Everything here is made of normal pieces and lines, so you
can move and change it afterwards, and one **Ctrl+Z** takes it back.

| | |
|---|---|
| **Mix** | One song flows into the next, right on the beat. **Mix all** does a whole row. Try the ten styles, they replace each other. The round button where two songs meet does the same |
| **Drop** | Tension, a breath of silence, and it hits: at the cursor, or at one of the good places marked with a flag. The arrows move it by one bar |
| **Mashup** | Two to four songs become a new one, with the same choices as on the DJ page. It comes back as tracks |
| **Parts** | Takes a song apart into voice, drums, bass and music, each on its own track |

**V** shows the lines that a mix has drawn: volume, filter and bass.

**Save** puts the result back into the sound, and **Go back to the original** in its menu undoes that even weeks
later. The arrow next to it saves a new sound or a file on your computer. Projects are kept by themselves, and
the editor opens the last one.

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

The voices in **Autotune** follow your pitch, so exaggerate a little. The ones that sing by themselves start their
tune again after a pause, and the **Melody** effect in the lab chooses tune, key and tempo.

Mark a few as favourites, then set *Next favorite voice* in the hotkeys to flip through them mid-call.

## The voice lab

**Customize** opens the effects of a voice. They run in order, and you can drag them, switch them off
one by one, or add more. **Ready-made** adds a whole combination, the same ones that sounds can have. Double-click a slider to put it back. Everything you change is heard at
once.

Saving a changed preset keeps it under the same name, and **Back to the original** undoes it.
**Share as a file** writes a small `.yapvoice` that others can drop into their window.

## The mixer

Every source is a strip with two faders: the left one is what you hear, the right one is what others
hear in your microphone.

- **Your mic** can be turned up to four times, or muted. Mute has a hotkey in **Settings, Hotkeys**.
- **Your sounds** are the same two volumes as at the bottom of the window.
- **Your apps** (Windows) get their volume, a mute, and the device they play on. Send music to your
  speakers and keep the game in your headphones.
- **Above 100%**, up to five times as loud, for the friend whose mic is too quiet. Windows does not allow it,
  so Yapdeck plays the app in its place, and it reaches you about 50 ms later.
- **The wand** opens the effects of an app. At the top are pitch, speed, size, echo and the other quick controls.
  Below them, choose a voice, a ready-made look, or **build your own** from all 33 effects and turn every knob
  while it plays. **Save as a voice** keeps what you made. Others hear the effects too if you share the app.
- **Speed on a live app** cannot run ahead of the app or fall behind forever, so Yapdeck skips or repeats short
  pieces that sound alike. That is good for music. For a song that is really slower or faster, use the editor.
- **Let others hear it** adds an app to your microphone, such as your music or a video. It keeps
  playing for you as before, and turning it down for yourself does not turn it down for others.

Do not share the app you are talking in, or people will hear themselves. Sharing an app always ends
when Yapdeck closes, and so do effects and volumes above 100%. Some apps with protected audio stay silent for others.

## DJ

Two or four decks, a mixer, and an app that already knows every song. **Easy** shows what you need to have fun,
**Full** shows everything, and nothing stops when you switch between them. **2** and **4** at the top choose how many decks
there are.

**Bring songs** with **Add**: files, folders, your longer sounds, or anything you find online. Yapdeck listens
to each one once and learns its tempo, beats, key and parts. Your files stay where they are. In the online search, click
a cover to listen first, only in your headphones.

- **MIX** goes over to the next deck, on the beat. It picks a way that fits the two songs, or the one you
  choose next to it: eight epic ones and nine classics. Press it again to begin right away. With four decks, the small
  letters choose where it goes.
- **Live mashup** plays all decks at once. Every few bars, others give the voice, the drums, the bass and the music.
  It sounds best with songs that are split.
- **Mix by itself** plays your queue and mixes every song into the next. *Best parts* plays only the best of
  each, *Never stop* goes on with songs that fit.
- **The two sliders on each deck** are the volume and the speed of that song alone. They are always there, whatever
  drawer is open. The button next to each one silences the song, or gives it back its own speed. The middle of the volume
  is 100%, and the right end is 500%. A double click goes back to 100%.
- **Fits** in the list tells you which songs go well with the one that is playing.
- **DROP**: hold it to build up tension, let go, and the best part hits. The button next to it chooses the
  kind, and there are twelve: a riser, a snare roll, a stutter, only the voice, a tape that stops, two hits, under water,
  lost in an echo, a rewind, chopped up, a heartbeat, and a siren.
- **Effects, looks, pitch and tricks** are in the drawers of each deck. A look is a ready-made sound, such as
  Nightcore. *More effects* opens all of them. *Reverse* plays backwards and *Scratch* scratches to the beat, both for
  as long as you hold them, and then the song goes on in time.
- **Listen to any song of the list** with the play button in front of it, only in your headphones. It begins with the best
  part, and the bar next to it takes you anywhere else.
- **Hide the songs** with the arrow at the right of the list when you want to see only the decks. The bar at the bottom
  brings them back.
- **Right click on a song**, or **...**, to trim it, change its speed and pitch, put effects on it, rename it, correct its
  tempo, open it in the editor or delete it. Deleting removes everything Yapdeck has downloaded of it. Files of your
  own always stay.
- **Turn the record** to scratch, or click the wave to jump. Jumps stay on the beat unless you switch that off.
- **Split a song** into voice, drums, bass and music. Switch off any of them, double-click one to hear only that, and
  use the slider below each to turn it up to 500%. This needs one download of about 35 MB, and then about a minute per
  song. It happens on your computer.
- **Your sounds** are there as pads and wait for the next beat.
- **Correct the beat** in the menu of a deck, if Yapdeck got it wrong. It is remembered.
- **Play to others** sends the mix through your microphone. It is off until you press it.
- **Record** keeps the mix. Save it as MP3 or WAV, or add it to your sounds.

The keyboard is a controller: hold Alt to see which key does what. A and L play, Space mixes, B is DROP.

**Auto Mashup** makes a new song out of two to four. Put them in, pick one of the eight kinds, and press the button. *More
options* decides whose voices are heard, who gives the beat, the length, the energy, the drops, the effects, and how wild
it gets. *How they blend* says how often something changes hands between the songs: all the time, in longer turns, or part by
part, where each song has a stretch of its own. You see how long it takes, and can do something else meanwhile. *Another
version* tries again, with another structure, other drops and tricks, and another ending. Save the result, add
it to your sounds or songs, or open it in the editor to change anything about it. One that you do not keep is gone when you
make the next one, start over, or close Yapdeck.

## Portable version

**Windows.** Unpack `Yapdeck_<version>_x64-portable.zip` and open `yapdeck.exe`. As long as a file called
`portable.txt` or a folder called `data` is next to the program, everything is kept in `data`: sounds,
voices, settings and downloads. Some things are different from the installed version:

- It tells you about new versions, but you copy the new files over the old ones yourself. `data` stays.
- Double-clicking a shared collection does not open it. Drop the file on the window instead.
- *Start with the computer* works. If you move the folder, open Yapdeck once by hand.
- Connecting your microphone asks for permission and installs the component in Windows, as always.
  Disconnect it in the settings before you delete the folder.
- It needs WebView2, which is part of Windows 11 and of nearly every Windows 10. If it is missing,
  Yapdeck says so.

An installed and a portable Yapdeck do not share anything and can run side by side.

**Linux.** The `.AppImage` runs without being installed and keeps its data in your home folder. To have it
all in one place, create a folder with the name of the file plus `.home` next to it, for example
`Yapdeck.AppImage.home`.

**macOS.** The app can be opened from any folder. Its data is always in your library folder.

## Command line

A second launch passes its request to the running app:

```sh
yapdeck --play "Air horn"
yapdeck --stop
yapdeck --queue "Bonk"
yapdeck --collection "Party"
yapdeck --pause
yapdeck --next
yapdeck --previous
yapdeck --voice helium
yapdeck --voice off
yapdeck Memes.yappack
```
