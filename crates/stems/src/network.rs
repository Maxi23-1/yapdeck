//! The network on one device, and the checks that keep a bad graphics driver out of the songs.

#[cfg(windows)]
use crate::{helper::Helper, trouble};
use crate::{
    onnx::Session,
    spectra::{Spectra, INPUT, OUTPUT, SIZE},
    Device, Error, Frame,
};
#[cfg(windows)]
use std::time::{Duration, Instant};
use std::{
    f64::consts::{PI, TAU},
    path::Path,
    thread,
};

/// What the network answers to [`trial`], on the processor. For drums, bass, other and voice: how
/// much energy there is, and how much it has in common with the input. Both relative to the input.
/// The energies are more than 1 together, because the network also says things that no sound has;
/// they vanish when its spectra become sound.
const EXPECTED: [[f32; 2]; 4] = [
    [0.6750, 0.3653],
    [0.7526, 0.4705],
    [0.0006, -0.0008],
    [0.3027, 0.1626],
];
const TOLERANCE: f32 = 0.02;
/// A graphics card that takes longer for a piece of 8 seconds is slower than most processors.
#[cfg(windows)]
const SLOW: Duration = Duration::from_secs(5);

/// What [`crate::song::split`] needs to know about a network.
pub trait Model {
    /// `input` has [`INPUT`] numbers and `output` [`OUTPUT`].
    fn run(&mut self, input: &mut [f32], output: &mut [f32]) -> Result<(), Error>;
    /// Moves to the processor. False if it was there already.
    fn leave_gpu(&mut self) -> Result<bool, Error>;
}

enum Place {
    Here(Session),
    /// On the graphics card, out of harm's way.
    #[cfg(windows)]
    Helper(Helper),
}

pub struct Network {
    folder: Box<Path>,
    place: Place,
    gpu: bool,
}

impl Network {
    pub fn open(folder: &Path, device: Device) -> Result<Self, Error> {
        #[cfg(windows)]
        if device == Device::Auto && !trouble::is_known(folder) {
            // Old drivers, no graphics card, too little memory: whatever it is, the processor works.
            match Self::with_helper(folder) {
                Ok(network) => return Ok(network),
                Err(error) => trouble::note(folder, &error),
            }
        }
        let gpu = device == Device::Gpu;
        let session = if gpu {
            Session::on_gpu(folder)?
        } else {
            Session::on_cpu(folder, helpers())?
        };
        let mut network = Self {
            folder: folder.into(),
            place: Place::Here(session),
            gpu,
        };
        if gpu {
            network.try_out()?;
        }
        Ok(network)
    }

    #[cfg(windows)]
    fn with_helper(folder: &Path) -> Result<Self, Error> {
        let mut network = Self {
            folder: folder.into(),
            place: Place::Helper(Helper::open(folder)?),
            gpu: true,
        };
        network.try_out()?;
        // The first time says little about its speed, as the driver prepares everything.
        let begin = Instant::now();
        network.try_out()?;
        let taken = begin.elapsed();
        if taken > SLOW {
            return Err(Error::Network(format!("slow: {taken:.1?} for one piece")));
        }
        Ok(network)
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
        match &mut self.place {
            Place::Here(session) => session.run(input, output),
            #[cfg(windows)]
            Place::Helper(helper) => helper.run(input, output),
        }
    }

    fn leave_gpu(&mut self) -> Result<bool, Error> {
        if !self.gpu {
            return Ok(false);
        }
        #[cfg(windows)]
        trouble::note(
            &self.folder,
            &Error::Network("it failed during a song".into()),
        );
        self.place = Place::Here(Session::on_cpu(&self.folder, helpers())?);
        self.gpu = false;
        Ok(true)
    }
}

/// Half of the processor, so that games and calls go on.
fn helpers() -> usize {
    let threads = thread::available_parallelism().map_or(2, |threads| threads.get());
    (threads / 2).clamp(1, 6)
}

/// A made-up song that is always the same, in which voice, drums and bass all have something to do.
fn trial() -> Vec<Frame> {
    let mut random = 1_u32;
    let mut noise = || {
        random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        random as f32 / u32::MAX as f32 - 0.5
    };
    let wave = |turns: f64| (turns * TAU).sin();
    (0..SIZE)
        .map(|n| {
            let seconds = n as f64 / 44_100.0;
            let beat = (seconds * 2.0).fract();
            let kick = wave(beat * (25.0 + 20.0 * (-beat * 20.0).exp())) * (-beat * 8.0).exp();
            let snare = (-(seconds * 2.0 + 0.5).fract() * 25.0).exp() * 0.5;
            let bass = wave(seconds * 55.0) + wave(seconds * 110.0) * 0.5;
            let bass = bass + wave(seconds * 165.0) * 0.3;

            // Sings one long note every two seconds, with vibrato.
            let note = (seconds % 2.0 / 1.2).min(1.0) * PI;
            let turns = seconds * 220.0 + wave(seconds * 5.5) * 0.6;
            let overtones = (1..).zip([0.5, 0.6, 0.9, 0.7, 0.3, 0.2, 0.2, 0.3, 0.2, 0.1]);
            let voice: f64 = overtones
                .map(|(k, gain)| wave(turns * k as f64) * gain)
                .sum();

            let middle = (kick * 0.6 + bass * 0.15 + voice * note.sin() * 0.12) as f32;
            [0, 1].map(|_| middle + noise() * snare as f32)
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
