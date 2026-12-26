//! Records the real microphone like any other program would, while the engine plays into it:
//! `loopback <file> <hz>`. Prints the level of that tone and of everything else, per quarter second.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::{sync::mpsc::channel, thread::sleep, time::Duration};
use yapdeck_engine::{Engine, Play, Route, Settings};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let hz: f32 = args[1].parse().expect("a frequency");
    let device = cpal::default_host()
        .default_input_device()
        .expect("a microphone");
    let config = device.default_input_config().unwrap().config();
    let (rate, channels) = (config.sample_rate as f32, config.channels as usize);
    let (tx, rx) = channel::<Vec<f32>>();
    let stream = device
        .build_input_stream(
            config,
            move |data: &[f32], _: &_| {
                let _ = tx.send(data.chunks(channels).map(|frame| frame[0]).collect());
            },
            |error| eprintln!("{error}"),
            None,
        )
        .unwrap();
    stream.play().unwrap();

    let engine = Engine::new(
        Settings {
            route: Route::Direct,
            ..Settings::default()
        },
        |_| {},
    );
    sleep(Duration::from_millis(500));
    engine.play(Play {
        sound: "loopback".into(),
        path: args[0].clone().into(),
        gain: 1.0,
        start: 0.0,
        looping: false,
        to_monitor: false,
        to_mic: true,
        duration: None,
    });
    sleep(Duration::from_secs(5));
    drop(stream);
    let heard: Vec<f32> = rx.iter().flatten().collect();
    println!("{:.2} s recorded", heard.len() as f32 / rate);
    for part in heard.chunks(rate as usize / 4) {
        let scale = 2.0 / part.len() as f32;
        let (s, c) = part.iter().enumerate().fold((0.0, 0.0), |(s, c), (n, x)| {
            let angle = n as f32 / rate * hz * std::f32::consts::TAU;
            (s + x * angle.sin(), c + x * angle.cos())
        });
        let tone = (s * s + c * c).sqrt() * scale;
        let power = part.iter().map(|x| x * x).sum::<f32>() * scale;
        let rest = (power - tone * tone).max(0.0).sqrt();
        print!("{tone:.3}/{rest:.3} ");
    }
    println!();
}
