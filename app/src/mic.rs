//! Sound devices, and whether sounds and effects reach other programs.

use crate::{
    app::App,
    error::{AppError, Result},
    model::{Route, Settings},
    util::lock,
};
use serde::Serialize;
use std::sync::Mutex;
use tauri::AppHandle;
use yapdeck_engine::{list_devices, DeviceList};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct MicStatus {
    pub supported: bool,
    pub attached: bool,
    pub outdated: bool,
    /// Whether it sits where no program can skip it.
    pub everywhere: bool,
    pub live: bool,
}

/// What other programs get from the chosen microphone.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum MicCheck {
    /// Your sounds and effects.
    Works,
    /// Your sounds and effects, unless the program asks Windows for the plain microphone.
    Partly,
    /// Only the microphone itself: Windows leaves the component out.
    Ignored,
    /// Nothing: it is unplugged, switched off or not allowed.
    Closed,
}

/// A program that records while nothing of ours gets to it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Bypass {
    pub program: String,
    /// For which there are instructions.
    pub discord: bool,
    /// The microphone it uses, if it is not the chosen one.
    pub microphone: Option<Microphone>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Microphone {
    pub id: String,
    pub name: String,
}

/// What was last learned from the system, because asking takes tens of milliseconds.
#[derive(Default)]
pub struct Mic {
    devices: Mutex<DeviceList>,
    component: Mutex<MicStatus>,
    #[cfg(windows)]
    section: Mutex<Option<yapdeck_bus::Section>>,
}

impl Mic {
    pub fn devices(&self) -> DeviceList {
        lock(&self.devices).clone()
    }
}

impl App {
    /// Looks at the system's devices again. Slow: never call it on the main thread.
    pub fn refresh_devices(&self) {
        let devices = list_devices();
        // First, so that whoever finds devices can also trust what is known about the microphone.
        self.refresh_mic();
        let changed = std::mem::replace(&mut *lock(&self.mic.devices), devices.clone()) != devices;
        if changed {
            self.announce_devices();
        }
        // The virtual cable may have appeared or gone.
        self.apply_audio_settings();
    }

    /// Checks whether the chosen microphone has the component.
    pub fn refresh_mic(&self) -> MicStatus {
        let input = self.settings().input;
        let fresh = component::inspect(&self.handle, input.as_deref());
        let changed = std::mem::replace(&mut *lock(&self.mic.component), fresh) != fresh;
        if changed {
            self.announce_mic();
        }
        self.mic_status()
    }

    pub fn mic_status(&self) -> MicStatus {
        MicStatus {
            live: self.is_live(|| self.engine.levels().capturing),
            ..*lock(&self.mic.component)
        }
    }

    /// Whether some program is recording, so that others can hear us. `capturing` says whether the
    /// engine is getting microphone audio, which settles it for every route but the direct one.
    #[cfg(windows)]
    pub fn is_live(&self, capturing: impl FnOnce() -> bool) -> bool {
        /// Recording programs move the heartbeat every few milliseconds.
        const RECENT_MS: u64 = 500;
        if self.settings().route != Route::Direct {
            return capturing();
        }
        let mut section = lock(&self.mic.section);
        if section.is_none() {
            *section = yapdeck_bus::Section::open();
        }
        let now = yapdeck_bus::now_ms();
        section.as_ref().is_some_and(|section| {
            section.slots.iter().any(|slot| {
                let beat = slot.heartbeat.load(std::sync::atomic::Ordering::Relaxed);
                slot.is_live(now) && now.saturating_sub(beat) < RECENT_MS
            })
        })
    }

    #[cfg(not(windows))]
    pub fn is_live(&self, capturing: impl FnOnce() -> bool) -> bool {
        capturing()
    }

    /// Whether playing to others leads anywhere.
    pub fn reaches_others(&self) -> bool {
        let settings = self.settings();
        match settings.route {
            Route::Direct => lock(&self.mic.component).attached,
            Route::Virtual => self.cable(&settings).is_some(),
            Route::Off => false,
        }
    }

    /// The virtual cable to play into: the chosen one, our own, or any.
    pub fn cable(&self, settings: &Settings) -> Option<String> {
        if settings.virtual_output.is_some() {
            return settings.virtual_output.clone();
        }
        let devices = lock(&self.mic.devices);
        let cables = || devices.outputs.iter().filter(|device| device.is_virtual);
        cables()
            .find(|device| device.name.contains("Yapdeck"))
            .or_else(|| cables().next())
            .map(|device| device.id.clone())
    }

