//! Windows keeps a session with its own volume for every program that plays something. All of them
//! are looked after by one thread, because their COM objects should not wander between threads.

mod capture;
mod output;
mod program;

use super::{Master, MixerView, Program};
use crate::{
    app,
    error::{AppError, Result},
    util::lock,
};
use capture::Capture;
use output::OutputPolicy;
pub use program::icon;
use program::{family_heads, path_of, Names};
use std::{
    collections::HashMap,
    ptr::null,
    sync::{
        mpsc::{channel, sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender},
        Mutex,
    },
    time::{Duration, Instant},
};
use tauri::AppHandle;
use windows::{
    core::{Interface, Result as WinResult},
    Win32::{
        Foundation::S_OK,
        Media::Audio::{
            eConsole, eRender, AudioSessionStateActive, AudioSessionStateExpired,
            Endpoints::{IAudioEndpointVolume, IAudioMeterInformation},
            IAudioSessionControl2, IAudioSessionManager2, IMMDevice, IMMDeviceEnumerator,
            ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
        },
        System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
    },
};

/// Programs come and go; this is how soon the list notices.
const REFRESH: Duration = Duration::from_secs(1);
/// Stands for the system's own beeps, which belong to no program.
const SYSTEM: &str = "system";

type Reply<T> = SyncSender<T>;

enum Request {
    View(Reply<MixerView>),
    Volume(String, f32),
    Muted(String, bool),
    Master(Option<f32>, Option<bool>),
    Output(String, Option<String>, Reply<Result<()>>),
    Share(AppHandle, String, Option<f32>, Reply<Result<()>>),
}

#[derive(Default)]
pub struct Desk {
    worker: Mutex<Option<Sender<Request>>>,
}

impl Desk {
    fn send(&self, request: Request) {
        let mut worker = lock(&self.worker);
        let worker = worker.get_or_insert_with(|| {
            let (tx, rx) = channel();
            std::thread::spawn(move || run(rx));
            tx
        });
        // Fails only if the thread is gone, and then the answer is missing as well.
        let _ = worker.send(request);
    }

    fn ask<T>(&self, request: impl FnOnce(Reply<T>) -> Request) -> Option<T> {
        let (tx, rx) = sync_channel(1);
        self.send(request(tx));
        rx.recv().ok()
    }

    pub fn view(&self, _: &AppHandle) -> MixerView {
        self.ask(Request::View).unwrap_or_default()
    }

    pub fn set_volume(&self, id: &str, volume: f32) {
        self.send(Request::Volume(id.to_owned(), volume));
    }

    pub fn set_muted(&self, id: &str, muted: bool) {
        self.send(Request::Muted(id.to_owned(), muted));
    }

    pub fn set_master(&self, volume: Option<f32>, muted: Option<bool>) {
        self.send(Request::Master(volume, muted));
    }

    pub fn set_output(&self, id: &str, output: Option<String>) -> Result<()> {
        self.ask(|reply| Request::Output(id.to_owned(), output, reply))
            .unwrap_or_else(|| Err(AppError::other("the mixer stopped")))
    }

    pub fn share(&self, handle: &AppHandle, id: &str, level: Option<f32>) -> Result<()> {
        self.ask(|reply| Request::Share(handle.clone(), id.to_owned(), level, reply))
            .unwrap_or_else(|| Err(AppError::other("the mixer stopped")))
    }
}

