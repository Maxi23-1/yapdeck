//! Plays a tone to others and records the microphone like any other program would, to check that
//! it arrives: `loopback direct` on Windows, `loopback virtual` through the Yapdeck cable.
//! Fails when the tone is missing or distorted.

use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    Device,
};
use std::{
    f32::consts::TAU, process::ExitCode, sync::mpsc::channel, thread::sleep, time::Duration,
};
use yapdeck_engine::{list_devices, write_wav, Engine, Play, Route, Settings, RATE};

const HZ: f32 = 440.0;
const SECONDS: f32 = 6.0;

fn main() -> ExitCode {
    let direct = std::env::args().nth(1).as_deref() == Some("direct");
    let host = cpal::default_host();
    println!("{:#?}", list_devices());
    let (route, microphone) = if direct {
        (Route::Direct, host.default_input_device())
    } else {
        let cable = list_devices()
            .outputs
            .into_iter()
            .find(|device| device.name.contains("Yapdeck"))
            .expect("the Yapdeck cable");
        let is_ours = |device: &Device| {
            device
                .description()
                .is_ok_and(|about| about.name().contains("Yapdeck Mic"))
        };
        (
            Route::Virtual(cable.id),
            host.input_devices().unwrap().find(is_ours),
        )
    };
    let microphone = microphone.expect("a microphone");
    let mut config = microphone.default_input_config().unwrap().config();
    if cfg!(target_os = "linux") {
        config.buffer_size = cpal::BufferSize::Fixed(480);
    }
    let (rate, channels) = (config.sample_rate as f32, config.channels as usize);
    println!("recording at {rate} Hz, {channels} channels");
    let (tx, rx) = channel::<Vec<f32>>();
    let stream = microphone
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

    let tone: Vec<f32> = (0..(RATE as f32 * SECONDS) as usize)
        .flat_map(|n| [(n as f32 / RATE as f32 * HZ * TAU).sin() * 0.5; 2])
        .collect();
    let file = std::env::temp_dir().join("yapdeck-loopback.wav");
    write_wav(&file, &tone).unwrap();

    let settings = Settings {
        route,
        ..Settings::default()
    };
    let engine = Engine::new(settings, |event| println!("{event:?}"));
    sleep(Duration::from_millis(500));
    engine.play(Play {
        sound: "loopback".into(),
        path: file,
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
    println!("{:.2} s recorded; tone/rest:", heard.len() as f32 / rate);
    let mut clean = 0;
    for part in heard.chunks_exact(rate as usize / 4) {
        let (tone, rest) = measure(part, rate);
        print!("{tone:.3}/{rest:.3} ");
        clean += (tone > 0.05 && rest < tone * 0.1) as usize;
    }
    println!("\n{clean} clean quarters of a second");
    if clean >= 12 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Amplitude of the tone, and of everything else. The clocks of two devices differ a little, so
/// the tone may be up to one percent off.
fn measure(part: &[f32], rate: f32) -> (f32, f32) {
    let scale = 2.0 / part.len() as f32;
    let amplitude = |hz: f32| {
        let (sine, cosine) = part.iter().enumerate().fold((0.0, 0.0), |(s, c), (n, x)| {
            let angle = n as f32 / rate * hz * TAU;
            (s + x * angle.sin(), c + x * angle.cos())
        });
        (sine * sine + cosine * cosine).sqrt() * scale
    };
    let tone = (-18..=18)
        .map(|step| amplitude(HZ + step as f32 * 0.25))
        .fold(0.0, f32::max);
    let power = part.iter().map(|x| x * x).sum::<f32>() * scale;
    (tone, (power - tone * tone).max(0.0).sqrt())
}
