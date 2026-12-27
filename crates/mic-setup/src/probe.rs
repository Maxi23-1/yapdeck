//! Finds out whether Windows really runs the component on a microphone, by recording from it.

use crate::is_attached;
use std::{
    sync::atomic::Ordering::Relaxed,
    thread::sleep,
    time::{Duration, Instant},
};
use windows::{
    core::{Result, HSTRING},
    Win32::{
        Media::Audio::{
            IAudioCaptureClient, IAudioClient, IMMDeviceEnumerator, MMDeviceEnumerator,
            AUDCLNT_SHAREMODE_SHARED,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
        },
    },
};
use yapdeck_bus::{now_ms, Section};

/// Devices take a moment to come back after the audio service restarts.
const OPENING: Duration = Duration::from_secs(4);
/// Wireless headsets need up to a second before they send anything.
const LISTENING: Duration = Duration::from_millis(2500);
/// This much audio without a sign of the component means that it is not there.
const ENOUGH: Duration = Duration::from_millis(700);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Probe {
    /// Programs that record from this microphone get the component's audio.
    Works,
    /// The microphone records, and Windows leaves the component out.
    Ignored,
    /// The microphone cannot be opened or sends nothing: unplugged, off, or not allowed.
    Closed,
}

/// Records from the microphone for up to a few seconds. Needs no special rights.
pub fn probe(endpoint: &str) -> Probe {
    // On a thread of its own, because the caller may have set COM up in another way.
    let endpoint = endpoint.to_owned();
    std::thread::spawn(move || {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let deadline = Instant::now() + OPENING;
        loop {
            match unsafe { listen(&endpoint) } {
                Ok(result) => return result,
                Err(_) if Instant::now() < deadline => sleep(Duration::from_millis(250)),
                Err(_) => return Probe::Closed,
            }
        }
    })
    .join()
    .unwrap_or(Probe::Closed)
}

unsafe fn listen(endpoint: &str) -> Result<Probe> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let device = devices.GetDevice(&HSTRING::from(format!("{{0.0.1.00000000}}.{endpoint}")))?;
    let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
    let format = client.GetMixFormat()?;
    let rate = (*format).nSamplesPerSec;
    let opened = client.Initialize(AUDCLNT_SHAREMODE_SHARED, 0, 2_000_000, 0, format, None);
    CoTaskMemFree(Some(format as *const _));
    opened?;
    let recording: IAudioCaptureClient = client.GetService()?;
    let attached = is_attached(endpoint);
    let started = now_ms();
    client.Start()?;

    let deadline = Instant::now() + LISTENING;
    let mut heard = Duration::ZERO;
    let mut section = None;
    let result = loop {
        sleep(Duration::from_millis(20));
        while recording.GetNextPacketSize()? > 0 {
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            recording.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
            recording.ReleaseBuffer(frames)?;
            heard += Duration::from_secs_f64(frames as f64 / rate as f64);
        }
        section = section.or_else(Section::open);
        // Signs of life could come from another microphone, so they count only for this one.
        let is_running = attached
            && section.as_ref().is_some_and(|section: &Section| {
                section.slots.iter().any(|slot| {
                    slot.owner.load(Relaxed) != 0 && slot.heartbeat.load(Relaxed) > started
                })
            });
        // The heartbeat is also set when a stream is prepared, so wait for audio as well.
        if is_running && heard > Duration::from_millis(100) {
            break Probe::Works;
        }
        if heard > ENOUGH {
            break Probe::Ignored;
        }
        if Instant::now() > deadline {
            break Probe::Closed;
        }
    };
    client.Stop()?;
    Ok(result)
}
