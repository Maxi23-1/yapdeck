//! Plays a test tone into the real microphone: `cargo run -p yapdeck-bus --example tone -- mix 10`
//!
//! Needs the component attached and some app recording from the microphone.

#[cfg(windows)]
fn main() {
    use std::{sync::atomic::Ordering::*, thread::sleep, time::Duration};
    use yapdeck_bus::{now_ms, Mode, Section};

    let args: Vec<String> = std::env::args().collect();
    let mode = match args.get(1).map(String::as_str) {
        Some("replace") => Mode::Replace,
        Some("pass") => Mode::Pass,
        _ => Mode::Mix,
    };
    let seconds: u64 = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(10);
    let end = now_ms() + seconds * 1000;
    let (mut phase, mut reported, mut level) = (0.0f32, 0, 0.0f32);
    let mut section = None;
    while now_ms() < end {
        sleep(Duration::from_millis(2));
        let Some(bus) = section.as_ref() else {
            section = Section::open();
            continue;
        };
        let bus: &Section = bus;
        let now = now_ms();
        bus.app_heartbeat.store(now, Relaxed);
        for (index, slot) in bus.slots.iter().enumerate().filter(|(_, s)| s.is_live(now)) {
            slot.set_mode(mode, 1.0);
            let rate = slot.sample_rate.load(Relaxed) as f32;
            let mut block = vec![0.0; slot.mic.available()];
            slot.mic.pop(&mut block);
            level = block.iter().fold(level, |peak, s| peak.max(s.abs()));
            slot.mix.push((0..block.len()).map(|_| {
                phase = (phase + 440.0 / rate).fract();
                (phase * std::f32::consts::TAU).sin() * 0.2
            }));
            if now > reported + 1000 {
                println!(
                    "slot {index}: {rate} Hz, block {}, mic peak {level:.4}, underruns {}",
                    slot.block.load(Relaxed),
                    slot.underruns.load(Relaxed)
                );
                (reported, level) = (now, 0.0);
            }
        }
    }
    println!("component seen: {}", section.is_some());
}

#[cfg(not(windows))]
fn main() {}
