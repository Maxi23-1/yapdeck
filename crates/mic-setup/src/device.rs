//! Per-device registry settings that tell Windows which effects to load.
//!
//! Windows has several places for an effect, and not every driver honours all of them. [`Place`]
//! lists them from best to worst, and the setup tries one after the other.

use crate::CLSID;
use std::{io, ptr::null_mut};
use windows_sys::Win32::System::Registry::{
    RegCreateKeyExW, HKEY, HKEY_LOCAL_MACHINE as MACHINE, REG_OPTION_BACKUP_RESTORE,
};
use winreg::{enums::*, RegKey};

const CAPTURE: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture";
const BACKUP: &str = r"SOFTWARE\Yapdeck\Devices";
/// Marks a copy that holds every value in [`TOUCHED`]. Yapdeck 0.1 saved only [`TOUCHED_BEFORE`].
const COMPLETE: &str = "Complete";

/// `PKEY_AudioEndpoint_Disable_SysFx`: set when "audio enhancements" are switched off.
const DISABLE_EFFECTS: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";
/// `AUDIO_SIGNALPROCESSINGMODE_DEFAULT`
const MODE_DEFAULT: &str = "{C18E2F7E-933D-4965-B7D1-1EEF228D2AF3}";

/// `PKEY_FX_PreMixEffectClsid` and `PKEY_FX_PostMixEffectClsid`, from before Windows 8.1. Read only
/// when none of the newer values exist.
const LEGACY_FIRST: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},1";
const LEGACY_LAST: &str = "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},2";

/// The values of one kind of effect.
struct Values {
    /// `PKEY_FX_*EffectClsid`: a single effect.
    single: &'static str,
    /// `PKEY_CompositeFX_*EffectClsid`: a list. Wins over the single value.
    list: &'static str,
    /// `PKEY_*_ProcessingModes_Supported_For_Streaming`
    modes: &'static str,
}

const ENDPOINT: Values = Values {
    single: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},7",
    list: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},15",
    modes: "{d3993a3f-99c2-4402-b5ec-a92a0367664b},7",
};
const MODE: Values = Values {
    single: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},6",
    list: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},14",
    modes: "{d3993a3f-99c2-4402-b5ec-a92a0367664b},6",
};
const STREAM: Values = Values {
    single: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},5",
    list: "{d04e05a6-594b-4fb6-a80d-01af5eed7d1d},13",
    modes: "{d3993a3f-99c2-4402-b5ec-a92a0367664b},5",
};

const TOUCHED: [&str; 12] = [
    ENDPOINT.single,
    ENDPOINT.list,
    ENDPOINT.modes,
    DISABLE_EFFECTS,
    MODE.single,
    MODE.list,
    MODE.modes,
    STREAM.single,
    STREAM.list,
    STREAM.modes,
    LEGACY_FIRST,
    LEGACY_LAST,
];
const TOUCHED_BEFORE: &[&str] = TOUCHED.split_at(4).0;

/// Where in the microphone's path the component sits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Once, on everything the device records. The only one that also reaches programs that ask
    /// Windows for the microphone without any processing, such as Discord with "Bypass System Audio
    /// Input Processing" on.
    Endpoint,
    /// The same, but before the effects of others. Some of those do not let anything run after them.
    EndpointFirst,
    /// Once for each processing mode.
    Mode,
    /// Once for each program that records.
    Stream,
    /// The way of Windows 7. Other vendors' newer effects are off while it is in use.
    Legacy,
}

impl Place {
    pub const ALL: [Place; 5] = [
        Place::Endpoint,
        Place::EndpointFirst,
        Place::Mode,
        Place::Stream,
        Place::Legacy,
    ];

    /// Whether programs that want the microphone without any processing can be reached from here.
    pub fn is_for_all(self) -> bool {
        matches!(self, Place::Endpoint | Place::EndpointFirst)
    }

    /// Whether Windows leaves this place out for programs that want no processing.
    pub fn is_skippable(self) -> bool {
        matches!(self, Place::Mode | Place::Stream)
    }

    fn values(self) -> Option<&'static Values> {
        match self {
            Place::Endpoint | Place::EndpointFirst => Some(&ENDPOINT),
            Place::Mode => Some(&MODE),
            Place::Stream => Some(&STREAM),
            Place::Legacy => None,
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|place| format!("{place:?}").eq_ignore_ascii_case(name))
    }
}

fn machine() -> RegKey {
    RegKey::predef(HKEY_LOCAL_MACHINE)
}

fn effects_path(endpoint: &str) -> String {
    format!(r"{CAPTURE}\{endpoint}\FxProperties")
}

