//! Per-device registry settings that tell Windows which effects to load.

use crate::CLSID;
use std::io;
use winreg::{enums::*, RegKey};

const CAPTURE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture";
const BACKUP: &str = r"SOFTWARE\Yapdeck\Devices";

/// `PKEY_FX_EndpointEffectClsid`: the one effect applied to everything the device records.
const ENDPOINT_EFFECT: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7";
/// `PKEY_CompositeFX_EndpointEffectClsid`: the same, as a list. Wins over the single value.
const ENDPOINT_EFFECTS: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},15";
/// `PKEY_EFX_ProcessingModes_Supported_For_Streaming`
const ENDPOINT_MODES: &str = "{d3993a3f-99c2-4402-b5ec-a92a0367664b},7";
/// `PKEY_AudioEndpoint_Disable_SysFx`: set when "audio enhancements" are switched off.
const DISABLE_EFFECTS: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
/// `AUDIO_SIGNALPROCESSINGMODE_DEFAULT`
const MODE_DEFAULT: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";

const TOUCHED: [&str; 4] = [
    ENDPOINT_EFFECT,
    ENDPOINT_EFFECTS,
    ENDPOINT_MODES,
    DISABLE_EFFECTS,
];

fn machine() -> RegKey {
    RegKey::predef(HKEY_LOCAL_MACHINE)
}

fn effects_path(endpoint: &str) -> String {
    format!(r"{CAPTURE}\{endpoint}\FxProperties")
}

pub fn is_attached(endpoint: &str) -> bool {
    machine()
        .open_subkey(effects_path(endpoint))
        .is_ok_and(|key| {
            references_us(&key, ENDPOINT_EFFECT) || references_us(&key, ENDPOINT_EFFECTS)
        })
}

pub fn list_attached() -> Vec<String> {
    let Ok(capture) = machine().open_subkey(CAPTURE) else {
        return Vec::new();
    };
    capture
        .enum_keys()
        .flatten()
        .filter(|endpoint| is_attached(endpoint))
        .collect()
}

pub(crate) fn attach(endpoint: &str) -> io::Result<()> {
    if is_attached(endpoint) {
        return Ok(());
    }
    if machine()
        .open_subkey(format!(r"{CAPTURE}\{endpoint}"))
        .is_err()
    {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let key = open_effects(endpoint)?;
    back_up(endpoint, &key)?;

    let list: Option<Vec<String>> = key.get_value(ENDPOINT_EFFECTS).ok();
    let single: Option<String> = key.get_value(ENDPOINT_EFFECT).ok();
    match (list, single.filter(|clsid| !is_nil(clsid))) {
        // Other vendors' effects stay in place and run before ours.
        (Some(mut list), _) if !list.is_empty() => {
            list.push(CLSID.to_owned());
            key.set_value(ENDPOINT_EFFECTS, &list)?;
        }
        (_, Some(existing)) => {
            key.set_value(ENDPOINT_EFFECTS, &vec![existing, CLSID.to_owned()])?;
        }
        _ => key.set_value(ENDPOINT_EFFECT, &CLSID)?,
    }

    let mut modes: Vec<String> = key.get_value(ENDPOINT_MODES).unwrap_or_default();
    if !modes
        .iter()
        .any(|mode| mode.eq_ignore_ascii_case(MODE_DEFAULT))
    {
        modes.push(MODE_DEFAULT.to_owned());
        key.set_value(ENDPOINT_MODES, &modes)?;
    }
    if key.get_raw_value(DISABLE_EFFECTS).is_ok() {
        key.set_value(DISABLE_EFFECTS, &0u32)?;
    }
    Ok(())
}

pub(crate) fn detach(endpoint: &str) -> io::Result<()> {
    let key = open_effects(endpoint)?;
    let saved = machine().open_subkey(format!(r"{BACKUP}\{endpoint}"));
    for name in TOUCHED {
        let original = saved.as_ref().ok().and_then(|s| s.get_raw_value(name).ok());
        match original {
            Some(value) => key.set_raw_value(name, &value)?,
            None => ignore_missing(key.delete_value(name))?,
        }
    }
    ignore_missing(machine().delete_subkey_all(format!(r"{BACKUP}\{endpoint}")))
}

/// Saves the values we are about to change. Never overwrites an older copy: that one holds the
/// true original if an earlier removal was interrupted.
fn back_up(endpoint: &str, effects: &RegKey) -> io::Result<()> {
    let path = format!(r"{BACKUP}\{endpoint}");
    if machine().open_subkey(&path).is_ok() {
        return Ok(());
    }
    let (saved, _) = machine().create_subkey(path)?;
    for name in TOUCHED {
        if let Ok(value) = effects.get_raw_value(name) {
            saved.set_raw_value(name, &value)?;
        }
    }
    Ok(())
}

/// Windows normally creates this key itself. Administrators may write values but not add keys.
fn open_effects(endpoint: &str) -> io::Result<RegKey> {
    machine().open_subkey_with_flags(effects_path(endpoint), KEY_READ | KEY_SET_VALUE)
}

fn references_us(key: &RegKey, name: &str) -> bool {
    let list: Vec<String> = match key.get_value(name) {
        Ok(list) => list,
        Err(_) => key
            .get_value(name)
            .map(|one: String| vec![one])
            .unwrap_or_default(),
    };
    list.iter().any(|clsid| clsid.eq_ignore_ascii_case(CLSID))
}

fn is_nil(clsid: &str) -> bool {
    clsid.chars().all(|c| matches!(c, '{' | '}' | '-' | '0'))
}

pub(crate) fn ignore_missing(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}