fn run(inbox: Receiver<Request>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let Ok(devices) = (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else {
        return;
    };
    let mut worker = Worker {
        devices,
        policy: OutputPolicy::new(),
        names: Names::default(),
        master: None,
        sessions: Vec::new(),
        shares: HashMap::new(),
        refreshed: None,
    };
    loop {
        let wait = if worker.shares.is_empty() {
            Duration::from_secs(3600)
        } else {
            REFRESH
        };
        match inbox.recv_timeout(wait) {
            Ok(request) => worker.serve(request),
            Err(RecvTimeoutError::Timeout) if worker.shares.is_empty() => {
                // Nobody has looked for an hour.
                worker.sessions.clear();
                worker.master = None;
                worker.refreshed = None;
            }
            // A shared program may have been restarted.
            Err(RecvTimeoutError::Timeout) => worker.refresh(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

struct Session {
    /// Path of the program in lower case, or [`SYSTEM`].
    program: String,
    process: u32,
    control: IAudioSessionControl2,
    volume: ISimpleAudioVolume,
    meter: IAudioMeterInformation,
}

impl Session {
    unsafe fn state(&self) -> (bool, f32, bool) {
        (
            self.control.GetState() == Ok(AudioSessionStateActive),
            self.volume.GetMasterVolume().unwrap_or(1.0),
            self.volume.GetMute().is_ok_and(|muted| muted.as_bool()),
        )
    }
}

/// A program that others hear.
struct Shared {
    handle: AppHandle,
    level: f32,
    captures: HashMap<u32, Capture>,
}

struct Worker {
    devices: IMMDeviceEnumerator,
    policy: Option<OutputPolicy>,
    names: Names,
    master: Option<(IAudioEndpointVolume, IAudioMeterInformation)>,
    sessions: Vec<Session>,
    shares: HashMap<String, Shared>,
    refreshed: Option<Instant>,
}

impl Worker {
    fn serve(&mut self, request: Request) {
        match request {
            Request::View(reply) => {
                if self.refreshed.is_none_or(|at| at.elapsed() > REFRESH) {
                    self.refresh();
                }
                let _ = reply.send(self.view());
            }
            Request::Volume(id, volume) => {
                for session in self.sessions_of(&id) {
                    let _ = unsafe { session.volume.SetMasterVolume(volume, null()) };
                }
                self.tune_shares();
            }
            Request::Muted(id, muted) => {
                for session in self.sessions_of(&id) {
                    let _ = unsafe { session.volume.SetMute(muted, null()) };
                }
            }
            Request::Master(volume, muted) => {
                if let Some((control, _)) = &self.master {
                    unsafe {
                        if let Some(volume) = volume {
                            let _ = control.SetMasterVolumeLevelScalar(volume, null());
                        }
                        if let Some(muted) = muted {
                            let _ = control.SetMute(muted, null());
                        }
                    }
                }
            }
            Request::Output(id, output, reply) => {
                let _ = reply.send(self.set_output(&id, output.as_deref()));
            }
            Request::Share(handle, id, level, reply) => {
                let _ = reply.send(self.share(handle, id, level));
            }
        }
    }

    fn sessions_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Session> {
        self.sessions
            .iter()
            .filter(move |session| session.program == id)
    }

    fn refresh(&mut self) {
        self.refreshed = Some(Instant::now());
        self.sessions = unsafe { self.find_sessions() }.unwrap_or_default();
        self.master = unsafe { self.find_master() }.ok();
        self.follow_shares();
    }

    unsafe fn find_master(&self) -> WinResult<(IAudioEndpointVolume, IAudioMeterInformation)> {
        let device = self.devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        Ok((
            device.Activate(CLSCTX_ALL, None)?,
            device.Activate(CLSCTX_ALL, None)?,
        ))
    }

    unsafe fn find_sessions(&self) -> WinResult<Vec<Session>> {
        let devices = self
            .devices
            .EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let mut found = Vec::new();
        for at in 0..devices.GetCount()? {
            // A device that is just being unplugged must not empty the whole list.
            let _ = devices
                .Item(at)
                .and_then(|device| add_sessions(&device, &mut found));
        }
        Ok(found)
    }

    fn view(&mut self) -> MixerView {
        let mut programs: Vec<Program> = Vec::new();
        for session in &self.sessions {
            let (active, volume, muted) = unsafe { session.state() };
            let level = unsafe { session.meter.GetPeakValue() }.unwrap_or(0.0);
            let known = programs.iter_mut().find(|it| it.id == session.program);
            let Some(program) = known else {
                let output = self.policy.as_ref().and_then(|p| p.get(session.process));
                programs.push(Program {
                    id: session.program.clone(),
                    name: self.names.of(&session.program),
                    volume,
                    muted,
                    level,
                    active,
                    output,
                    shared: self.shares.get(&session.program).map(|it| it.level),
                });
                continue;
            };
            // A session in use says more than one a program left behind.
            if active && !program.active {
                (program.volume, program.muted) = (volume, muted);
            }
            program.active |= active;
            program.level = program.level.max(level);
        }
        programs.sort_by_key(|program| (program.id == SYSTEM, program.name.to_lowercase()));
        MixerView {
            supported: true,
            master: self.master.as_ref().map(|(control, meter)| unsafe {
                Master {
                    volume: control.GetMasterVolumeLevelScalar().unwrap_or(1.0),
                    muted: control.GetMute().is_ok_and(|muted| muted.as_bool()),
                    level: meter.GetPeakValue().unwrap_or(0.0),
                }
            }),
            programs,
        }
    }

    fn set_output(&mut self, id: &str, output: Option<&str>) -> Result<()> {
        let policy = self
            .policy
            .as_ref()
            .ok_or_else(|| AppError::unsupported("this version of Windows"))?;
        let mut processes: Vec<u32> = self.sessions_of(id).map(|it| it.process).collect();
        processes.sort_unstable();
        processes.dedup();
        for process in processes {
            policy.set(process, output).map_err(AppError::other)?;
        }
        // Programs move over by opening a new session.
        self.refreshed = None;
        Ok(())
    }

    fn share(&mut self, handle: AppHandle, id: String, level: Option<f32>) -> Result<()> {
        let Some(level) = level else {
            self.shares.remove(&id);
            return Ok(());
        };
        if let Some(shared) = self.shares.get_mut(&id) {
            shared.level = level;
            self.tune_shares();
            return Ok(());
        }
        let shared = Shared {
            handle,
            level,
            captures: HashMap::new(),
        };
        self.shares.insert(id.clone(), shared);
        let result = self.follow_share(&id, &family_heads());
        if result.is_err() {
            self.shares.remove(&id);
        }
        self.tune_shares();
        result
    }

    /// Records exactly the copies of each shared program that are running now.
    fn follow_shares(&mut self) {
        if self.shares.is_empty() {
            return;
        }
        let heads = family_heads();
        for id in self.shares.keys().cloned().collect::<Vec<_>>() {
            // Tried again a second later, so a failure needs no message.
            let _ = self.follow_share(&id, &heads);
        }
        self.tune_shares();
    }

    fn follow_share(&mut self, id: &str, heads: &HashMap<u32, u32>) -> Result<()> {
        let wanted: Vec<u32> = self
            .sessions_of(id)
            .map(|session| *heads.get(&session.process).unwrap_or(&session.process))
            .collect();
        let Some(shared) = self.shares.get_mut(id) else {
            return Ok(());
        };
        shared
            .captures
            .retain(|process, capture| wanted.contains(process) && capture.is_running());
        for process in wanted {
            if shared.captures.contains_key(&process) {
                continue;
            }
            let (ring, share) = app::with(&shared.handle, |app| app.engine.share(0.0));
            let capture = Capture::start(process, ring, share)?;
            shared.captures.insert(process, capture);
        }
        Ok(())
    }

    /// What is recorded has already been through the program's volume. Undoing that keeps the two
    /// apart: turning a program down for yourself does not turn it down for others.
    fn tune_shares(&self) {
        for (id, shared) in &self.shares {
            let volume = self
                .sessions_of(id)
                .map(|session| unsafe { session.state() })
                .max_by_key(|(active, ..)| *active)
                .map_or(1.0, |(_, volume, _)| volume);
            for capture in shared.captures.values() {
                capture.set_gain(shared.level / volume.max(0.02));
            }
        }
    }
}

unsafe fn add_sessions(device: &IMMDevice, found: &mut Vec<Session>) -> WinResult<()> {
    let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
    let sessions = manager.GetSessionEnumerator()?;
    for at in 0..sessions.GetCount()? {
        let Ok(control) = sessions
            .GetSession(at)
            .and_then(|it| it.cast::<IAudioSessionControl2>())
        else {
            continue;
        };
        let process = control.GetProcessId().unwrap_or(0);
        if control.GetState() == Ok(AudioSessionStateExpired) || process == std::process::id() {
            continue;
        }
        let program = if control.IsSystemSoundsSession() == S_OK {
            Some(SYSTEM.to_owned())
        } else {
            path_of(process).map(|path| path.to_lowercase())
        };
        if let Some(program) = program {
            found.push(Session {
                program,
                process,
                volume: control.cast()?,
                meter: control.cast()?,
                control,
            });
        }
    }
    Ok(())
}
