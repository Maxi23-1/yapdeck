//! What is different on Windows: finding the libraries, the graphics card and thread priorities.

use crate::{
    onnx::{place, Api, Handle, Status},
    Error,
};
use libloading::os::windows::{
    Library, LOAD_LIBRARY_SEARCH_DEFAULT_DIRS, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR,
    LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use std::{
    ffi::{c_char, c_int, c_void},
    path::Path,
    ptr::null_mut,
    thread::{Builder, JoinHandle},
};
use windows_sys::Win32::System::Threading::{
    GetCurrentThread, GetThreadPriority, SetThreadPriority,
};

/// The C++ runtime of Microsoft is next to the library, since many computers have none or an old one.
pub unsafe fn open_library(path: &Path) -> Result<libloading::Library, libloading::Error> {
    // Windows only looks next to the library if it gets a complete path.
    let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
    let flags = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_DEFAULT_DIRS;
    Library::load_with_flags(path, flags).map(Into::into)
}

/// Makes sure that this Windows has a DirectML that ONNX Runtime can use: it would not fail without
/// one, but end the program. Graphics drivers may outlive a session, so both libraries stay.
pub fn keep_directml(library: &Path) -> Result<(), Error> {
    let failed = |error: libloading::Error| Error::Network(error.to_string());
    unsafe {
        let directml = Library::load_with_flags("DirectML.dll", LOAD_LIBRARY_SEARCH_SYSTEM32)
            .map_err(failed)?;
        directml
            .get::<extern "system" fn()>(b"DMLCreateDevice1\0")
            .map_err(failed)?;
        std::mem::forget(open_library(library).map_err(failed)?);
        std::mem::forget(directml);
    }
    Ok(())
}

pub fn use_directml(api: &Api, options: Handle) -> Result<(), Error> {
    #[repr(C)]
    struct Choice {
        preference: c_int,
        filter: u32,
    }
    type GetProvider = extern "system" fn(*const c_char, u32, *mut *const *const c_void) -> Status;
    type Append = extern "system" fn(Handle, *mut Choice) -> Status;
    /// `SessionOptionsAppendExecutionProvider_DML2` in the table of DirectML.
    const APPEND: usize = 5;
    // The fastest one, for laptops that have two.
    let mut choice = Choice {
        preference: 1,
        filter: 1,
    };
    let mut table = null_mut::<*const c_void>().cast_const();
    unsafe {
        let get: GetProvider = api.function(place::GET_EXECUTION_PROVIDER_API);
        api.check(get(c"DML".as_ptr(), 0, &mut table))?;
        let append: Append = std::mem::transmute(*table.add(APPEND));
        api.check(append(options, &mut choice))
    }
}

/// Windows starts every thread with normal priority. The threads that ONNX Runtime asks for take
/// over the one of the current thread, so that work which should go unnoticed does.
pub fn share_priority(api: &Api, options: Handle) -> Result<(), Error> {
    type Worker = extern "system" fn(*mut c_void);
    type Create = extern "system" fn(*mut c_void, Worker, *mut c_void) -> *mut JoinHandle<()>;
    type Join = extern "system" fn(*mut JoinHandle<()>);

    extern "system" fn create(
        priority: *mut c_void,
        worker: Worker,
        work: *mut c_void,
    ) -> *mut JoinHandle<()> {
        let (priority, work) = (priority as isize as i32, work as usize);
        let thread = Builder::new().name("stems".into()).spawn(move || {
            unsafe { SetThreadPriority(GetCurrentThread(), priority) };
            worker(work as *mut c_void);
        });
        thread.map_or(null_mut(), |thread| Box::into_raw(Box::new(thread)))
    }

    extern "system" fn join(thread: *mut JoinHandle<()>) {
        let _ = unsafe { Box::from_raw(thread) }.join();
    }

    unsafe {
        let priority = GetThreadPriority(GetCurrentThread()) as isize as *mut c_void;
        let set_create: extern "system" fn(Handle, Create) -> Status =
            api.function(place::SESSION_OPTIONS_SET_CUSTOM_CREATE_THREAD_FN);
        let set_priority: extern "system" fn(Handle, *mut c_void) -> Status =
            api.function(place::SESSION_OPTIONS_SET_CUSTOM_THREAD_CREATION_OPTIONS);
        let set_join: extern "system" fn(Handle, Join) -> Status =
            api.function(place::SESSION_OPTIONS_SET_CUSTOM_JOIN_THREAD_FN);
        api.check(set_create(options, create))?;
        api.check(set_priority(options, priority))?;
        api.check(set_join(options, join))
    }
}
