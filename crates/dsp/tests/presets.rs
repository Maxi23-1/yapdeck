//! Checks on the built-in voices and clip presets.

mod common;

use std::collections::{HashMap, HashSet};

use common::{loudness, speech};
use yapdeck_dsp::{
    catalog, clip_presets, voice_presets, Chain, ClipEdit, EffectConfig, VoicePreset,
};

const CATEGORIES: [&str; 12] = [
    "Funny",
    "Dark",
    "Robots",
    "Creatures",
    "Devices",
    "Places",
    "Musical",
    "Everyday",
    "Studio",
    "Weird",
    "Autotune",
    "Effects",
];
const BODIES: &str = "blob round square tall wide spiky ghost bot drop cloud bean hex";
const EYES: &str = "dot big sleepy angry cyclops visor wink spiral star cross three tired";
const MOUTHS: &str = "smile fangs flat zigzag open grill tongue beak small teeth";
const TOPS: &str = "none horns antenna halo headset tophat crown ears mohawk leaf cap bolt";

fn check_chain(owner: &str, chain: &[EffectConfig]) {
    for effect in chain {
        let spec = catalog().iter().find(|spec| spec.kind == effect.kind);
        let spec = spec.unwrap_or_else(|| panic!("{owner}: unknown effect {}", effect.kind));
        for (id, &value) in &effect.params {
            let name = format!("{owner}: {}.{id}", effect.kind);
            let param = spec.params.iter().find(|p| p.id == id);
            let param = param.unwrap_or_else(|| panic!("{name} does not exist"));
            assert!((param.min..=param.max).contains(&value), "{name} = {value} is out of range");
            assert!(param.choices.is_empty() || value.fract() == 0.0, "{name} is not a choice");
        }
    }
}

