//! Finding and opening sound devices.

use crate::priority;
use cpal::{
    traits::{DeviceTrait, HostTrait, StreamTrait},
    BufferSize, Device, SampleFormat, Stream, StreamConfig,
};
use rtrb::Producer;
use serde::Serialize;
use std::{
    str::FromStr,
    sync::{
        atomic::{AtomicBool, Ordering::*},
        Arc,
    },
};

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub id: String,
    pub name: String,
    pub is_default: bool,
    /// A software cable other programs can listen to, rather than something you can hear.
    pub is_virtual: bool,
}

#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct DeviceList {
    pub inputs: Vec<DeviceInfo>,
    pub outputs: Vec<DeviceInfo>,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Direction {
    Input,
    Output,
}

pub fn list() -> DeviceList {
    let host = cpal::default_host();
    let describe = |devices: Vec<Device>, default: Option<Device>| {
        let default = default.and_then(|device| device.id().ok());
        devices
            .iter()
            .filter_map(|device| {
                let id = device.id().ok()?;
                let name = name_of(device)?;
                Some(DeviceInfo {
                    is_default: Some(&id) == default.as_ref(),
                    is_virtual: looks_virtual(&name),
                    id: id.to_string(),
                    name,
                })
            })
            .collect()
    };
    DeviceList {
        inputs: describe(microphones(&host), host.default_input_device()),
        outputs: describe(
            host.output_devices()
                .map(Iterator::collect)
                .unwrap_or_default(),
            host.default_output_device(),
        ),
    }
}

/// Every microphone, without what only looks like one.
fn microphones(host: &cpal::Host) -> Vec<Device> {
    let devices = host.input_devices().map(Iterator::collect);
    let mut devices: Vec<Device> = devices.unwrap_or_default();
    devices.retain(is_microphone);
    devices
}

/// Not the microphone Yapdeck makes, which would hear itself, nor what PulseAudio offers for every
/// output: a recording of all that it plays.
fn is_microphone(device: &Device) -> bool {
    let recorded_output =
        cfg!(target_os = "linux") && device.id().is_ok_and(|id| id.id().ends_with(".monitor"));
    let ours = name_of(device).is_some_and(|name| name.starts_with("Yapdeck"));
    !recorded_output && !ours
}

fn name_of(device: &Device) -> Option<String> {
    let description = device.description().ok()?;
    let name = description.name();
    // Windows names half the world's microphones "Microphone"; the driver tells them apart.
    Some(match description.driver() {
        Some(driver) if !name.contains(driver) && cfg!(windows) => format!("{name} ({driver})"),
        _ => name.to_owned(),
    })
}

fn looks_virtual(name: &str) -> bool {
    const HINTS: [&str; 8] = [
        "cable",
        "blackhole",
        "voicemeeter",
        "virtual",
        "loopback",
        "yapdeck",
        "steam streaming",
        "null",
    ];
    let name = name.to_lowercase();
    HINTS.iter().any(|hint| name.contains(hint))
}

/// The device with this id, or the system default when there is none.
pub fn find(id: Option<&str>, direction: Direction) -> Option<Device> {
    let host = cpal::default_host();
    match id {
        Some(id) => host.device_by_id(&cpal::DeviceId::from_str(id).ok()?),
        None if direction == Direction::Input => host
            .default_input_device()
            .filter(is_microphone)
            .or_else(|| microphones(&host).into_iter().next()),
        None => host.default_output_device(),
    }
}

/// The host's own part of the id, which on Windows is what the registry uses.
pub fn raw_id(id: Option<&str>, direction: Direction) -> Option<String> {
    Some(find(id, direction)?.id().ok()?.id().to_owned())
}

/// A running stream, and whether its device has gone away.
pub struct OpenStream {
    _stream: Stream,
    pub rate: u32,
    lost: Arc<AtomicBool>,
}

impl OpenStream {
    pub fn is_lost(&self) -> bool {
        self.lost.load(Relaxed)
    }
}

pub type OpenResult = Result<OpenStream, cpal::Error>;

fn on_error(lost: &Arc<AtomicBool>) -> impl FnMut(cpal::Error) + Send + 'static {
    let lost = lost.clone();
    move |error| {
        use cpal::ErrorKind::*;
        if !matches!(error.kind(), Xrun | RealtimeDenied | DeviceChanged) {
            lost.store(true, Relaxed);
        }
    }
}

