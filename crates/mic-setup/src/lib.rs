//! Attaches the microphone component to a capture device and restores the device afterwards.
//!
//! Reading the state needs no rights. Changing it needs administrator rights, so the app starts
//! itself again elevated with [`FLAG`] and [`run_from_args`] does the work in that process.

#![cfg(windows)]

mod device;
mod elevate;
mod registration;
mod service;

pub use device::{is_attached, list_attached};
pub use elevate::{run_elevated, Outcome};
pub use registration::{installed_library, is_current};

use std::{io, path::Path};

/// First argument that turns the executable into the elevated helper.
pub const FLAG: &str = "--mic-setup";

/// `{7B0E5B0A-4C1D-4E57-9E0B-59415044454B}`, the component's class id.
pub(crate) const CLSID: &str = "{7B0E5B0A-4C1D-4E57-9E0B-59415044454B}";

/// The registry names a capture device by the last part of its Windows device id.
pub fn endpoint_guid(device_id: &str) -> &str {
    device_id.rsplit('.').next().unwrap_or(device_id)
}

/// Installs or updates the component and attaches it to `endpoint`, detaching any other device.
pub fn attach(library: &Path, endpoint: &str) -> io::Result<()> {
    registration::install(library)?;
    for other in list_attached().iter().filter(|other| *other != endpoint) {
        device::detach(other)?;
    }
    device::attach(endpoint)?;
    service::restart_audio()?;
    registration::remove_old_libraries();
    Ok(())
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
    let result = match (args.get(2).map(String::as_str), args.get(3), args.get(4)) {
        (Some("attach"), Some(library), Some(endpoint)) => attach(Path::new(library), endpoint),
        (Some("uninstall"), None, None) => uninstall(),
        (Some("restart-audio"), None, None) => service::restart_audio(),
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
