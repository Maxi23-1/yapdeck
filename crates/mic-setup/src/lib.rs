//! Attaches the microphone component to a capture device and restores the device afterwards.
//!
//! Reading the state needs no rights. Changing it needs administrator rights, so the app starts
//! itself again elevated with [`FLAG`] and [`run_from_args`] does the work in that process.

#![cfg(windows)]

mod device;
mod elevate;
mod probe;
mod registration;
mod service;

pub use device::{is_attached, list_attached, Place};
pub use elevate::{run_elevated, Outcome};
pub use probe::{probe, Probe};
pub use registration::{installed_library, is_current};

use std::{io, path::Path};
use windows_sys::Win32::Foundation::ERROR_NOT_SUPPORTED;

/// First argument that turns the executable into the elevated helper.
pub const FLAG: &str = "--mic-setup";

/// `{7B0E5B0A-4C1D-4E57-9E0B-59415044454B}`, the component's class id.
pub(crate) const CLSID: &str = "{7B0E5B0A-4C1D-4E57-9E0B-59415044454B}";

/// The registry names a capture device by the last part of its Windows device id.
pub fn endpoint_guid(device_id: &str) -> &str {
    device_id.rsplit('.').next().unwrap_or(device_id)
}

/// Whether programs that ask for the microphone without any processing get the component too.
pub fn is_for_all(endpoint: &str) -> bool {
    device::place_of(endpoint).is_some_and(Place::is_for_all)
}

/// Exit code, and system error, for a microphone that ignores the component everywhere.
pub const INCOMPATIBLE: i32 = ERROR_NOT_SUPPORTED as i32;

/// How far a place gets that does not work for every program, from worse to better.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Reach {
    /// Recorders, and not chats.
    Recorders,
    /// All but the ones that ask for the microphone without processing.
    MostPrograms,
}

impl Reach {
    fn of(result: Probe) -> Option<Self> {
        match result {
            Probe::NotInCalls => Some(Self::Recorders),
            Probe::NotUnprocessed => Some(Self::MostPrograms),
            Probe::Works | Probe::Ignored | Probe::Closed => None,
        }
    }
}

/// Installs or updates the component and attaches it to `endpoint`, detaching any other device.
///
/// Drivers differ in which effects they let Windows load, so each [`Place`] is tried by recording
/// for a moment, until one works. If none does, the device is left as it was found.
pub fn attach(library: &Path, endpoint: &str) -> io::Result<()> {
    let replaced = registration::install(library)?;
    let others = list_attached().into_iter().filter(|it| it != endpoint);
    let mut changed = replaced;
    for other in others {
        device::detach(&other)?;
        changed = true;
    }

    let current = device::place_of(endpoint);
    let mut places = Place::ALL.to_vec();
    // The best of those that work for some programs and not for others.
    let mut fallback: Option<(Reach, Place)> = None;
    // Whether the microphone can be opened at all, as far as that can be told without the component.
    let opens = match current {
        None => Some(probe(endpoint) != Probe::Closed),
        Some(place) => {
            if changed {
                service::restart_audio()?;
            }
            let result = probe(endpoint);
            if result == Probe::Works {
                return finish();
            }
            if result != Probe::Closed {
                places.retain(|other| *other != place);
            }
            fallback = Reach::of(result).map(|reach| (reach, place));
            None
        }
    };

    for place in places {
        // What works for all programs but the ones that want no processing cannot be improved from
        // the other places.
        if fallback.is_some_and(|(reach, _)| reach == Reach::MostPrograms) && !place.is_for_all() {
            break;
        }
        device::detach(endpoint)?;
        if place == Place::EndpointFirst && !device::is_shared(endpoint) {
            continue;
        }
        device::attach(endpoint, place)?;
        service::restart_audio()?;
        match probe(endpoint) {
            Probe::Works => return finish(),
            // Switched off or unplugged: there is nothing to learn, and the first place is likely.
            Probe::Closed if opens == Some(false) => return finish(),
            result => {
                let found = Reach::of(result).map(|reach| (reach, place));
                if found.map(|it| it.0) > fallback.map(|it| it.0) {
                    fallback = found;
                }
            }
        }
    }

    device::detach(endpoint)?;
    if let Some((_, place)) = fallback {
        device::attach(endpoint, place)?;
        service::restart_audio()?;
        return finish();
    }
    service::restart_audio()?;
    if probe(endpoint) == Probe::Closed {
        // It does not open without the component either, so the component is not to blame.
        device::attach(endpoint, Place::Endpoint)?;
        service::restart_audio()?;
        return finish();
    }
    Err(io::Error::from_raw_os_error(INCOMPATIBLE))
}

fn finish() -> io::Result<()> {
    registration::remove_old_libraries();
    Ok(())
}

/// Attaches to one place without checking that it works, for development and support.
fn force(library: &Path, endpoint: &str, place: &str) -> io::Result<()> {
    let place =
        Place::from_name(place).ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
    registration::install(library)?;
    device::detach(endpoint)?;
    device::attach(endpoint, place)?;
    service::restart_audio()
}

/// Puts every device back as it was and removes the component.
pub fn uninstall() -> io::Result<()> {
    for endpoint in list_attached() {
        device::detach(&endpoint)?;
    }
    service::restart_audio()?;
    registration::uninstall()
}

/// Runs the helper if the process was started as one. Returns the exit code.
pub fn run_from_args(args: &[String]) -> Option<i32> {
    if args.get(1).map(String::as_str) != Some(FLAG) {
        return None;
    }
    let words: Vec<&str> = args.iter().skip(2).map(String::as_str).collect();
    let result = match words[..] {
        ["attach", library, endpoint] => attach(Path::new(library), endpoint),
        ["force", library, endpoint, place] => force(Path::new(library), endpoint, place),
        ["uninstall"] => uninstall(),
        ["restart-audio"] => service::restart_audio(),
        _ => Err(io::Error::from(io::ErrorKind::InvalidInput)),
    };
    Some(match result {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            error.raw_os_error().filter(|code| *code != 0).unwrap_or(1)
        }
    })
}
