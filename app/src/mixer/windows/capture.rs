//! Records what one program and its children play, without touching what you hear.

use crate::error::{AppError, Result};
use rtrb::Producer;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{sync_channel, SyncSender},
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
use yapdeck_engine::{Share, RATE};

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

pub struct Capture {
    share: Share,
    running: Arc<AtomicBool>,
}

impl Capture {
    /// Returns once the recording runs, or with the reason why it cannot.
    pub fn start(process: u32, ring: Producer<f32>, share: Share) -> Result<Self> {
        let running = Arc::new(AtomicBool::new(true));
        let (ready, started) = sync_channel(1);
        let flag = running.clone();
        std::thread::Builder::new()
            .name("shared program".into())
            .spawn(move || {
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    if let Err(error) = record(process, ring, &flag, &ready) {
                        let _ = ready.try_send(Err(error));
                    }
                }
                flag.store(false, Relaxed);
            })?;
        started
            .recv()
            .unwrap_or_else(|_| Err(E_FAIL.into()))
            .map_err(AppError::unsupported)?;
        Ok(Self { share, running })
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Relaxed)
    }

    pub fn set_gain(&self, gain: f32) {
        self.share.set_gain(gain);
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.running.store(false, Relaxed);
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
    mut ring: Producer<f32>,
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
            for at in 0..frames as usize {
                let sample = if silent {
                    0.0
                } else {
                    let [left, right] = samples.add(at).read_unaligned();
                    (left + right) * 0.5
                };
                // Full only while nobody records, and then nothing is lost.
                let _ = ring.push(sample);
            }
            recording.ReleaseBuffer(frames)?;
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
