# Contributing

Bug reports, translations, voice presets, fixes and ideas are all welcome.

## Report a problem

Use the [issue forms](https://github.com/Maxi23-1/yapdeck/issues/new/choose). For anything about
audio, the system version and the names of your microphone and headphones help the most.

## Translate

Every language is one file in [`ui/src/i18n`](ui/src/i18n). Open the one you know, fix what sounds
off and send a pull request. Keep words in braces such as `{count}` exactly as they are. Words with
`_one` and `_other` endings are plurals: add `_few` or `_many` if your language needs them.

For a new language, copy `en.json`, translate it and add its name to `LANGUAGES` in
[`ui/src/lib/i18n.svelte.ts`](ui/src/lib/i18n.svelte.ts).

## Add a voice

Voices live in [`crates/dsp/presets/voices.json`](crates/dsp/presets/voices.json). The easiest way is
to build one in the voice lab, export it and copy its contents. Use an original name: no characters,
brands or real people. The tests check that it is neither silent, nor deafening, nor too heavy.

## Work on the code

[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md) explains what lives where, and the
[README](README.md#build-it-yourself) how to build. Before you send a pull request:

```sh
cargo fmt --all
cargo clippy --workspace --all-targets
cargo test --workspace
cd ui && bun run check
```

Three rules matter more than style:

1. Nothing on an audio thread allocates, locks, logs or panics.
2. Nothing runs while the app is idle. If you need a timer, stop it when it has nothing to do.
3. The Windows microphone component stays tiny. A crash there silences the whole computer.

To work on the interface alone, `bun run dev` in `ui` opens it in a browser with made-up data. Add
`?welcome`, `?theme=light` or `?lang=es` to the address to see those versions.

To see how long the app takes to open, start it with `YAPDECK_TIMING=1`. It prints every step to the
terminal, with the milliseconds since the program was started. `YAPDECK_DATA_DIR` makes it use another data
folder, so that your own sounds stay out of your experiments.

By contributing you agree that your work is published under the GPL-3.0-or-later license.