    /// Installs the component on the chosen microphone or, on macOS, the virtual microphone. Shows
    /// the system's permission prompt and waits for it.
    pub fn attach_mic(&self) -> Result<MicStatus> {
        component::attach(&self.handle, self.settings().input.as_deref())?;
        self.refresh_devices();
        Ok(self.mic_status())
    }

    /// Records from the chosen microphone for a moment to see what other programs get from it.
    pub fn check_mic(&self) -> MicCheck {
        component::check(self.settings().input.as_deref())
    }

    /// The program to tell the user about when somebody records and gets nothing from us. Asks the
    /// system: never call it on the main thread.
    #[cfg(windows)]
    pub fn find_bypass(&self) -> Option<Bypass> {
        let settings = self.settings();
        let status = self.mic_status();
        if settings.route != Route::Direct || !status.attached || status.live {
            return None;
        }
        fn system_id(id: Option<&str>) -> Option<String> {
            yapdeck_engine::raw_id(id, yapdeck_engine::Direction::Input)
        }
        let ours = system_id(settings.input.as_deref())?;
        let listeners = crate::mixer::listeners();
        // The one that skips us matters more than one that uses another microphone, and calls more
        // than anything else.
        let listener = listeners
            .iter()
            .min_by_key(|listener| (listener.device != ours, !listener.path.contains("discord")))?;
        let microphone = if listener.device == ours {
            None
        } else {
            let inputs = self.mic.devices().inputs;
            let theirs = inputs
                .into_iter()
                .find(|input| system_id(Some(&input.id)).as_ref() == Some(&listener.device))?;
            Some(Microphone {
                id: theirs.id,
                name: theirs.name,
            })
        };
        // Its audio runs in a helper with a name that says nothing to anybody.
        let discord = listener.path.contains("discord");
        let program = if discord {
            "Discord"
        } else {
            &listener.program
        };
        // It may have started a moment ago, before its audio reached us.
        std::thread::sleep(std::time::Duration::from_millis(700));
        (!self.mic_status().live).then(|| Bypass {
            program: program.to_owned(),
            discord,
            microphone,
        })
    }

    #[cfg(not(windows))]
    pub fn find_bypass(&self) -> Option<Bypass> {
        None
    }

    pub fn detach_mic(&self) -> Result<MicStatus> {
        component::detach()?;
        self.refresh_devices();
        Ok(self.mic_status())
    }
}

#[cfg(windows)]
mod component {
    use super::*;
    use std::path::PathBuf;
    use yapdeck_engine::{raw_id, Direction};
    use yapdeck_mic_setup::{
        endpoint_guid, is_attached, is_current, is_for_all, probe, run_elevated, Outcome, Probe,
        INCOMPATIBLE,
    };

    /// Next to the program both when installed and in a cargo target folder.
    fn library() -> Result<PathBuf> {
        let library = std::env::current_exe()?.with_file_name("yapdeck_apo.dll");
        if library.exists() {
            Ok(library)
        } else {
            Err(AppError::new("io", "yapdeck_apo.dll is missing"))
        }
    }

    pub fn inspect(_: &AppHandle, input: Option<&str>) -> MicStatus {
        let device = raw_id(input, Direction::Input);
        let endpoint = device.as_deref().map(endpoint_guid);
        let attached = endpoint.is_some_and(is_attached);
        MicStatus {
            supported: true,
            attached,
            outdated: attached && !is_current(),
            everywhere: endpoint.is_some_and(is_for_all),
            live: false,
        }
    }

    pub fn attach(_: &AppHandle, input: Option<&str>) -> Result<()> {
        let device = raw_id(input, Direction::Input).ok_or_else(AppError::not_found)?;
        let library = library()?;
        let library = library
            .to_str()
            .ok_or_else(|| AppError::unsupported("the program's folder name"))?;
        elevated(&["attach", library, endpoint_guid(&device)])
    }

    pub fn detach() -> Result<()> {
        elevated(&["uninstall"])
    }

    pub fn check(input: Option<&str>) -> MicCheck {
        let result = raw_id(input, Direction::Input).map(|id| probe(endpoint_guid(&id)));
        match result {
            Some(Probe::Works) => MicCheck::Works,
            Some(Probe::NotUnprocessed) => MicCheck::Partly,
            // Chats are what it is for, so a microphone that leaves them out does not work.
            Some(Probe::Ignored | Probe::NotInCalls) => MicCheck::Ignored,
            Some(Probe::Closed) | None => MicCheck::Closed,
        }
    }

