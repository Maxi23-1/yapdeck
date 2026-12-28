//! Windows keeps a session with its own volume for every program that plays something. All of them
//! are looked after by one thread, because their COM objects should not wander between threads.
//!
//! No session goes above 100%. For more, or for effects, Yapdeck takes a program over: it turns the
//! program down until it cannot be heard, records it, and plays the result in its place. See
//! [`guard`] for how the volume comes back whatever happens.

mod capture;
mod guard;
mod listeners;
mod output;
mod program;

use super::{Master, MixerView, Program, ProgramEffect};
use crate::{
    app,
    error::{AppError, Result},
    util::lock,
};
use capture::{Capture, Order};
use guard::Ledger;
pub use guard::{keep_watch, stand_guard};
pub use listeners::listeners;
use output::OutputPolicy;
use program::{family_heads, path_of, Names};
pub use program::{icon, processes};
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
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CLSCTX_ALL, COINIT_MULTITHREADED,
        },
    },
};
use yapdeck_dsp::Chain;
use yapdeck_engine::{LiveOutput, Share, RATE};

/// Programs come and go; this is how soon the list notices.
const REFRESH: Duration = Duration::from_secs(1);
/// Queue kept for an app on its way to others, in seconds. Windows delivers it every 10 ms.
const DELAY: f32 = 0.025;
/// Stands for the system's own beeps, which belong to no program.
const SYSTEM: &str = "system";
/// The volume of a program that Yapdeck plays in its place: 60 dB down. Not zero, because then there
/// would be nothing to record.
const HIDDEN: f32 = 0.001;

type Reply<T> = SyncSender<T>;

enum Request {
    View(Reply<MixerView>),
    Volume(AppHandle, String, f32),
    Muted(String, bool),
    Master(Option<f32>, Option<bool>),
    Output(String, Option<String>, Reply<Result<()>>),
    Share(AppHandle, String, Option<f32>, Reply<Result<()>>),
    Effect(AppHandle, String, Option<ProgramEffect>, Reply<Result<()>>),
    Wake,
    Close(Reply<()>),
}

#[derive(Default)]
pub struct Desk {
    worker: Mutex<Option<Sender<Request>>>,
}

impl Desk {
    /// Finishes what an earlier run could not: giving programs their volume back.
    pub fn wake(&self, handle: &AppHandle) {
        if !Ledger::open(handle).is_empty() {
            self.send(handle, Request::Wake);
        }
    }

    /// Gives every program its own sound back.
    pub fn close(&self) {
        let worker = lock(&self.worker).take();
        if let Some(worker) = worker {
            let (tx, rx) = sync_channel(1);
            let _ = worker.send(Request::Close(tx));
            let _ = rx.recv_timeout(Duration::from_secs(2));
        }
    }

    fn send(&self, handle: &AppHandle, request: Request) {
        let mut worker = lock(&self.worker);
        let worker = worker.get_or_insert_with(|| {
            let (tx, rx) = channel();
            let ledger = Ledger::open(handle);
            std::thread::spawn(move || run(rx, ledger));
            tx
        });
        // Fails only if the thread is gone, and then the answer is missing as well.
        let _ = worker.send(request);
    }

    fn ask<T>(&self, handle: &AppHandle, request: impl FnOnce(Reply<T>) -> Request) -> Option<T> {
        let (tx, rx) = sync_channel(1);
        self.send(handle, request(tx));
        rx.recv().ok()
    }

    pub fn view(&self, handle: &AppHandle) -> MixerView {
        self.ask(handle, Request::View).unwrap_or_default()
    }

    pub fn set_volume(&self, handle: &AppHandle, id: &str, volume: f32) {
        self.send(
            handle,
            Request::Volume(handle.clone(), id.to_owned(), volume),
        );
    }

    pub fn set_muted(&self, handle: &AppHandle, id: &str, muted: bool) {
        self.send(handle, Request::Muted(id.to_owned(), muted));
    }

    pub fn set_master(&self, handle: &AppHandle, volume: Option<f32>, muted: Option<bool>) {
        self.send(handle, Request::Master(volume, muted));
    }

    pub fn set_output(&self, handle: &AppHandle, id: &str, output: Option<String>) -> Result<()> {
        self.ask(handle, |reply| {
            Request::Output(id.to_owned(), output, reply)
        })
        .unwrap_or_else(|| Err(AppError::other("the mixer stopped")))
    }

