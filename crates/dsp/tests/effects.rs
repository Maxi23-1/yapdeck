//! Promises every effect makes: real-time safety, bounded output, smooth controls.

mod common;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::f32::consts::TAU;

use common::{db, rms, speech, Random};
use yapdeck_dsp::{catalog, Chain, EffectConfig, EffectSpec, ParamSpec};

/// Counts allocations of the current thread.
struct CountingAllocator;

thread_local! {
    static ALLOCATIONS: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: forwards everything to the system allocator.
unsafe impl GlobalAlloc for CountingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        // SAFETY: same contract as ours.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        ALLOCATIONS.with(|count| count.set(count.get() + 1));
        // SAFETY: same contract as ours.
        unsafe { System.dealloc(pointer, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: CountingAllocator = CountingAllocator;

const RATES: [f32; 3] = [44_100.0, 48_000.0, 96_000.0];
const BLOCKS: [usize; 5] = [1, 31, 480, 1000, 4096];

fn config(spec: &EffectSpec, value: impl Fn(&ParamSpec) -> f32) -> EffectConfig {
    let params = spec.params.iter().map(|p| (p.id.to_string(), value(p))).collect();
    EffectConfig { kind: spec.kind.to_string(), enabled: true, params }
}

fn defaults(spec: &EffectSpec) -> EffectConfig {
    config(spec, |p| p.default)
}

/// Defaults, both ends of every range, every choice and some random settings.
fn settings(spec: &EffectSpec) -> Vec<EffectConfig> {
    let mut all = vec![defaults(spec), config(spec, |p| p.min), config(spec, |p| p.max)];
    for param in spec.params.iter().filter(|p| !p.choices.is_empty()) {
        for choice in 0..param.choices.len() {
            all.push(config(spec, |p| if p.id == param.id { choice as f32 } else { p.default }));
        }
    }
    for seed in 1..6 {
        let mut random = Random(seed * 7919);
        let values: Vec<f32> = spec
            .params
            .iter()
            .map(|p| {
                let t = 0.5 + 0.5 * random.white();
                let value = p.min + (p.max - p.min) * t;
                if p.choices.is_empty() {
                    value
                } else {
                    value.round()
                }
            })
            .collect();
        let index = |id: &str| spec.params.iter().position(|p| p.id == id).unwrap();
        all.push(config(spec, |p| values[index(p.id)]));
    }
    all
}

fn run(chain: &mut Chain, audio: &mut [f32], block: usize) {
    audio.chunks_mut(block).for_each(|chunk| chain.process(chunk));
}

fn sine(rate: f32, seconds: f32) -> Vec<f32> {
    (0..(rate * seconds) as usize).map(|i| 0.2 * (TAU * 220.0 * i as f32 / rate).sin()).collect()
}

fn sharpest_corner(audio: &[f32]) -> f32 {
    audio.windows(3).map(|w| (w[2] - 2.0 * w[1] + w[0]).abs()).fold(0.0, f32::max)
}

#[test]
fn catalogue_is_consistent() {
    let groups = ["Pitch", "Tone", "Space", "Movement", "Dirt", "Voice", "Dynamics", "Atmosphere"];
    let mut kinds = std::collections::HashSet::new();
    for spec in catalog() {
        assert!(kinds.insert(spec.kind), "{} is listed twice", spec.kind);
        assert!(groups.contains(&spec.group), "{}: unknown group {}", spec.kind, spec.group);
        assert!(spec.about.ends_with('.'), "{}: about is not a sentence", spec.kind);
        let mut ids = std::collections::HashSet::new();
        for p in spec.params {
            let name = format!("{}.{}", spec.kind, p.id);
            assert!(ids.insert(p.id), "{name} is listed twice");
            assert!(p.min < p.max && (p.min..=p.max).contains(&p.default), "{name}: bad range");
            assert!(p.step > 0.0, "{name}: bad step");
            if p.scale == yapdeck_dsp::Scale::Log {
                assert!(p.min > 0.0, "{name}: a log scale cannot reach zero");
            }
            if !p.choices.is_empty() {
                assert_eq!((p.min, p.max), (0.0, p.choices.len() as f32 - 1.0), "{name}");
            }
        }
    }
    assert!((25..=35).contains(&catalog().len()));
}

#[test]
fn output_is_finite_and_bounded_at_any_rate_and_block_size() {
    std::thread::scope(|scope| {
        for rate in RATES {
            scope.spawn(move || {
                let input = speech(rate, 0.8);
                for spec in catalog() {
                    for (i, config) in settings(spec).iter().enumerate() {
                        let mut audio = input.clone();
                        let mut chain = Chain::new(rate, std::slice::from_ref(config));
                        run(&mut chain, &mut audio, BLOCKS[i % BLOCKS.len()]);
                        for x in &audio {
                            assert!(x.is_finite() && x.abs() <= 1.0, "{config:?} at {rate}: {x}");
                        }
                    }
                }
            });
        }
    });
}

#[test]
fn block_size_does_not_change_the_sound() {
    let input = speech(48_000.0, 0.7);
    for spec in catalog() {
        let config = [defaults(spec)];
        let render = |block: usize| {
            let mut audio = input.clone();
            run(&mut Chain::new(48_000.0, &config), &mut audio, block);
            audio
        };
        let reference = render(480);
        for block in [1, 7, 1024] {
            let output = render(block);
            let difference =
                output.iter().zip(&reference).fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
            assert!(difference < 1e-2, "{}, blocks of {block}: {difference}", spec.kind);
        }
    }
}

#[test]
fn survives_garbage_input() {
    for spec in catalog() {
        let mut chain = Chain::new(48_000.0, &[defaults(spec)]);
        let mut garbage: Vec<f32> =
            [f32::NAN, f32::INFINITY, f32::NEG_INFINITY, 1e30, -1e30, 1e-42]
                .into_iter()
                .cycle()
                .take(4800)
                .collect();
        chain.process(&mut garbage);
        assert!(garbage.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{}", spec.kind);
        for value in [f32::NAN, f32::INFINITY, -1e30] {
            spec.params.iter().for_each(|p| chain.set_param(0, p.id, value));
        }
        chain.set_param(0, "no such parameter", 1.0);
        chain.set_param(9, "pitch", 1.0);
        chain.set_enabled(9, true);
        let mut audio = speech(48_000.0, 0.5);
        chain.process(&mut audio);
        assert!(audio.iter().all(|x| x.is_finite() && x.abs() <= 1.0), "{}", spec.kind);
    }
}

#[test]
fn processing_never_allocates() {
    for rate in RATES {
        let input = speech(rate, 0.6);
        for spec in catalog() {
            for config in settings(spec) {
                let mut audio = input.clone();
                let mut chain = Chain::new(rate, std::slice::from_ref(&config));
                let before = ALLOCATIONS.with(Cell::get);
                for (i, block) in audio.chunks_mut(480).enumerate() {
                    if i == 20 {
                        spec.params.iter().for_each(|p| chain.set_param(0, p.id, p.max));
                    }
                    if i == 30 || i == 40 {
                        chain.set_enabled(0, i == 40);
                    }
                    chain.process(block);
                }
                let allocations = ALLOCATIONS.with(Cell::get) - before;
                assert_eq!(allocations, 0, "{config:?} at {rate}");
            }
        }
    }
}

#[test]
fn a_prepared_thread_never_allocates() {
    let config = defaults(catalog().iter().find(|spec| spec.kind == "denoise").unwrap());
    let mut chain = Chain::new(48_000.0, &[config]);
    let allocations = std::thread::spawn(move || {
        yapdeck_dsp::prepare_thread();
        let mut audio = vec![0.1; 4800];
        let before = ALLOCATIONS.with(Cell::get);
        chain.process(&mut audio);
        ALLOCATIONS.with(Cell::get) - before
    });
    assert_eq!(allocations.join().unwrap(), 0);
}

#[test]
fn silence_stays_silent() {
    for rate in RATES {
        for spec in catalog().iter().filter(|spec| spec.kind != "ambience") {
            for config in settings(spec) {
                let mut audio = vec![0.0; (0.5 * rate) as usize];
                Chain::new(rate, std::slice::from_ref(&config)).process(&mut audio);
                let peak = audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                assert!(peak < 1e-5, "{config:?} at {rate}: {peak}");
            }
        }
    }
}

#[test]
fn moving_a_control_does_not_click() {
    let rate = 48_000.0;
    let input = sine(rate, 1.0);
    let half = input.len() / 2;
    let mut failures = Vec::new();
    for spec in catalog() {
        for param in spec.params {
            // Compare a jump between two settings with what each of them does on its own.
            let (from, to) = (param.min + 0.25 * (param.max - param.min), param.max);
            let with = |value: f32| {
                let config = config(spec, |p| if p.id == param.id { value } else { p.default });
                let mut chain = Chain::new(rate, &[config]);
                let mut audio = input.clone();
                chain.process(&mut audio);
                sharpest_corner(&audio[4800..])
            };
            let config = config(spec, |p| if p.id == param.id { from } else { p.default });
            let mut chain = Chain::new(rate, &[config]);
            let mut audio = input.clone();
            chain.process(&mut audio[..half]);
            chain.set_param(0, param.id, to);
            chain.process(&mut audio[half..]);
            let (jump, steady) = (sharpest_corner(&audio[4800..]), with(from).max(with(to)));
            if jump > 1.6 * steady + 0.012 {
                failures.push(format!("{}.{}: {jump} vs {steady}", spec.kind, param.id));
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn switching_an_effect_does_not_click() {
    let rate = 48_000.0;
    let input = sine(rate, 1.5);
    let mut failures = Vec::new();
    for spec in catalog() {
        let config = [defaults(spec)];
        let mut steady = input.clone();
        Chain::new(rate, &config).process(&mut steady);
        let mut switched = input.clone();
        let mut chain = Chain::new(rate, &config);
        for (i, block) in switched.chunks_mut(4801).enumerate() {
            chain.set_enabled(0, i % 2 == 0);
            chain.process(block);
        }
        let (jump, normal) = (sharpest_corner(&switched[4800..]), sharpest_corner(&steady[4800..]));
        if jump > 1.6 * normal + 0.012 {
            failures.push(format!("{}: {jump} vs {normal}", spec.kind));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn a_disabled_effect_is_transparent_and_adds_no_latency() {
    let input = speech(48_000.0, 0.5);
    for spec in catalog() {
        let mut chain = Chain::new(48_000.0, &[EffectConfig { enabled: false, ..defaults(spec) }]);
        assert_eq!(chain.latency(), 0, "{}", spec.kind);
        let mut audio = input.clone();
        chain.process(&mut audio);
        assert!(audio == input, "{} changes the sound while off", spec.kind);
    }
}

#[test]
fn unknown_effects_are_skipped() {
    let config =
        EffectConfig { kind: "from the future".into(), enabled: true, params: Default::default() };
    let input = speech(48_000.0, 0.3);
    let mut audio = input.clone();
    Chain::new(48_000.0, &[config]).process(&mut audio);
    assert!(audio == input);
}

#[test]
fn reported_latency_matches_the_sound() {
    let input = speech(48_000.0, 1.5);
    for kind in ["denoise", "pitch", "harmonizer", "octaver", "distortion"] {
        for rate in RATES {
            let spec = catalog().iter().find(|spec| spec.kind == kind).unwrap();
            let config = config(spec, |p| match p.id {
                "strength" => 0.0,
                "wet" | "down" | "drive" => p.min,
                "tone" => p.max,
                _ => p.default,
            });
            let input = if rate == 48_000.0 { input.clone() } else { speech(rate, 1.0) };
            let mut audio = input.clone();
            let mut chain = Chain::new(rate, &[config]);
            chain.process(&mut audio);
            let latency = chain.latency();
            let error: Vec<f32> = input.iter().zip(&audio[latency..]).map(|(x, y)| x - y).collect();
            let residue = db(rms(&error)) - db(rms(&input));
            assert!(residue < -18.0, "{kind} at {rate}: residue {residue} dB");
        }
    }
}
