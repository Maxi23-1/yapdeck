//! Decodes every file in `YAPDECK_AUDIO_DIR`: the same four-second 700 Hz tone in each format.

use yapdeck_engine::{analyse, decode_all, Decoder, RATE};

#[test]
#[ignore = "needs a folder of generated files"]
fn every_format_decodes_to_the_same_tone() {
    let dir = std::env::var("YAPDECK_AUDIO_DIR").expect("a folder of test files");
    for file in std::fs::read_dir(dir).unwrap().flatten() {
        let path = file.path();
        let samples = decode_all(&path, 60.0).unwrap_or_else(|e| panic!("{path:?}: {e}"));
        let seconds = samples.len() as f32 / 2.0 / RATE as f32;
        let crossings = samples
            .chunks(2)
            .map(|frame| frame[0])
            .collect::<Vec<_>>()
            .windows(2)
            .filter(|pair| pair[0] <= 0.0 && pair[1] > 0.0)
            .count();
        let hz = crossings as f32 / seconds;
        let analysis = analyse(&samples);
        println!(
            "{path:?}: {seconds:.2} s, {hz:.0} Hz, {:.1} LUFS",
            analysis.loudness
        );
        assert!((seconds - 4.0).abs() < 0.1, "{path:?} lasts {seconds}");
        assert!((hz - 700.0).abs() < 15.0, "{path:?} sounds at {hz} Hz");

        let mut decoder = Decoder::open(&path).unwrap();
        decoder
            .seek(3.0)
            .unwrap_or_else(|e| panic!("{path:?} cannot seek: {e}"));
        let mut rest = Vec::new();
        while decoder.next(&mut rest).unwrap() {}
        let rest = rest.len() as f32 / 2.0 / RATE as f32;
        assert!((rest - 1.0).abs() < 0.15, "{path:?} has {rest} s after 3 s");
    }
}
