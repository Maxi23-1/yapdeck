//! `play <file> [direct]`: plays a file and prints what the engine measures.
//! `play voice <preset> [direct]`: runs a voice preset on the live microphone.

use std::{thread::sleep, time::Duration};
use yapdeck_engine::{Engine, Play, Route, Settings};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let direct = args.last().is_some_and(|arg| arg == "direct");
    let settings = Settings {
        route: if direct { Route::Direct } else { Route::Off },
        ..Settings::default()
    };
    let engine = Engine::new(settings, |event| println!("{event:?}"));
    if args[0] == "voice" {
        let preset = yapdeck_dsp::voice_presets()
            .iter()
            .find(|p| p.id == args[1]);
        engine.set_voice(Some(preset.expect("a known preset").chain.clone()));
        engine.watch_mic(true);
    } else {
        engine.play(Play {
            sound: "example".into(),
            path: args[0].clone().into(),
            gain: 0.5,
            start: 0.0,
            looping: false,
            to_monitor: true,
            to_mic: true,
            duration: None,
        });
    }
    for _ in 0..12 {
        sleep(Duration::from_millis(500));
        println!("{:?} {:?}", engine.levels(), engine.now_playing());
    }
}
