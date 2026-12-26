//! Restarts the Windows audio service, which reads effect settings only when it starts.

use std::{
    io,
    mem::size_of,
    ptr::{null, null_mut},
    thread::sleep,
    time::{Duration, Instant},
};
use windows_sys::{core::PCWSTR, w, Win32::System::Services::*};

const PATIENCE: Duration = Duration::from_secs(20);

struct Handle(SC_HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseServiceHandle(self.0) };
    }
}

fn check(handle: SC_HANDLE) -> io::Result<Handle> {
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    Ok(Handle(handle))
}

/// Stops the audio service and whatever depends on it, then starts all of it again.
pub fn restart_audio() -> io::Result<()> {
    unsafe {
        let manager = check(OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT))?;
        let audio = open(&manager, w!("Audiosrv"))?;
        let dependents = running_dependents(&audio)?;
        for name in &dependents {
            // A dependent that refuses to stop also blocks the audio service, which reports it.
            if let Ok(service) = open(&manager, name.as_ptr()) {
                let _ = stop(&service);
            }
        }
        let stopped = stop(&audio);
        let started = start(&audio);
        for name in dependents.iter().rev() {
            if let Ok(service) = open(&manager, name.as_ptr()) {
                let _ = start(&service);
            }
        }
        stopped.and(started)
    }
}

unsafe fn open(manager: &Handle, name: PCWSTR) -> io::Result<Handle> {
    check(OpenServiceW(
        manager.0,
        name,
        SERVICE_QUERY_STATUS | SERVICE_START | SERVICE_STOP | SERVICE_ENUMERATE_DEPENDENTS,
    ))
}

unsafe fn running_dependents(service: &Handle) -> io::Result<Vec<Vec<u16>>> {
    let (mut needed, mut count) = (0, 0);
    EnumDependentServicesW(
        service.0,
        SERVICE_ACTIVE,
        null_mut(),
        0,
        &mut needed,
        &mut count,
    );
    if needed == 0 {
        return Ok(Vec::new());
    }
    // `u64` elements give the buffer the alignment the structs need.
    let mut buffer = vec![0u64; (needed as usize).div_ceil(size_of::<u64>())];
    let entries = buffer.as_mut_ptr() as *mut ENUM_SERVICE_STATUSW;
    if EnumDependentServicesW(
        service.0,
        SERVICE_ACTIVE,
        entries,
        needed,
        &mut needed,
        &mut count,
    ) == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok((0..count as usize)
        .map(|index| {
            let name = (*entries.add(index)).lpServiceName;
            let length = (0..).take_while(|i| *name.add(*i) != 0).count();
            std::slice::from_raw_parts(name, length + 1).to_vec()
        })
        .collect())
}

unsafe fn stop(service: &Handle) -> io::Result<()> {
    let before = status(service)?;
    if before.dwCurrentState == SERVICE_STOPPED {
        return Ok(());
    }
    let mut ignored = std::mem::zeroed();
    if ControlService(service.0, SERVICE_CONTROL_STOP, &mut ignored) == 0 {
        return Err(io::Error::last_os_error());
    }
    // Another service may start it again before we notice it stopped, hence the process id.
    wait_until(service, |now| {
        now.dwCurrentState == SERVICE_STOPPED || now.dwProcessId != before.dwProcessId
    })
}

unsafe fn start(service: &Handle) -> io::Result<()> {
    if StartServiceW(service.0, 0, null()) == 0
        && status(service)?.dwCurrentState == SERVICE_STOPPED
    {
        return Err(io::Error::last_os_error());
    }
    wait_until(service, |now| now.dwCurrentState == SERVICE_RUNNING)
}

unsafe fn status(service: &Handle) -> io::Result<SERVICE_STATUS_PROCESS> {
    let mut status: SERVICE_STATUS_PROCESS = std::mem::zeroed();
    let mut needed = 0;
    if QueryServiceStatusEx(
        service.0,
        SC_STATUS_PROCESS_INFO,
        &mut status as *mut _ as *mut u8,
        size_of::<SERVICE_STATUS_PROCESS>() as u32,
        &mut needed,
    ) == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(status)
}

unsafe fn wait_until(
    service: &Handle,
    done: impl Fn(&SERVICE_STATUS_PROCESS) -> bool,
) -> io::Result<()> {
    let deadline = Instant::now() + PATIENCE;
    while !done(&status(service)?) {
        if Instant::now() > deadline {
            return Err(io::Error::from(io::ErrorKind::TimedOut));
        }
        sleep(Duration::from_millis(20));
    }
    Ok(())
}