    fn elevated(arguments: &[&str]) -> Result<()> {
        match run_elevated(arguments)? {
            Outcome::Done => Ok(()),
            Outcome::Declined => Err(AppError::declined()),
            Outcome::Failed(INCOMPATIBLE) => Err(AppError::incompatible()),
            Outcome::Failed(code) => Err(std::io::Error::from_raw_os_error(code).into()),
        }
    }
}

#[cfg(target_os = "macos")]
mod component {
    use super::*;
    use crate::driver;
    use std::{thread::sleep, time::Duration};
    use tauri::Manager;

    /// How long the sound system takes to come back with or without the driver.
    const RELOADING: Duration = Duration::from_secs(3);

    /// `supported` stays false: only the virtual microphone can be installed.
    pub fn inspect(handle: &AppHandle, _: Option<&str>) -> MicStatus {
        let attached = driver::is_installed();
        let resources = handle.path().resource_dir();
        MicStatus {
            attached,
            outdated: attached && resources.is_ok_and(|folder| !driver::is_current(&folder)),
            ..MicStatus::default()
        }
    }

    pub fn attach(handle: &AppHandle, _: Option<&str>) -> Result<()> {
        let resources = handle.path().resource_dir().map_err(AppError::other)?;
        driver::install(&resources)?;
        sleep(RELOADING);
        Ok(())
    }

    pub fn detach() -> Result<()> {
        driver::remove()?;
        sleep(RELOADING);
        Ok(())
    }

    pub fn check(_: Option<&str>) -> MicCheck {
        MicCheck::Works
    }
}

#[cfg(target_os = "linux")]
mod component {
    use super::*;

    pub fn inspect(_: &AppHandle, _: Option<&str>) -> MicStatus {
        MicStatus::default()
    }

    pub fn attach(_: &AppHandle, _: Option<&str>) -> Result<()> {
        Err(AppError::unsupported("this system"))
    }

    pub fn detach() -> Result<()> {
        Err(AppError::unsupported("this system"))
    }

    pub fn check(_: Option<&str>) -> MicCheck {
        MicCheck::Works
    }
}

/// Calls [`App::refresh_devices`] when a device is plugged in, removed or made the default.
#[cfg(windows)]
pub fn watch_devices(handle: AppHandle) {
    use std::{sync::mpsc::channel, time::Duration};
    use windows::Win32::{
        Foundation::PROPERTYKEY,
        Media::Audio::{
            EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
            IMMNotificationClient_Impl, MMDeviceEnumerator, DEVICE_STATE,
        },
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
    };
    use windows_core::{implement, PCWSTR};

    #[implement(IMMNotificationClient)]
    struct Client(std::sync::mpsc::Sender<()>);

    impl Client_Impl {
        fn changed(&self) -> windows_core::Result<()> {
            let _ = self.0.send(());
            Ok(())
        }
    }

    impl IMMNotificationClient_Impl for Client_Impl {
        fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows_core::Result<()> {
            self.changed()
        }
        fn OnDeviceAdded(&self, _: &PCWSTR) -> windows_core::Result<()> {
            self.changed()
        }
        fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows_core::Result<()> {
            self.changed()
        }
        fn OnDefaultDeviceChanged(
            &self,
            _: EDataFlow,
            _: ERole,
            _: &PCWSTR,
        ) -> windows_core::Result<()> {
            self.changed()
        }
        // Mostly volume changes.
        fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows_core::Result<()> {
            Ok(())
        }
    }

    std::thread::spawn(move || {
        let (tx, rx) = channel();
        let client: IMMNotificationClient = Client(tx).into();
        let enumerator = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL)
                .and_then(|enumerator| {
                    enumerator.RegisterEndpointNotificationCallback(&client)?;
                    Ok(enumerator)
                })
        };
        // The first look also happens here, so that starting up does not wait for it.
        crate::app::with(&handle, |app| app.refresh_devices());
        let Ok(_enumerator) = enumerator else {
            return;
        };
        while rx.recv().is_ok() {
            // One plugged-in headset causes a dozen notifications.
            while rx.recv_timeout(Duration::from_millis(400)).is_ok() {}
            crate::app::with(&handle, |app| app.refresh_devices());
        }
    });
}

/// Elsewhere there is no common notification, so devices are read again while the window is open.
#[cfg(not(windows))]
pub fn watch_devices(handle: AppHandle) {
    std::thread::spawn(move || {
        #[cfg(target_os = "linux")]
        if let Err(error) = crate::cable::create() {
            crate::app::with(&handle, |app| app.problem("cable", error.to_string()));
        }
        crate::app::with(&handle, |app| app.refresh_devices());
    });
}
