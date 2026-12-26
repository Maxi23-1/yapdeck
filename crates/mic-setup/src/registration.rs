//! Copies the component where the audio service can read it and registers its class.

use crate::{device::ignore_missing, CLSID};
use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::Hasher,
    io,
    path::{Path, PathBuf},
};
use winreg::{enums::*, RegKey};

const PREFIX: &str = "yapdeck_mic_";

fn class_path() -> String {
    format!(r"SOFTWARE\Classes\CLSID\{CLSID}")
}

fn effect_path() -> String {
    format!(r"SOFTWARE\Classes\AudioEngine\AudioProcessingObjects\{CLSID}")
}

fn folder() -> PathBuf {
    let root = env::var_os("ProgramFiles").unwrap_or_else(|| r"C:\Program Files".into());
    PathBuf::from(root).join("Yapdeck")
}

/// The library name carries a hash of its contents, because the audio service keeps the old file
/// open while a new version is being installed.
fn target_for(bytes: &[u8]) -> PathBuf {
    let mut hasher = DefaultHasher::new();
    hasher.write(bytes);
    folder().join(format!("{PREFIX}{:016x}.dll", hasher.finish()))
}

/// The registered component, if its file is still there.
pub fn installed_library() -> Option<PathBuf> {
    let path: String = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey(format!(r"{}\InprocServer32", class_path()))
        .ok()?
        .get_value("")
        .ok()?;
    Some(PathBuf::from(path)).filter(|path| path.exists())
}

/// Whether the registered component is byte for byte the given one.
pub fn is_current(library: &Path) -> bool {
    let wanted = fs::read(library).map(|bytes| target_for(&bytes));
    matches!((wanted, installed_library()), (Ok(a), Some(b)) if a == b)
}

pub(crate) fn install(library: &Path) -> io::Result<()> {
    let bytes = fs::read(library)?;
    let target = target_for(&bytes);
    fs::create_dir_all(folder())?;
    if !target.exists() {
        fs::write(&target, &bytes)?;
    }

    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    let (class, _) = machine.create_subkey(class_path())?;
    class.set_value("", &"Yapdeck microphone")?;
    let (server, _) = class.create_subkey("InprocServer32")?;
    server.set_value("", &target.as_os_str())?;
    server.set_value("ThreadingModel", &"Both")?;

    let (effect, _) = machine.create_subkey(effect_path())?;
    effect.set_value("FriendlyName", &"Yapdeck")?;
    effect.set_value("Copyright", &"Yapdeck contributors, GPL-3.0")?;
    for (name, value) in [
        ("MajorVersion", 1u32),
        ("MinorVersion", 0),
        ("Flags", 0xE),
        ("MinInputConnections", 1),
        ("MaxInputConnections", 1),
        ("MinOutputConnections", 1),
        ("MaxOutputConnections", 1),
        ("MaxInstances", u32::MAX),
        ("NumAPOInterfaces", 1),
    ] {
        effect.set_value(name, &value)?;
    }
    effect.set_value("APOInterface0", &"{FD7F2B29-24D0-4B5C-B177-592C39F9CA10}")
}

/// Best effort: a file still in use is picked up by the next update.
pub(crate) fn remove_old_libraries() {
    let current = installed_library();
    let Ok(files) = fs::read_dir(folder()) else {
        return;
    };
    for path in files.flatten().map(|file| file.path()) {
        let ours = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with(PREFIX));
        if ours && Some(&path) != current.as_ref() {
            let _ = fs::remove_file(path);
        }
    }
}

pub(crate) fn uninstall() -> io::Result<()> {
    let machine = RegKey::predef(HKEY_LOCAL_MACHINE);
    ignore_missing(machine.delete_subkey_all(effect_path()))?;
    ignore_missing(machine.delete_subkey_all(class_path()))?;
    ignore_missing(machine.delete_subkey_all(r"SOFTWARE\Yapdeck"))?;
    remove_old_libraries();
    let _ = fs::remove_dir(folder());
    Ok(())
}
