//! What each noise filter does to noise, to a voice and to time.

use yapdeck_engine::{NoiseFilter, NoiseMode, NoiseSettings};

#[rustfmt::skip]
#[path = "../../dsp/tests/common/mod.rs"]
mod common;
use common::{db, rms, speech, Random};

/// The strong filter is a library that `cargo build -p yapdeck-strong` makes. Its place comes in
/// `YAPDECK_STRONG`, and without it the other two are tested.
fn modes() -> Vec<NoiseMode> {
    let mut modes = vec![NoiseMode::Light, NoiseMode::Balanced];
    if let Some(library) = std::env::var_os("YAPDECK_STRONG") {
        yapdeck_engine::set_strong_filter(library.into());
        modes.push(NoiseMode::Strong);
    }
    modes
}

fn settings(mode: NoiseMode) -> NoiseSettings {
    NoiseSettings {
        mode: Some(mode),
        strength: 1.0,
        quiet_pauses: false,
    }
}

fn run(input: &[f32], rate: u32, settings: NoiseSettings, block: usize) -> Vec<f32> {
    let mut filter = NoiseFilter::new(settings.mode.unwrap()).unwrap();
    filter.set_rate(rate);
    let mut out = input.to_vec();
    for block in out.chunks_mut(block) {
        filter.process(block, &settings);
    }
    out
}

/// A fan with some hiss.
fn fan(count: usize) -> Vec<f32> {
    let mut random = Random(99);
    let mut low = 0.0;
    (0..count)
        .map(|_| {
            low += (0.2 * random.white() - low) * 0.03;
            low + 0.003 * random.white()
        })
        .collect()
}

#[test]
fn removes_noise() {
    let noise = fan(48_000 * 4);
    let reduction = |settings| {
        let out = run(&noise, 48_000, settings, 480);
        db(rms(&out[96_000..])) - db(rms(&noise[96_000..]))
    };
    for (mode, enough) in modes().into_iter().zip([-12.0, -15.0, -25.0]) {
        let full = reduction(settings(mode));
        assert!(full < enough, "{mode:?}: only {full:.1} dB");
        let half = reduction(NoiseSettings {
            strength: 0.1,
            ..settings(mode)
        });
        assert!(
            (-13.0..-3.0).contains(&half),
            "{mode:?}: {half:.1} dB at 10%"
        );
        let silent = reduction(NoiseSettings {
            quiet_pauses: true,
            ..settings(mode)
        });
        assert!(silent < -60.0, "{mode:?}: {silent:.1} dB in pauses");
    }
}

#[test]
fn keeps_the_voice() {
    for (rate, quiet_pauses) in [(48_000, true), (44_100, false), (16_000, false)] {
        let voice = speech(rate as f32, 3.0);
        for mode in modes() {
            let settings = NoiseSettings {
                quiet_pauses,
                ..settings(mode)
            };
            let out = run(&voice, rate, settings, 441);
            let half = voice.len() / 2;
            let change = db(rms(&out[half..])) - db(rms(&voice[half..]));
            // These vowels are steadier than any real one, and steady is what the light filter
            // takes for noise.
            let most = if mode == NoiseMode::Light { 6.0 } else { 4.0 };
            assert!(change.abs() < most, "{mode:?} at {rate} Hz: {change:.1} dB");
        }
    }
}

#[test]
fn says_how_long_it_takes() {
    for rate in [48_000, 44_100] {
        let voice = speech(rate as f32, 3.0);
        for mode in modes() {
            let filter = {
                let mut filter = NoiseFilter::new(mode).unwrap();
                filter.set_rate(rate);
                filter
            };
            let out = run(&voice, rate, settings(mode), 480);
            let from = rate as usize;
            let likeness = |lag: usize| -> f32 {
                let now = &out[from + lag..from + lag + rate as usize];
                now.iter().zip(&voice[from..]).map(|(a, b)| a * b).sum()
            };
            let lag = (0..rate as usize / 10)
                .max_by(|a, b| likeness(*a).total_cmp(&likeness(*b)))
                .unwrap();
            let error = lag.abs_diff(filter.latency()) as f32 / rate as f32;
            assert!(
                error < 0.002,
                "{mode:?} at {rate} Hz: {lag} samples, not {}",
                filter.latency()
            );
        }
    }
}

#[test]
fn does_not_depend_on_the_block_size() {
    let mut input = speech(44_100.0, 1.0);
    for (x, noise) in input.iter_mut().zip(fan(44_100)) {
        *x += noise;
    }
    for mode in modes() {
        let one = run(&input, 44_100, settings(mode), 7);
        let other = run(&input, 44_100, settings(mode), 1024);
        assert!(one.iter().zip(&other).all(|(a, b)| (a - b).abs() < 1e-4));
    }
}

#[test]
fn survives_silence_and_garbage() {
    let mut input = vec![0.0; 48_000];
    input.extend([f32::NAN, f32::INFINITY, 9.0, -9.0]);
    input.extend(vec![0.0; 48_000]);
    for mode in modes() {
        let out = run(&input, 48_000, settings(mode), 480);
        assert!(out.iter().all(|x| x.is_finite() && x.abs() <= 10.0));
        assert!(rms(&out[90_000..]) < 1e-4);
    }
}

#[test]
fn a_library_that_is_not_one_is_refused() {
    let file = std::env::temp_dir().join(format!("yapdeck-not-a-filter-{}", std::process::id()));
    std::fs::write(&file, "nothing").unwrap();
    assert!(yapdeck_engine::check_strong_filter(&file).is_err());
    std::fs::remove_file(file).unwrap();
}
