# Stream Deck plugin

Puts your sounds and voices on an Elgato Stream Deck. Needs Stream Deck 6.6 or newer on Windows or
macOS.

## Install

1. Download `com.yapdeck.soundboard.streamDeckPlugin` from the
   [release of version 0.4.0](https://github.com/Maxi23-1/yapdeck/releases/tag/v0.4.0) and open it. Stream Deck asks whether to
   install it.
2. In Yapdeck, open **Settings, Phone and Stream Deck**, switch on **Allow phones and Stream Deck** and
   copy the link. It looks like `http://192.168.1.20:5252/?key=...`
3. In the Stream Deck app, drag **Play Sound** from the Yapdeck group onto a key.
4. Paste the link into **Link** below the keys and press **Connect**. You do this once, for all keys.

The dot turns green when it is connected. The Stream Deck may also be on another computer in the same
network.

## Actions

| Action | What it does |
|---|---|
| Play Sound | Plays one sound, or a random one from a collection. The key shows its name, picture and color, and fills up while it plays. If the sound is set to play while held, hold the key |
| Stop All | Stops everything. Shows the time left while something plays |
| Voice | Switches to a voice. A white frame marks the active one. Press again for your own voice |
| Voice Effects | Turns the current voice on or off |
| Hear Myself | Lets you hear your own changed voice. Use headphones |
| Volume | On a key, louder or quieter by the step you choose. On a dial of the Stream Deck +, turn to change and press to mute |

**Volume** has two sides: **For me** is what you hear in your headphones, **For others** is what goes into
your microphone.

In a multi action, **Voice** always switches to its voice, and you choose whether **Voice Effects** and
**Hear Myself** turn on or off.

## If something is wrong

- **Keys are dark.** Yapdeck is not running, or phones and Stream Deck are switched off in its settings.
  The keys come back by themselves.
- **Connect again.** Someone pressed **Disconnect all devices** in Yapdeck. Copy the new link, select any
  Yapdeck key and paste it.
- **A yellow triangle flashes.** The key has nothing to play yet, or Yapdeck did not accept the command.
- **Sound is gone.** The sound was deleted in Yapdeck. Pick another one.

## Build it yourself

With [Bun](https://bun.sh) installed, in `integrations/stream-deck`:

```
bun install
bun run validate
bun run pack
```

The plugin ends up in `dist`.