fn read_place(key: &RegKey) -> Option<Place> {
    let list: Vec<String> = key.get_value(ENDPOINT.list).unwrap_or_default();
    if list.len() > 1 && list[0].eq_ignore_ascii_case(CLSID) {
        return Some(Place::EndpointFirst);
    }
    Place::ALL.into_iter().find(|place| match place.values() {
        Some(values) => references_us(key, values.single) || references_us(key, values.list),
        None => references_us(key, LEGACY_LAST),
    })
}

/// Whether another vendor's effect sits where ours goes best. Expects a device without ours.
pub(crate) fn is_shared(endpoint: &str) -> bool {
    let Ok(key) = machine().open_subkey(effects_path(endpoint)) else {
        return false;
    };
    let list: Vec<String> = key.get_value(ENDPOINT.list).unwrap_or_default();
    let single: String = key.get_value(ENDPOINT.single).unwrap_or_default();
    !list.is_empty() || !is_nil(&single)
}

/// Where the component sits on this device, if it does.
pub fn place_of(endpoint: &str) -> Option<Place> {
    read_place(&machine().open_subkey(effects_path(endpoint)).ok()?)
}

pub fn is_attached(endpoint: &str) -> bool {
    place_of(endpoint).is_some()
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

/// Expects a device without the component, see [`detach`].
pub(crate) fn attach(endpoint: &str, place: Place) -> io::Result<()> {
    if machine()
        .open_subkey(format!(r"{CAPTURE}\{endpoint}"))
        .is_err()
    {
        return Err(io::Error::from(io::ErrorKind::NotFound));
    }
    let key = open_effects(endpoint)?;
    back_up(endpoint, &key)?;
    write_place(&key, place)
}

fn write_place(key: &RegKey, place: Place) -> io::Result<()> {
    match place.values() {
        Some(values) => {
            let list: Option<Vec<String>> = key.get_value(values.list).ok();
            let single: Option<String> = key.get_value(values.single).ok();
            match (list, single.filter(|clsid| !is_nil(clsid))) {
                // Other vendors' effects stay in place.
                (Some(list), _) if !list.is_empty() => {
                    key.set_value(values.list, &join(list, place))?;
                }
                (_, Some(existing)) => {
                    key.set_value(values.list, &join(vec![existing], place))?;
                }
                _ => key.set_value(values.single, &CLSID)?,
            }
            let mut modes: Vec<String> = key.get_value(values.modes).unwrap_or_default();
            if !modes
                .iter()
                .any(|mode| mode.eq_ignore_ascii_case(MODE_DEFAULT))
            {
                modes.push(MODE_DEFAULT.to_owned());
                key.set_value(values.modes, &modes)?;
            }
        }
        None => {
            for values in [&ENDPOINT, &MODE, &STREAM] {
                for name in [values.single, values.list, values.modes] {
                    ignore_missing(key.delete_value(name))?;
                }
            }
            key.set_value(LEGACY_LAST, &CLSID)?;
        }
    }
    if key.get_raw_value(DISABLE_EFFECTS).is_ok() {
        key.set_value(DISABLE_EFFECTS, &0u32)?;
    }
    Ok(())
}

fn join(mut list: Vec<String>, place: Place) -> Vec<String> {
    let at = match place {
        Place::EndpointFirst => 0,
        _ => list.len(),
    };
    list.insert(at, CLSID.to_owned());
    list
}

/// Puts the device back as it was. Does nothing to one that was never touched.
pub(crate) fn detach(endpoint: &str) -> io::Result<()> {
    let path = format!(r"{BACKUP}\{endpoint}");
    let saved = machine().open_subkey(&path).ok();
    if saved.is_none() && !is_attached(endpoint) {
        return Ok(());
    }
    let key = open_effects(endpoint)?;
    match saved {
        Some(saved) => restore(&key, &saved)?,
        None => remove_us(&key)?,
    }
    ignore_missing(machine().delete_subkey_all(path))
}

fn restore(key: &RegKey, saved: &RegKey) -> io::Result<()> {
    let names = if saved.get_raw_value(COMPLETE).is_ok() {
        &TOUCHED[..]
    } else {
        TOUCHED_BEFORE
    };
    for name in names {
        match saved.get_raw_value(name) {
            Ok(value) => key.set_raw_value(name, &value)?,
            Err(_) => ignore_missing(key.delete_value(name))?,
        }
    }
    Ok(())
}

/// The best that can be done when the copy of the original values is gone.
fn remove_us(key: &RegKey) -> io::Result<()> {
    for values in [&ENDPOINT, &MODE, &STREAM] {
        if let Ok(mut list) = key.get_value::<Vec<String>, _>(values.list) {
            list.retain(|clsid| !clsid.eq_ignore_ascii_case(CLSID));
            if list.is_empty() {
                ignore_missing(key.delete_value(values.list))?;
            } else {
                key.set_value(values.list, &list)?;
            }
        }
    }
    for name in [ENDPOINT.single, MODE.single, STREAM.single, LEGACY_LAST] {
        if references_us(key, name) {
            ignore_missing(key.delete_value(name))?;
        }
    }
    Ok(())
}

/// Saves the values we are about to change. Never overwrites an older copy: that one holds the
/// true original if an earlier removal was interrupted.
fn back_up(endpoint: &str, effects: &RegKey) -> io::Result<()> {
    let path = format!(r"{BACKUP}\{endpoint}");
    if machine().open_subkey(&path).is_ok() {
        return Ok(());
    }
    let (saved, _) = machine().create_subkey(path)?;
    save(effects, &saved)
}

fn save(effects: &RegKey, saved: &RegKey) -> io::Result<()> {
    for name in TOUCHED {
        if let Ok(value) = effects.get_raw_value(name) {
            saved.set_raw_value(name, &value)?;
        }
    }
    saved.set_value(COMPLETE, &1u32)
}

/// Windows normally creates this key itself and lets administrators write to it. Some drivers leave
/// it out or keep it to themselves, so the right to restore backups steps in for those.
fn open_effects(endpoint: &str) -> io::Result<RegKey> {
    let path = effects_path(endpoint);
    machine()
        .open_subkey_with_flags(&path, KEY_READ | KEY_SET_VALUE)
        .or_else(|_| open_as_backup(&path))
}

fn open_as_backup(path: &str) -> io::Result<RegKey> {
    crate::elevate::allow_backup_access()?;
    let path: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let mut key: HKEY = null_mut();
    let status = unsafe {
        RegCreateKeyExW(
            MACHINE,
            path.as_ptr(),
            0,
            null_mut(),
            REG_OPTION_BACKUP_RESTORE,
            0,
            null_mut(),
            &mut key,
            null_mut(),
        )
    };
    if status != 0 {
        return Err(io::Error::from_raw_os_error(status as i32));
    }
    Ok(RegKey::predef(key as _))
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

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: &str = "{A29EB043-6CE2-4EE2-B38C-F58719E0D88F}";

    /// A scratch key under the current user, deleted afterwards.
    struct Scratch(String, RegKey);

    impl Scratch {
        fn new(name: &str) -> Self {
            let path = format!(r"SOFTWARE\YapdeckTest\{name}-{}", std::process::id());
            let user = RegKey::predef(HKEY_CURRENT_USER);
            let (key, _) = user.create_subkey(&path).unwrap();
            Self(path, key)
        }
        fn values(&self) -> Vec<(String, Vec<u8>)> {
            let mut all: Vec<_> = self
                .1
                .enum_values()
                .flatten()
                .map(|(name, value)| (name, value.bytes.to_vec()))
                .collect();
            all.sort();
            all
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = RegKey::predef(HKEY_CURRENT_USER).delete_subkey_all(&self.0);
        }
    }

    #[test]
    fn every_place_can_be_found_and_undone() {
        for place in Place::ALL {
            let effects = Scratch::new(&format!("fx-{place:?}"));
            let saved = Scratch::new(&format!("saved-{place:?}"));
            let key = &effects.1;
            // A vendor effect of each kind, as Realtek's driver has them.
            for values in [&ENDPOINT, &MODE, &STREAM] {
                key.set_value(values.list, &vec![OTHER.to_owned()]).unwrap();
            }
            key.set_value(DISABLE_EFFECTS, &1u32).unwrap();
            let before = effects.values();

            save(key, &saved.1).unwrap();
            assert_eq!(read_place(key), None);
            write_place(key, place).unwrap();
            assert_eq!(read_place(key), Some(place));
            if let Some(values) = place.values() {
                let list: Vec<String> = key.get_value(values.list).unwrap();
                match place {
                    Place::EndpointFirst => assert_eq!(list, [CLSID, OTHER]),
                    _ => assert_eq!(list, [OTHER, CLSID]),
                }
            }
            restore(key, &saved.1).unwrap();
            assert_eq!(effects.values(), before);

            if place != Place::Legacy {
                write_place(key, place).unwrap();
                remove_us(key).unwrap();
                let list: Vec<String> = key.get_value(place.values().unwrap().list).unwrap();
                assert_eq!(list, [OTHER]);
            }
        }
    }

    #[test]
    fn an_old_copy_leaves_alone_what_it_does_not_know() {
        let effects = Scratch::new("fx-old");
        let saved = Scratch::new("saved-old");
        let key = &effects.1;
        key.set_value(STREAM.single, &OTHER).unwrap();
        key.set_value(ENDPOINT.single, &CLSID).unwrap();
        restore(key, &saved.1).unwrap();
        assert_eq!(key.get_value::<String, _>(STREAM.single).unwrap(), OTHER);
        assert_eq!(read_place(key), None);
    }
}
