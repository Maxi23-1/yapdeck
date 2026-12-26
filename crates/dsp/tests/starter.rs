mod common;

use common::loudness;
use yapdeck_dsp::starter_sounds;

#[test]
fn starter_sounds_are_polished() {
    let mut ids = std::collections::HashSet::new();
    for sound in starter_sounds() {
        assert!(ids.insert(sound.id), "{} is listed twice", sound.id);
        for rate in [44_100.0, 48_000.0] {
            let audio = (sound.render)(rate);
            let seconds = audio.len() as f32 / rate;
            assert!((0.3..=4.01).contains(&seconds), "{}: {seconds} s", sound.id);
            let peak = audio.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(audio.iter().all(|x| x.is_finite()) && peak <= 0.892, "{}: {peak}", sound.id);
            let lufs = loudness(&audio, rate);
            assert!((lufs + 16.0).abs() < 2.0, "{}: {lufs} LUFS", sound.id);
            assert!(audio.last().is_some_and(|x| x.abs() < 1e-3), "{} ends abruptly", sound.id);
        }
    }
    assert!(ids.len() >= 16);
}