    pub fn share(&self, handle: &AppHandle, id: &str, level: Option<f32>) -> Result<()> {
        self.ask(handle, |reply| {
            Request::Share(handle.clone(), id.to_owned(), level, reply)
        })
        .unwrap_or_else(|| Err(AppError::other("the mixer stopped")))
    }

    pub fn set_effect(
        &self,
        handle: &AppHandle,
        id: &str,
        effect: Option<ProgramEffect>,
    ) -> Result<()> {
        self.ask(handle, |reply| {
            Request::Effect(handle.clone(), id.to_owned(), effect, reply)
        })
        .unwrap_or_else(|| Err(AppError::other("the mixer stopped")))
    }
}

fn run(inbox: Receiver<Request>, ledger: Ledger) {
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
        taps: HashMap::new(),
        ledger,
        refreshed: None,
    };
    loop {
        let wait = if worker.is_idle() {
            Duration::from_secs(3600)
        } else {
            REFRESH
        };
        match inbox.recv_timeout(wait) {
            Ok(Request::Close(reply)) => {
                worker.close();
                let _ = reply.send(());
                return;
            }
            Ok(request) => worker.serve(request),
            Err(RecvTimeoutError::Timeout) if worker.is_idle() => {
                // Nobody has looked for an hour.
                worker.sessions.clear();
                worker.master = None;
                worker.refreshed = None;
            }
            // A program may have been restarted.
            Err(RecvTimeoutError::Timeout) => worker.refresh(),
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

struct Session {
    /// Path of the program in lower case, or [`SYSTEM`].
    program: String,
    process: u32,
    /// Where it plays, as Windows calls the device. Many programs have a setting of their own.
    device: String,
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

/// A program whose audio passes through Yapdeck.
struct Tap {
    handle: AppHandle,
    /// How loud others hear it, if they do.
    shared: Option<f32>,
    /// How loud you hear it, if Yapdeck plays it instead of the program itself.
    own: Option<f32>,
    effect: Option<ProgramEffect>,
    copies: HashMap<u32, Instance>,
    /// When its volume was last set. While a fader moves nothing is handed back yet.
    touched: Instant,
}

/// One running copy of a program.
struct Instance {
    capture: Capture,
    share: Option<Share>,
    speaker: Option<(LiveOutput, Option<String>)>,
    /// What it goes through now.
    effect: Option<ProgramEffect>,
}

impl Tap {
    fn new(handle: AppHandle) -> Self {
        Self {
            handle,
            shared: None,
            own: None,
            effect: None,
            copies: HashMap::new(),
            touched: Instant::now(),
        }
    }

    fn needs_own(&self) -> bool {
        self.effect.is_some() || self.own.is_some_and(|volume| volume > 1.0)
    }
}

impl Instance {
    /// Connects and disconnects until it does what the tap says. `output` is where the program plays.
    fn follow(&mut self, tap: &Wanted, output: Option<&str>) -> Result<()> {
        if self.effect != tap.effect {
            for order in changes(self.effect.as_ref(), tap.effect.as_ref()) {
                self.capture.order(order);
            }
            self.effect = tap.effect.clone();
        }
        match (tap.shared, &self.share) {
            (Some(level), Some(share)) => share.set_gain(level),
            (Some(level), None) => {
                let (ring, share) = app::with(&tap.handle, |app| app.engine.share(level, DELAY));
                self.capture.order(Order::Share(Some(ring)));
                self.share = Some(share);
            }
            (None, Some(_)) => {
                self.capture.order(Order::Share(None));
                self.share = None;
            }
            (None, None) => {}
        }
        let wrong = |(speaker, device): &(LiveOutput, Option<String>)| {
            tap.own.is_none() || speaker.is_lost() || device.as_deref() != output
        };
        if self.speaker.as_ref().is_some_and(wrong) {
            self.capture.order(Order::Play(None));
            self.speaker = None;
        }
        if let Some(volume) = tap.own {
            if self.speaker.is_none() {
                let (ring, speaker) = LiveOutput::open(output)
                    .ok_or_else(|| AppError::other("the output cannot be opened"))?;
                self.capture.order(Order::Play(Some(ring)));
                self.speaker = Some((speaker, output.map(str::to_owned)));
            }
            if let Some((speaker, _)) = &self.speaker {
                speaker.set_gain(volume);
            }
        }
        Ok(())
    }
}

/// What a recording has to be told so that it sounds like `new`. Effects that are there already only
/// change their settings, which is smooth.
fn changes(old: Option<&ProgramEffect>, new: Option<&ProgramEffect>) -> Vec<Order> {
    let Some(new) = new else {
        return vec![Order::Effect(None), Order::Pace(1.0, 0.0)];
    };
    let mut orders = Vec::new();
    let (speed, pitch) = new.pace();
    if old.is_none_or(|old| old.pace() != (speed, pitch)) {
        orders.push(Order::Pace(speed, pitch));
    }
    let effects = new.effects();
    let before = old.map(ProgramEffect::effects).unwrap_or_default();
    let is_same =
        before.len() == effects.len() && before.iter().zip(&effects).all(|(a, b)| a.kind == b.kind);
    if !is_same {
        let chains = Chain::stereo(RATE as f32, &effects);
        orders.push(Order::Effect(Some(Box::new(chains))));
        return orders;
    }
    for (at, (old, new)) in before.iter().zip(effects).enumerate() {
        for (id, value) in new.params {
            if old.params.get(&id) != Some(&value) {
                orders.push(Order::Param(at, id, value));
            }
        }
        if old.enabled != new.enabled {
            orders.push(Order::Enabled(at, new.enabled));
        }
    }
    orders
}

/// The part of a [`Tap`] that its copies follow.
struct Wanted {
    handle: AppHandle,
    shared: Option<f32>,
    own: Option<f32>,
    effect: Option<ProgramEffect>,
}

struct Worker {
    devices: IMMDeviceEnumerator,
    policy: Option<OutputPolicy>,
    names: Names,
    master: Option<(IAudioEndpointVolume, IAudioMeterInformation)>,
    sessions: Vec<Session>,
    taps: HashMap<String, Tap>,
    ledger: Ledger,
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
            Request::Volume(handle, id, volume) => {
                // Without a way to record it, the program is at least as loud as it can be.
                if self.set_volume(handle, &id, volume).is_err() {
                    self.release(&id, 1.0);
                }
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
                let _ = reply.send(self.share(handle, &id, level));
            }
            Request::Effect(handle, id, effect, reply) => {
                let _ = reply.send(self.set_effect(handle, &id, effect));
            }
            Request::Wake => self.refresh(),
            Request::Close(_) => {}
        }
    }

    fn sessions_of<'a>(&'a self, id: &'a str) -> impl Iterator<Item = &'a Session> {
        self.sessions
            .iter()
            .filter(move |session| session.program == id)
    }

    fn refresh(&mut self) {
        self.refreshed = Some(Instant::now());
        self.sessions = unsafe { find_sessions(&self.devices) }.unwrap_or_default();
        self.master = unsafe { self.find_master() }.ok();
        self.settle();
    }

    fn is_idle(&self) -> bool {
        self.taps.is_empty() && self.ledger.is_empty()
    }

    unsafe fn find_master(&self) -> WinResult<(IAudioEndpointVolume, IAudioMeterInformation)> {
        let device = self.devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        Ok((
            device.Activate(CLSCTX_ALL, None)?,
            device.Activate(CLSCTX_ALL, None)?,
        ))
    }

    fn view(&mut self) -> MixerView {
        let mut programs: Vec<Program> = Vec::new();
        for session in &self.sessions {
            let (active, volume, muted) = unsafe { session.state() };
            // Measured before the volume.
            let level = unsafe { session.meter.GetPeakValue() }.unwrap_or(0.0) * volume;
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
                    shared: None,
                    effect: None,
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
        for program in &mut programs {
            let Some(tap) = self.taps.get(&program.id) else {
                continue;
            };
            program.shared = tap.shared;
            program.effect = tap.effect.clone();
            if let Some(volume) = tap.own {
                program.level = (program.level / HIDDEN * volume).min(1.0);
                program.volume = volume;
            }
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

    fn volume_of(&self, id: &str) -> f32 {
        self.sessions_of(id)
            .map(|session| unsafe { session.state() })
            .max_by_key(|(active, ..)| *active)
            .map_or(1.0, |(_, volume, _)| volume)
    }

    fn set_system_volume(&self, id: &str, volume: f32) {
        for session in self.sessions_of(id) {
            let _ = unsafe { session.volume.SetMasterVolume(volume, null()) };
        }
    }

    fn set_volume(&mut self, handle: AppHandle, id: &str, volume: f32) -> Result<()> {
        if let Some(tap) = self.taps.get_mut(id).filter(|tap| tap.own.is_some()) {
            tap.own = Some(volume);
            tap.touched = Instant::now();
            for (speaker, _) in tap.copies.values().filter_map(|it| it.speaker.as_ref()) {
                speaker.set_gain(volume);
            }
            return Ok(());
        }
        if volume > 1.0 {
            self.take_over(handle, id, volume)
        } else {
            self.set_system_volume(id, volume);
            self.follow(id)
        }
    }

    fn set_effect(
        &mut self,
        handle: AppHandle,
        id: &str,
        effect: Option<ProgramEffect>,
    ) -> Result<()> {
        if let Some(tap) = self.taps.get_mut(id).filter(|tap| tap.own.is_some()) {
            tap.effect = effect;
            tap.touched = Instant::now();
            return self.follow(id);
        }
        if effect.is_none() {
            return Ok(());
        }
        let volume = self.volume_of(id);
        let tap = self.taps.entry(id.to_owned());
        tap.or_insert_with(|| Tap::new(handle.clone())).effect = effect;
        let result = self.take_over(handle, id, volume);
        if result.is_err() {
            self.release(id, volume);
        }
        result
    }

    /// Plays a program in its place. The program goes quiet only once its replacement runs.
    fn take_over(&mut self, handle: AppHandle, id: &str, volume: f32) -> Result<()> {
        if self.sessions_of(id).next().is_none() {
            return Err(AppError::not_found());
        }
        let before = self.volume_of(id);
        let tap = self.taps.entry(id.to_owned());
        let tap = tap.or_insert_with(|| Tap::new(handle));
        tap.own = Some(volume);
        tap.touched = Instant::now();
        self.follow(id)?;
        self.ledger.note(id, before.max(HIDDEN * 2.0));
        keep_watch(self.ledger.path());
        self.set_system_volume(id, HIDDEN);
        self.tell_volumes(id);
        Ok(())
    }

    /// Gives a program its own sound back, at this volume.
    fn release(&mut self, id: &str, volume: f32) {
        let was_own = self.taps.get_mut(id).is_some_and(|tap| {
            tap.effect = None;
            tap.own.take().is_some()
        });
        if was_own {
            self.set_system_volume(id, volume.min(1.0));
            // One that has closed gets its volume back when it returns.
            if self.sessions_of(id).next().is_some() {
                self.ledger.clear(id);
            }
        }
        if self.taps.get(id).is_some_and(|tap| tap.shared.is_none()) {
            self.taps.remove(id);
        } else {
            let _ = self.follow(id);
        }
    }

    fn close(&mut self) {
        for id in self.taps.keys().cloned().collect::<Vec<_>>() {
            let volume = self.taps[&id].own.unwrap_or(1.0);
            self.release(&id, volume);
        }
    }

    fn share(&mut self, handle: AppHandle, id: &str, level: Option<f32>) -> Result<()> {
        if level.is_none() && !self.taps.contains_key(id) {
            return Ok(());
        }
        let tap = self.taps.entry(id.to_owned());
        let tap = tap.or_insert_with(|| Tap::new(handle));
        let before = std::mem::replace(&mut tap.shared, level);
        let result = self.follow(id);
        if result.is_err() {
            self.taps
                .entry(id.to_owned())
                .and_modify(|tap| tap.shared = before);
        }
        self.taps
            .retain(|_, tap| tap.shared.is_some() || tap.own.is_some());
        result
    }

    /// Runs every second while there is something to look after.
    fn settle(&mut self) {
        let ids: Vec<String> = self.taps.keys().cloned().collect();
        for id in ids {
            let tap = &self.taps[&id];
            if tap.own.is_some() && !tap.needs_own() && tap.touched.elapsed() > REFRESH {
                let volume = tap.own.unwrap_or(1.0);
                self.release(&id, volume);
                continue;
            }
            // Tried again a second later, so a failure needs no message.
            let plays = self.follow(&id).is_ok();
            if let Some(volume) = self.taps[&id].own {
                // It may have opened another session, with a volume of its own. And while Yapdeck
                // cannot play it, for lack of a device for example, the program does it again.
                self.set_system_volume(&id, if plays { HIDDEN } else { volume.min(1.0) });
                self.tell_volumes(&id);
            }
        }
        // What an earlier run left behind, as soon as the program plays something again.
        for (id, volume) in self.ledger.all() {
            if !self.taps.contains_key(&id) && self.sessions_of(&id).next().is_some() {
                self.set_system_volume(&id, volume);
                self.ledger.clear(&id);
            }
        }
    }

    /// Records exactly the copies of a program that are running now, and sends them where the tap
    /// says.
    fn follow(&mut self, id: &str) -> Result<()> {
        let Some(tap) = self.taps.get(id) else {
            return Ok(());
        };
        let wanted = Wanted {
            handle: tap.handle.clone(),
            shared: tap.shared,
            own: tap.own,
            effect: tap.effect.clone(),
        };
        let known = |process: u32| tap.copies.contains_key(&process);
        // Only needed for a process that has not been seen, and it looks at every one there is.
        let is_new = self.sessions_of(id).any(|session| !known(session.process));
        let heads = if is_new {
            family_heads()
        } else {
            HashMap::new()
        };
        // Each running copy, and the device it plays on. A session in use says more than an old one.
        let mut copies: HashMap<u32, (bool, &str)> = HashMap::new();
        for session in self.sessions_of(id) {
            let head = *heads.get(&session.process).unwrap_or(&session.process);
            let (active, ..) = unsafe { session.state() };
            let place = copies.entry(head).or_insert((active, &session.device));
            if active && !place.0 {
                *place = (active, &session.device);
            }
        }
        let devices = app::with(&wanted.handle, |app| app.mic.devices());
        let copies: HashMap<u32, Option<String>> = copies
            .into_iter()
            .map(|(head, (_, device))| {
                let known = devices.outputs.iter().find(|it| it.id.ends_with(device));
                (head, known.map(|device| device.id.clone()))
            })
            .collect();
        let Some(tap) = self.taps.get_mut(id) else {
            return Ok(());
        };
        tap.copies
            .retain(|process, copy| copies.contains_key(process) && copy.capture.is_running());
        for (head, output) in &copies {
            if !tap.copies.contains_key(head) {
                let copy = Instance {
                    capture: Capture::start(*head)?,
                    share: None,
                    speaker: None,
                    effect: None,
                };
                tap.copies.insert(*head, copy);
            }
            if let Some(copy) = tap.copies.get_mut(head) {
                copy.follow(&wanted, output.as_deref())?;
            }
        }
        self.tell_volumes(id);
        Ok(())
    }

    fn tell_volumes(&self, id: &str) {
        if let Some(tap) = self.taps.get(id) {
            let volume = self.volume_of(id);
            for copy in tap.copies.values() {
                copy.capture.set_volume(volume);
            }
        }
    }
}

/// Sets the volume of a program that is running, without the thread above. False if it is not.
unsafe fn set_volume_once(id: &str, volume: f32) -> WinResult<bool> {
    let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
    let sessions = find_sessions(&devices)?;
    let mut found = false;
    for session in sessions.iter().filter(|session| session.program == id) {
        session.volume.SetMasterVolume(volume, null())?;
        found = true;
    }
    Ok(found)
}

unsafe fn find_sessions(devices: &IMMDeviceEnumerator) -> WinResult<Vec<Session>> {
    let devices = devices.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
    let mut found = Vec::new();
    for at in 0..devices.GetCount()? {
        // A device that is just being unplugged must not empty the whole list.
        let _ = devices
            .Item(at)
            .and_then(|device| add_sessions(&device, &mut found));
    }
    Ok(found)
}

unsafe fn add_sessions(device: &IMMDevice, found: &mut Vec<Session>) -> WinResult<()> {
    let manager: IAudioSessionManager2 = device.Activate(CLSCTX_ALL, None)?;
    let id = device.GetId()?;
    let device = id.to_string();
    CoTaskMemFree(Some(id.0 as *const _));
    let device = device.unwrap_or_default();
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
                device: device.clone(),
                volume: control.cast()?,
                meter: control.cast()?,
                control,
            });
        }
    }
    Ok(())
}
