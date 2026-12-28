//! Records what one program and its children play, and passes it on: to others, and back to you when
//! it should be louder than Windows allows or sound different.

use crate::error::{AppError, Result};
use rtrb::Producer;
use std::{
    mem::take,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
        mpsc::{channel, sync_channel, Receiver, Sender, SyncSender},
        Arc,
    },
    time::Duration,
};
use windows::{
    core::{implement, IUnknown, Interface, Ref, Result as WinResult, HRESULT},
    Win32::{
        Foundation::{CloseHandle, E_FAIL, HANDLE},
        Media::Audio::{
            ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
            IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVEFORMATEX,
        },
        System::{
            Com::{CoInitializeEx, StructuredStorage::PROPVARIANT, BLOB, COINIT_MULTITHREADED},
            Threading::{CreateEventW, WaitForSingleObject},
            Variant::VT_BLOB,
        },
    },
};
use yapdeck_dsp::Chain;
use yapdeck_engine::RATE;
use yapdeck_stretch::{Pace, Pitch};

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

/// Where a recording goes. `None` ends it.
pub enum Order {
    /// To others, as mono.
    Share(Option<Producer<f32>>),
    /// To your own ears.
    Play(Option<Producer<[f32; 2]>>),
    /// What it goes through before, one chain for each ear.
    Effect(Option<Box<[Chain; 2]>>),
    /// A setting of one of the effects.
    Param(usize, String, f32),
    Enabled(usize, bool),
    /// Speed and semitones.
    Pace(f32, f32),
}

pub struct Capture {
    orders: Sender<Order>,
    /// The program's own volume, as the bits of an `f32`.
    volume: Arc<AtomicU32>,
    running: Arc<AtomicBool>,
}

impl Capture {
    /// Returns once the recording runs, or with the reason why it cannot.
    pub fn start(process: u32) -> Result<Self> {
        let running = Arc::new(AtomicBool::new(true));
        let volume = Arc::new(AtomicU32::new(1.0f32.to_bits()));
        let (orders, inbox) = channel();
        let (ready, started) = sync_channel(1);
        let flag = running.clone();
        let outgoing = Outgoing {
            inbox,
            volume: volume.clone(),
            loudest: 0.0,
            undo: 1.0,
            share: None,
            play: None,
            effect: None,
            leaving: None,
            pace: None,
            left: Vec::new(),
            right: Vec::new(),
        };
        std::thread::Builder::new()
            .name("program audio".into())
            .spawn(move || {
                yapdeck_dsp::prepare_thread();
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    if let Err(error) = record(process, outgoing, &flag, &ready) {
                        let _ = ready.try_send(Err(error));
                    }
                }
                flag.store(false, Relaxed);
            })?;
        started
            .recv()
            .unwrap_or_else(|_| Err(E_FAIL.into()))
            .map_err(AppError::unsupported)?;
        Ok(Self {
            orders,
            volume,
            running,
        })
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Relaxed)
    }

    /// Fails only if the recording has ended, which [`Self::is_running`] tells.
    pub fn order(&self, order: Order) {
        let _ = self.orders.send(order);
    }

    /// What is recorded has already been through the program's volume. Knowing it undoes that, so
    /// that turning a program down for yourself does not turn it down for others.
    pub fn set_volume(&self, volume: f32) {
        self.volume.store(volume.to_bits(), Relaxed);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.running.store(false, Relaxed);
    }
}

/// The effects before the last change, or none if there were none.
type Leaving = Option<Box<[Chain; 2]>>;

struct Outgoing {
    inbox: Receiver<Order>,
    volume: Arc<AtomicU32>,
    /// Recent peak of the recording.
    loudest: f32,
    /// Gain that brings the recording back to the level it had before the program's volume.
    undo: f32,
    share: Option<Producer<f32>>,
    play: Option<Producer<[f32; 2]>>,
    effect: Option<Box<[Chain; 2]>>,
    /// What it went through until now, while the next packet goes from one to the other.
    leaving: Option<Leaving>,
    /// Made when it is first needed, as it takes a few megabytes.
    pace: Option<Box<Pace>>,
    left: Vec<f32>,
    right: Vec<f32>,
}

impl Outgoing {
    /// How fast the peak is forgotten, per packet of 10 ms.
    const FORGET: f32 = 0.9;

