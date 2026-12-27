//! The network on one device, and the checks that keep a bad graphics driver out of the songs.

use crate::{
    onnx::Session,
    spectra::{Spectra, INPUT, OUTPUT, SIZE},
    Device, Error, Frame,
};
use std::{path::Path, thread};

/// What the network answers to [`trial`], on the processor. For drums, bass, other and voice: how
/// much energy there is, and how much it has in common with the input. Both relative to the input.
const EXPECTED: [[f32; 2]; 4] = [
    [0.0081, 0.0075],
    [0.0015, 0.0],
    [1.6744, 0.9412],
    [0.0025, 0.002],
];
const TOLERANCE: f32 = 0.02;

/// What [`crate::song::split`] needs to know about a network.
pub trait Model {
    /// `input` has [`INPUT`] numbers and `output` [`OUTPUT`].
    fn run(&mut self, input: &mut [f32], output: &mut [f32]) -> Result<(), Error>;
    /// Moves to the processor. False if it was there already.
    fn leave_gpu(&mut self) -> Result<bool, Error>;
}

pub struct Network {
    folder: Box<Path>,
    session: Session,
    gpu: bool,
}

impl Network {
    pub fn open(folder: &Path, device: Device) -> Result<Self, Error> {
        if device == Device::Auto {
            // Old drivers, no graphics card, too little memory: whatever it is, the processor works.
            if let Ok(session) = Session::on_gpu(folder) {
                let mut network = Self {
                    folder: folder.into(),
                    session,
                    gpu: true,
                };
                if network.try_out().is_ok() {
                    return Ok(network);
                }
            }
        }
        Ok(Self {
            folder: folder.into(),
            session: Session::on_cpu(folder, helpers())?,
            gpu: false,
        })
    }

    pub fn uses_gpu(&self) -> bool {
        self.gpu
    }

    /// Whether the network gives the right answer. DirectML is known to return loud noise without
    /// any error when it does not get along with a network or a driver.
    pub fn try_out(&mut self) -> Result<(), Error> {
        let mut input = vec![0.0; INPUT];
        Spectra::new().analyse(&trial(), &mut input);
        let mut output = vec![0.0; OUTPUT];
        self.run(&mut input, &mut output)?;
        let answer = summary(&input, &output);
        let pairs = answer.iter().flatten().zip(EXPECTED.iter().flatten());
        // Written so that NaN is wrong too.
        if pairs.into_iter().all(|(a, b)| (a - b).abs() < TOLERANCE) {
            Ok(())
        } else {
            Err(Error::Network(format!("wrong answer: {answer:?}")))
        }
    }
}

impl Model for Network {
    fn run(&mut self, input: &mut [f32], output: &mut [f32]) -> Result<(), Error> {
        self.session.run(input, output)
    }

    fn leave_gpu(&mut self) -> Result<bool, Error> {
        if !self.gpu {
            return Ok(false);
        }
        self.session = Session::on_cpu(&self.folder, helpers())?;
        self.gpu = false;
        Ok(true)
    }
}

/// Half of the processor, so that games and calls go on.
fn helpers() -> usize {
    let threads = thread::available_parallelism().map_or(2, |threads| threads.get());
    (threads / 2).clamp(1, 6)
}

/// A made-up song that is always the same: a chord that beats, clicks and some noise.
fn trial() -> Vec<Frame> {
    let mut random = 1_u32;
    let mut noise = || {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        random as f32 / u32::MAX as f32 - 0.5
    };
    (0..SIZE)
        .map(|n| {
            let seconds = n as f64 / 44_100.0;
            let wave = |hz: f64| (seconds * hz * std::f64::consts::TAU).sin() as f32;
            let beat = 1.0 - (seconds * 2.0).fract() as f32;
            let chord = (wave(110.0) + wave(220.0) + wave(277.2) + wave(329.6)) * 0.1 * beat;
            let click = if n % 22_050 < 200 { noise() } else { 0.0 };
            [
                chord + click + noise() * 0.05,
                chord + click + noise() * 0.05,
            ]
        })
        .collect()
}

fn summary(input: &[f32], output: &[f32]) -> [[f32; 2]; 4] {
    let dot =
        |a: &[f32], b: &[f32]| -> f64 { a.iter().zip(b).map(|(a, b)| *a as f64 * *b as f64).sum() };
    let total = dot(input, input);
    std::array::from_fn(|i| {
        let voice = &output[i * INPUT..][..INPUT];
        [dot(voice, voice), dot(voice, input)].map(|energy| (energy / total) as f32)
    })
}
