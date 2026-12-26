//! Prints what each voice preset costs, as a share of one CPU core, in blocks of 480 samples.
//!
//! ```text
//! cargo run --release --example bench
//! ```

#[path = "../tests/common/mod.rs"]
mod common;

use std::time::{Duration, Instant};

use common::speech;
use yapdeck_dsp::{voice_presets, Chain};

const RATE: f32 = 48_000.0;
const BLOCK: usize = 480;
const SECONDS: f32 = 4.0;
const ROUNDS: usize = 3;

struct Cost {
    percent: f32,
    /// The slowest single block, which is what decides whether audio crackles.
    worst_block_percent: f32,
    latency_ms: f32,
}

fn main() {
    let input = speech(RATE, SECONDS);
    let mut results: Vec<(&str, Cost)> =
        voice_presets().iter().map(|p| (p.id.as_str(), measure(&p.chain, &input))).collect();
    results.sort_by(|a, b| b.1.percent.total_cmp(&a.1.percent));

    println!("{:24} {:>8} {:>12} {:>10}", "preset", "core", "worst block", "latency");
    for (id, cost) in &results {
        println!(
            "{id:24} {:7.2}% {:11.2}% {:7.1} ms",
            cost.percent, cost.worst_block_percent, cost.latency_ms
        );
    }
    println!("median {:.2}%", results[results.len() / 2].1.percent);
}

fn measure(chain: &[yapdeck_dsp::EffectConfig], input: &[f32]) -> Cost {
    let mut audio = input.to_vec();
    let mut best = Duration::MAX;
    let mut worst_block = Duration::MAX;
    let mut latency = 0;
    for _ in 0..ROUNDS {
        audio.copy_from_slice(input);
        let mut chain = Chain::new(RATE, chain);
        latency = chain.latency();
        let mut slowest = Duration::ZERO;
        let start = Instant::now();
        for block in audio.chunks_mut(BLOCK) {
            let block_start = Instant::now();
            chain.process(block);
            slowest = slowest.max(block_start.elapsed());
        }
        best = best.min(start.elapsed());
        // The quietest round tells our own spikes from those of the operating system.
        worst_block = worst_block.min(slowest);
    }
    Cost {
        percent: 100.0 * best.as_secs_f32() / SECONDS,
        worst_block_percent: 100.0 * worst_block.as_secs_f32() / (BLOCK as f32 / RATE),
        latency_ms: 1000.0 * latency as f32 / RATE,
    }
}