fn relative_luminance(color: &str) -> f32 {
    let channel = |at: usize| {
        let c = f32::from(u8::from_str_radix(&color[at..at + 2], 16).unwrap()) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * channel(1) + 0.7152 * channel(3) + 0.0722 * channel(5)
}

#[test]
fn voices_are_well_formed() {
    let voices = voice_presets();
    assert!(voices.len() > 110);
    assert_eq!(voices[0].id, "clean");
    assert!(voices[0].chain.is_empty());

    let (mut ids, mut names, mut looks) = (HashSet::new(), HashSet::new(), HashSet::new());
    let mut per_category = HashMap::new();
    for voice in voices {
        let id = &voice.id;
        assert!(ids.insert(id), "{id} is listed twice");
        assert!(names.insert(&voice.name), "{} is used twice", voice.name);
        assert!(id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
        assert!(CATEGORIES.contains(&voice.category.as_str()), "{id}: {}", voice.category);
        *per_category.entry(&voice.category).or_insert(0) += 1;
        assert!((10..=80).contains(&voice.about.chars().count()), "{id}: length of about");
        assert!(voice.color.len() == 7 && voice.color.starts_with('#'), "{id}: {}", voice.color);
        let contrast = (relative_luminance(&voice.color) + 0.05) / 0.06;
        assert!(contrast > 6.0, "{id}: dark text on {} has contrast {contrast}", voice.color);
        let look = &voice.look;
        for (value, allowed) in
            [(&look.body, BODIES), (&look.eyes, EYES), (&look.mouth, MOUTHS), (&look.top, TOPS)]
        {
            assert!(allowed.split(' ').any(|a| a == value), "{id}: unknown look {value}");
        }
        assert!(
            looks.insert((&look.body, &look.eyes, &look.mouth, &look.top)),
            "{id} looks like another voice"
        );
        check_chain(id, &voice.chain);
    }
    for category in CATEGORIES {
        let count = per_category.get(&category.to_string()).copied().unwrap_or(0);
        assert!(count >= 8, "{category} only has {count} voices");
    }
    for pair in voices.windows(2) {
        assert_ne!(pair[0].look.body, pair[1].look.body, "{} and {}", pair[0].id, pair[1].id);
    }
}

#[test]
fn voices_are_as_loud_as_clean_speech() {
    let rate = 48_000.0;
    let input = speech(rate, 6.0);
    let reference = loudness(&input, rate);
    let change = |voice: &VoicePreset| {
        let mut audio = input.clone();
        Chain::new(rate, &voice.chain).process(&mut audio);
        let change = loudness(&audio, rate) - reference;
        println!("loudness {} {change:+.1}", voice.id);
        change
    };
    // All of them at once, so that they can be put right in one go.
    let wrong: Vec<String> = voice_presets()
        .iter()
        .map(|voice| (voice, change(voice)))
        .filter(|(_, change)| change.abs() >= 3.5)
        .map(|(voice, change)| format!("{}: {change:+.1}", voice.id))
        .collect();
    assert!(wrong.is_empty(), "dB from clean speech: {wrong:?}");
}

#[test]
fn voices_run_at_any_rate_and_block_size() {
    for (rate, block) in [(44_100.0, 441), (48_000.0, 77), (96_000.0, 1024)] {
        let input = speech(rate, 1.0);
        for voice in voice_presets() {
            let mut audio = input.clone();
            let mut chain = Chain::new(rate, &voice.chain);
            audio.chunks_mut(block).for_each(|chunk| chain.process(chunk));
            assert!(
                audio.iter().all(|x| x.is_finite() && x.abs() <= 1.0),
                "{} at {rate}",
                voice.id
            );
            let latency = chain.latency() as f32 / rate;
            assert!(latency < 0.075, "{} adds {latency} s", voice.id);
        }
    }
}

#[test]
fn voices_without_atmosphere_are_silent_in_silence() {
    let quiet = |voice: &&VoicePreset| voice.chain.iter().all(|e| e.kind != "ambience");
    for voice in voice_presets().iter().filter(quiet) {
        let mut audio = vec![0.0; 24_000];
        Chain::new(48_000.0, &voice.chain).process(&mut audio);
        assert!(audio.iter().all(|x| x.abs() < 1e-5), "{}", voice.id);
    }
}

#[test]
fn clip_presets_are_well_formed() {
    let presets = clip_presets();
    assert!(presets.len() >= 33);
    let mut ids = HashSet::new();
    for preset in presets {
        assert!(ids.insert(&preset.id), "{} is listed twice", preset.id);
        assert!(!preset.about.is_empty() && !preset.edit.is_noop(), "{}", preset.id);
        assert!((0.25..=4.0).contains(&preset.edit.speed), "{}", preset.id);
        assert!((-24.0..=24.0).contains(&preset.edit.pitch), "{}", preset.id);
        check_chain(&preset.id, &preset.edit.effects);
    }
}

#[test]
fn presets_survive_a_round_trip() {
    let json = serde_json::to_string(voice_presets()).unwrap();
    let back: Vec<VoicePreset> = serde_json::from_str(&json).unwrap();
    assert!(back.iter().zip(voice_presets()).all(|(a, b)| a.id == b.id && a.chain == b.chain));

    let edit = ClipEdit {
        end: Some(3.5),
        speed: 1.25,
        effects: voice_presets()[1].chain.clone(),
        ..ClipEdit::default()
    };
    let json = serde_json::to_string(&edit).unwrap();
    assert_eq!(serde_json::from_str::<ClipEdit>(&json).unwrap(), edit);

    let short: ClipEdit = serde_json::from_str("{}").unwrap();
    assert_eq!(short, ClipEdit::default());
    assert!(short.is_noop() && short.speed == 1.0);
    let effect: EffectConfig = serde_json::from_str(r#"{ "kind": "pitch" }"#).unwrap();
    assert!(effect.enabled && effect.params.is_empty());
    serde_json::to_string(catalog()).unwrap();
}