/// Other systems choose well by themselves. PulseAudio would wait for two whole seconds.
fn buffer(frames: u32) -> BufferSize {
    if cfg!(target_os = "linux") {
        BufferSize::Fixed(frames)
    } else {
        BufferSize::Default
    }
}

/// Each stream has a thread of its own, which starts out like any other. Left at that, a busy window
/// is enough to make it late, and that is heard as crackling.
fn raise_once(raised: &mut bool) {
    if !std::mem::replace(raised, true) {
        priority::raise();
    }
}

/// Sends the microphone to `ring` as mono.
pub fn open_input(device: &Device, make_ring: impl FnOnce(u32) -> Producer<f32>) -> OpenResult {
    let supported = device.default_input_config()?;
    let mut config = supported.config();
    let channels = config.channels as usize;
    let mut ring = make_ring(config.sample_rate);
    let lost = Arc::new(AtomicBool::new(false));
    let mut push = move |frame: f32| {
        let _ = ring.push(frame);
    };
    let mut raised = false;

    macro_rules! build {
        ($sample:ty, $scale:expr) => {{
            let scale = 1.0 / channels as f32;
            device.build_input_stream(
                config,
                move |data: &[$sample], _: &_| {
                    raise_once(&mut raised);
                    for frame in data.chunks_exact(channels) {
                        push(frame.iter().map(|s| $scale(*s)).sum::<f32>() * scale);
                    }
                },
                on_error(&lost),
                None,
            )
        }};
    }
    config.buffer_size = buffer(config.sample_rate / 100);
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build!(f32, |s| s),
        SampleFormat::I16 => build!(i16, |s| s as f32 / 32768.0),
        SampleFormat::I32 => build!(i32, |s| s as f32 / 2147483648.0),
        _ => Err(cpal::ErrorKind::UnsupportedConfig.into()),
    }?;
    stream.play()?;
    Ok(OpenStream {
        _stream: stream,
        rate: config.sample_rate,
        lost,
    })
}

/// Pulls interleaved stereo at the device's own rate from `fill`.
pub fn open_output<F>(device: &Device, make_fill: impl FnOnce(u32) -> F) -> OpenResult
where
    F: FnMut(&mut [f32]) + Send + 'static,
{
    let supported = device.default_output_config()?;
    let mut config: StreamConfig = supported.config();
    config.buffer_size = buffer(config.sample_rate / 100);
    let channels = config.channels as usize;
    let mut fill = make_fill(config.sample_rate);
    let lost = Arc::new(AtomicBool::new(false));
    // Large enough for any callback; longer ones are served in parts.
    let mut stereo = vec![0.0f32; 4096];
    let mut raised = false;

    macro_rules! build {
        ($sample:ty, $scale:expr) => {
            device.build_output_stream(
                config,
                move |data: &mut [$sample], _: &_| {
                    raise_once(&mut raised);
                    for part in data.chunks_mut(stereo.len() / 2 * channels) {
                        let frames = part.len() / channels;
                        let stereo = &mut stereo[..frames * 2];
                        stereo.fill(0.0);
                        fill(stereo);
                        for (to, from) in
                            part.chunks_exact_mut(channels).zip(stereo.chunks_exact(2))
                        {
                            if let [only] = to {
                                *only = $scale((from[0] + from[1]) * 0.5);
                            } else {
                                to[0] = $scale(from[0]);
                                to[1] = $scale(from[1]);
                            }
                        }
                    }
                },
                on_error(&lost),
                None,
            )
        };
    }
    let stream = match supported.sample_format() {
        SampleFormat::F32 => build!(f32, |s| s),
        SampleFormat::I16 => build!(i16, |s: f32| (s * 32767.0) as i16),
        SampleFormat::I32 => build!(i32, |s: f32| (s as f64 * 2147483647.0) as i32),
        _ => Err(cpal::ErrorKind::UnsupportedConfig.into()),
    }?;
    stream.play()?;
    Ok(OpenStream {
        _stream: stream,
        rate: config.sample_rate,
        lost,
    })
}
