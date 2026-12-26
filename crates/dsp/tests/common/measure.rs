//! Measurements of voiced sounds.
#![allow(dead_code)]

/// Fundamental frequency from the autocorrelation of the whole signal, searched within a factor
/// of 1.4 around `expected`.
pub fn fundamental(audio: &[f32], rate: f32, expected: f32) -> f32 {
    let correlation = |lag: usize| -> f64 {
        let pairs = audio.iter().zip(&audio[lag..]);
        pairs.map(|(a, b)| f64::from(a * b)).sum::<f64>() / (audio.len() - lag) as f64
    };
    // Several periods at once sharpen the estimate.
    let fitting = 0.45 * audio.len() as f32 / rate;
    let periods = ((fitting.min(0.05) * expected) as usize).max(1);
    let coarse = (rate / expected / 1.4) as usize..=(rate / expected * 1.4) as usize + 1;
    let best = |lags: std::ops::RangeInclusive<usize>| {
        lags.max_by(|&a, &b| correlation(a).total_cmp(&correlation(b))).unwrap()
    };
    let one = best(coarse);
    let mut lag = one as f64;
    for n in 2..=periods {
        let guess = (lag * n as f64 / (n - 1) as f64).round() as usize;
        let reach = (one / 8).max(2);
        lag = refine(&correlation, best(guess - reach..=guess + reach));
    }
    if periods == 1 {
        lag = refine(&correlation, one);
    }
    (f64::from(rate) * periods as f64 / lag) as f32
}

fn refine(correlation: &impl Fn(usize) -> f64, lag: usize) -> f64 {
    let (a, b, c) = (correlation(lag - 1), correlation(lag), correlation(lag + 1));
    lag as f64 + 0.5 * (a - c) / (a - 2.0 * b + c)
}

/// Peak frequency of the LPC envelope nearest to each expected formant.
pub fn formants(audio: &[f32], rate: f32, expected: &[f32]) -> Vec<f32> {
    // Work at about 12 kHz so that the model spends its poles on the formants.
    let step = (rate / 12_000.0).round() as usize;
    let low: Vec<f32> =
        audio.windows(step).step_by(step).map(|w| w.iter().sum::<f32>() / step as f32).collect();
    let rate = rate / step as f32;
    let emphasised: Vec<f64> =
        low.windows(2).map(|w| f64::from(w[1]) - 0.95 * f64::from(w[0])).collect();
    const ORDER: usize = 14;
    let n = emphasised.len();
    let r: Vec<f64> = (0..=ORDER)
        .map(|lag| {
            let window = |i: usize| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            (0..n - lag)
                .map(|i| emphasised[i] * window(i) * emphasised[i + lag] * window(i + lag))
                .sum()
        })
        .collect();
    let mut a = vec![0.0f64; ORDER + 1];
    a[0] = 1.0;
    let mut error = r[0] * 1.000_01;
    for i in 1..=ORDER {
        let k = -(0..i).map(|j| a[j] * r[i - j]).sum::<f64>() / error;
        let previous = a.clone();
        for j in 1..=i {
            a[j] = previous[j] + k * previous[i - j];
        }
        error *= 1.0 - k * k;
    }
    let level = |hz: f32| {
        let w = std::f64::consts::TAU * f64::from(hz / rate);
        let (mut re, mut im) = (0.0, 0.0);
        for (i, c) in a.iter().enumerate() {
            re += c * (w * i as f64).cos();
            im -= c * (w * i as f64).sin();
        }
        1.0 / (re * re + im * im)
    };
    let grid: Vec<f32> = (0..1200).map(|i| 100.0 + i as f32 * 4.5).collect();
    let peaks: Vec<f32> = grid
        .windows(3)
        .filter(|w| level(w[1]) > level(w[0]) && level(w[1]) >= level(w[2]))
        .map(|w| w[1])
        .collect();
    expected
        .iter()
        .map(|&hz| {
            let distance = |p: &f32| (p / hz).ln().abs();
            peaks.iter().copied().min_by(|a, b| distance(a).total_cmp(&distance(b))).unwrap_or(0.0)
        })
        .collect()
}

/// Loudness flutter: standard deviation in dB of the level over windows of `window` samples.
pub fn flutter_db(audio: &[f32], window: usize) -> f32 {
    let levels: Vec<f32> = audio
        .windows(window)
        .step_by(window / 4)
        .map(|w| 10.0 * (w.iter().map(|x| x * x).sum::<f32>() / window as f32).max(1e-12).log10())
        .collect();
    let mean = levels.iter().sum::<f32>() / levels.len() as f32;
    (levels.iter().map(|l| (l - mean).powi(2)).sum::<f32>() / levels.len() as f32).sqrt()
}

/// How strongly the signal repeats after one period, 0 to 1. Roughness lowers it.
pub fn periodicity(audio: &[f32], period: f32) -> f32 {
    let lag = period.round() as usize;
    let mut best = 0.0f64;
    for lag in lag.saturating_sub(3)..=lag + 3 {
        let (mut ab, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
        for (a, b) in audio.iter().zip(&audio[lag..]) {
            ab += f64::from(a * b);
            aa += f64::from(a * a);
            bb += f64::from(b * b);
        }
        best = best.max(ab / (aa * bb).sqrt());
    }
    best as f32
}
