//! Which programs record from which microphones. Windows keeps the same kind of session for them as
//! for those that play.

use super::program::{path_of, Names};
use crate::mixer::Listener;
use windows::{
    core::{Interface, Result},
    Win32::{
        Media::Audio::{
            eCapture, AudioSessionStateActive, IAudioSessionControl2, IAudioSessionManager2,
            IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
        },
    },
};

/// Every program that is recording right now, except this one.
pub fn listeners() -> Vec<Listener> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        find().unwrap_or_default()
    }
}

unsafe fn find() -> Result<Vec<Listener>> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let microphones = devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)?;
    let mut names = Names::default();
    let mut found = Vec::new();
    for index in 0..microphones.GetCount()? {
        // One microphone that does not answer must not hide the others.
        if let Ok(microphone) = microphones.Item(index) {
            let _ = listen_in(&microphone, &mut names, &mut found);
        }
    }
    Ok(found)
}

unsafe fn listen_in(
    microphone: &IMMDevice,
    names: &mut Names,
    found: &mut Vec<Listener>,
) -> Result<()> {
    let id = microphone.GetId()?;
    let device = id.to_string().unwrap_or_default();
    CoTaskMemFree(Some(id.0 as *const _));
    let manager: IAudioSessionManager2 = microphone.Activate(CLSCTX_ALL, None)?;
    let sessions = manager.GetSessionEnumerator()?;
    for index in 0..sessions.GetCount()? {
        let session: IAudioSessionControl2 = sessions.GetSession(index)?.cast()?;
        let process = session.GetProcessId().unwrap_or(0);
        if process == 0
            || process == std::process::id()
            || session.GetState() != Ok(AudioSessionStateActive)
        {
            continue;
        }
        // Parts of Windows listen for voice commands, and nobody waits for sounds there.
        let Some(path) = path_of(process).filter(|path| !path.contains(r":\Windows\")) else {
            continue;
        };
        let listener = Listener {
            program: names.of(&path),
            path: path.to_lowercase(),
            device: device.clone(),
        };
        if !found.contains(&listener) {
            found.push(listener);
        }
    }
    Ok(())
}
