# Troubleshooting

## Others do not hear my sounds

1. Look at the bottom of the window. It says whether your microphone is connected and in use.
2. Check that the program you talk in uses the **same microphone** you chose in Yapdeck.
3. If it says that a program leaves Yapdeck out, press **Fix it** and follow the steps.
   In Discord, choose the *Custom* input profile, turn off *Bypass System Audio Input Processing* and set
   *Noise Suppression* to *None*. Also check that input sensitivity is not cutting short sounds.
4. If you use push to talk, sounds only go through while the key is down. See
   [Push to talk](GUIDE.md#push-to-talk).
5. On Windows, press **Test** in **Settings, Audio and mic**. It tells whether your sounds get through,
   and fixes the connection if they do not. A driver update can remove it.
   If Soundpad is installed on the same microphone, it may hold the best place there. Remove it from that
   microphone, and then press **Others can't hear you?** and **Fix it**.
6. If your microphone takes no direct connection at all, choose **A virtual mic** in the same place.

## Others hear my music late or choppy

Most often the program you talk in does it: its noise suppression takes music for noise and cuts holes in it, and its
automatic sensitivity opens too late. In Discord, open **Voice & Video**, choose the *Custom* input profile, set *Noise
Suppression* to *None*, and turn off *Echo Cancellation* and the automatic input sensitivity. To find out whether it is the
program, record your microphone with any other one and listen to that.

## An app is silent, or almost

If the computer lost power while an app was above 100% or had an effect in the mixer, Windows may
remember it turned down. Start Yapdeck, and it puts the volume back as soon as the app plays something. You
can also raise it yourself in the volume mixer of Windows.

## Others hear my sounds twice

Your headphones are leaking into your microphone, or a program is sharing your computer's audio as
well. Use *Only others* on that sound to find out which.

## My voice sounds delayed when I hear myself

Hearing yourself always lags a little, because the sound goes in and back out of the computer. What
others hear has less delay. Bluetooth headphones add a lot of their own.

## My voice crackles with effects on

Close programs that use a lot of CPU, and try a voice with fewer effects. If it keeps happening,
report it with the name of your microphone.

## My voice sounds muffled or gets cut

Noise suppression has to guess what is voice. In **Settings, Audio and mic**, lower **Noise to remove**, turn
off **Silence when I'm not talking**, or try another filter. Check that Discord is not suppressing noise as
well.

## Splitting a song does not work, or takes very long

It works without a graphics card too. Then a song takes one to five minutes, depending on the processor. If Yapdeck does
not get along with your graphics card, it changes to the processor by itself and tries the card again a day later. The
reason is in `tools/stems/1/graphics.txt` in the data folder, which **Settings, General, Open folder** shows. Please
report it together with the name of your graphics card. It also needs about 1.5 GB of free memory.

## YouTube says it is blocked

YouTube sometimes refuses downloads from an address for a while. Wait a few minutes, or use another
source. Settings keep yt-dlp up to date by themselves, which fixes most other failures.

## A hotkey does nothing in one game

The game probably runs as administrator. Run Yapdeck as administrator too.

## Linux: the window is blank

This is a known problem between WebKitGTK and NVIDIA drivers. Start Yapdeck with
`WEBKIT_DISABLE_DMABUF_RENDERER=1 yapdeck`.

## Remove everything

Uninstall Yapdeck the usual way. On Windows that also disconnects the microphone and restores its
settings. Your sounds stay in the data folder, which **Settings, General, Open folder** shows, until
you delete it.