    /// Takes the packet waiting in `left` and `right`.
    fn send(&mut self) {
        while let Ok(order) = self.inbox.try_recv() {
            match order {
                Order::Share(ring) => self.share = ring,
                Order::Play(ring) => self.play = ring,
                Order::Effect(chains) => {
                    let before = std::mem::replace(&mut self.effect, chains);
                    self.leaving.get_or_insert(before);
                }
                Order::Param(effect, id, value) => {
                    for chain in self.effect.iter_mut().flat_map(|chains| chains.iter_mut()) {
                        chain.set_param(effect, &id, value);
                    }
                }
                Order::Enabled(effect, on) => {
                    for chain in self.effect.iter_mut().flat_map(|chains| chains.iter_mut()) {
                        chain.set_enabled(effect, on);
                    }
                }
                Order::Pace(speed, semitones) => {
                    let pace = &mut self.pace;
                    if pace.is_some() || speed != 1.0 || semitones != 0.0 {
                        let pace = pace.get_or_insert_with(|| Box::new(Pace::new(RATE as f32)));
                        let pitch = Pitch {
                            semitones,
                            keep_formants: false,
                        };
                        pace.set(speed, pitch);
                    }
                }
            }
        }
        let peak = |samples: &[f32]| samples.iter().fold(0.0f32, |peak, s| peak.max(s.abs()));
        let peak = peak(&self.left).max(peak(&self.right));
        self.loudest = peak.max(self.loudest * Self::FORGET);
        // The volume may change a moment before or after the audio does, or belong to another
        // stream of the same program. Whatever happens, the result stays below full scale.
        let volume = f32::from_bits(self.volume.load(Relaxed));
        let undo = 1.0 / volume.max(self.loudest).max(1e-4);
        let from = if undo < self.undo { undo } else { self.undo };
        let step = (undo - from) / self.left.len().max(1) as f32;
        self.undo = undo;
        for samples in [&mut self.left, &mut self.right] {
            for (at, sample) in samples.iter_mut().enumerate() {
                *sample *= from + step * at as f32;
            }
        }
        if let Some(pace) = &mut self.pace {
            pace.process(&mut self.left, &mut self.right);
            if pace.is_off() {
                self.pace = None;
            }
        }
        let old = self.leaving.take().map(|mut chains| {
            let mut old = [self.left.clone(), self.right.clone()];
            go_through(&mut chains, &mut old);
            old
        });
        let mut now = [take(&mut self.left), take(&mut self.right)];
        go_through(&mut self.effect, &mut now);
        if let Some(old) = old {
            for (now, old) in now.iter_mut().zip(old) {
                let length = now.len() as f32;
                for (at, (now, old)) in now.iter_mut().zip(old).enumerate() {
                    *now += (old - *now) * (1.0 - at as f32 / length);
                }
            }
        }
        [self.left, self.right] = now;
        for (left, right) in self.left.iter().zip(&self.right) {
            // Full only while nobody listens, and then nothing is lost.
            if let Some(ring) = &mut self.share {
                let _ = ring.push((left + right) * 0.5);
            }
            if let Some(ring) = &mut self.play {
                let _ = ring.push([*left, *right]);
            }
        }
    }
}

fn go_through(chains: &mut Option<Box<[Chain; 2]>>, sides: &mut [Vec<f32>; 2]) {
    if let Some(chains) = chains {
        for (chain, side) in chains.iter_mut().zip(sides) {
            chain.process(side);
        }
    }
}

struct Event(HANDLE);

impl Drop for Event {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}

unsafe fn record(
    process: u32,
    mut outgoing: Outgoing,
    running: &AtomicBool,
    ready: &SyncSender<WinResult<()>>,
) -> WinResult<()> {
    let client = open(process)?;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_IEEE_FLOAT,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * 8,
        nBlockAlign: 8,
        wBitsPerSample: 32,
        cbSize: 0,
    };
    client.Initialize(
        AUDCLNT_SHAREMODE_SHARED,
        AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
        0,
        0,
        &format,
        None,
    )?;
    let event = Event(CreateEventW(None, false, false, None)?);
    client.SetEventHandle(event.0)?;
    let recording: IAudioCaptureClient = client.GetService()?;
    client.Start()?;
    let _ = ready.send(Ok(()));

    while running.load(Relaxed) {
        WaitForSingleObject(event.0, 200);
        while recording.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            recording.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
            let samples = data as *const [f32; 2];
            outgoing.left.clear();
            outgoing.right.clear();
            for at in 0..frames as usize {
                let [left, right] = if silent {
                    [0.0; 2]
                } else {
                    samples.add(at).read_unaligned()
                };
                outgoing.left.push(left);
                outgoing.right.push(right);
            }
            recording.ReleaseBuffer(frames)?;
            outgoing.send();
        }
    }
    client.Stop()
}

#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Done(SyncSender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Done_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> WinResult<()> {
        let _ = self.0.try_send(());
        Ok(())
    }
}

unsafe fn open(process: u32) -> WinResult<IAudioClient> {
    let mut wanted = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    let mut parameters = PROPVARIANT::default();
    let inner = &mut *parameters.Anonymous.Anonymous;
    inner.vt = VT_BLOB;
    inner.Anonymous.blob = BLOB {
        cbSize: size_of::<AUDIOCLIENT_ACTIVATION_PARAMS>() as u32,
        pBlobData: &mut wanted as *mut _ as *mut u8,
    };
    // Points at `wanted`, which must not be freed as if it came from COM.
    let parameters = std::mem::ManuallyDrop::new(parameters);

    let (tx, rx) = sync_channel(1);
    let done: IActivateAudioInterfaceCompletionHandler = Done(tx).into();
    let operation = ActivateAudioInterfaceAsync(
        VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
        &IAudioClient::IID,
        Some(&*parameters),
        &done,
    )?;
    rx.recv_timeout(Duration::from_secs(5))
        .map_err(|_| windows::core::Error::from(E_FAIL))?;
    let (mut result, mut client) = (HRESULT(0), None::<IUnknown>);
    operation.GetActivateResult(&mut result, &mut client)?;
    result.ok()?;
    client
        .ok_or_else(|| windows::core::Error::from(E_FAIL))?
        .cast()
}
