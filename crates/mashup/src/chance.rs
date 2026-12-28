//! Chance that gives the same every time, on every computer.

/// Splitmix64, which turns any numbers into ones that look unrelated.
pub fn mix(numbers: &[u64]) -> u64 {
    numbers.iter().fold(0x5851_f42d_4c95_7f2d, |state, number| {
        let mut x = (state ^ number).wrapping_add(0x9e37_79b9_7f4a_7c15);
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        x ^ (x >> 31)
    })
}

/// 0 to 1.
pub fn share(numbers: &[u64]) -> f32 {
    (mix(numbers) >> 40) as f32 / (1u64 << 24) as f32
}

/// Mostly around 0, now and then well above.
pub fn noise(numbers: &[u64]) -> f32 {
    let x = share(numbers).clamp(1e-6, 1.0 - 1e-6);
    -(-x.ln()).ln()
}
