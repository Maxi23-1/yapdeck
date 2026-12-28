//! The few functions of ONNX Runtime that this needs, through its C interface.
//!
//! The library is only there once somebody downloaded it, so it is loaded by hand. Its interface is
//! a table of functions that only ever grows at the end.

use crate::{
    spectra::{INPUT, OUTPUT},
    Error,
};
use libloading::Library;
use std::{
    ffi::{c_char, c_int, c_void, CStr},
    path::Path,
    ptr::{null, null_mut},
};

#[cfg(windows)]
const LIBRARY: &str = "onnxruntime.dll";
#[cfg(target_os = "macos")]
const LIBRARY: &str = "libonnxruntime.dylib";
#[cfg(not(any(windows, target_os = "macos")))]
const LIBRARY: &str = "libonnxruntime.so";
const MODEL: &str = "scnet.onnx";

/// Of the interface. Every library since 1.23 has it.
const VERSION: u32 = 23;
const INPUT_SHAPE: [i64; 4] = [1, 4, 2049, 476];
const OUTPUT_SHAPE: [i64; 4] = [1, 16, 2049, 476];

/// Places in the table, from `onnxruntime_c_api.h`.
pub mod place {
    pub const GET_ERROR_MESSAGE: usize = 2;
    pub const CREATE_ENV: usize = 3;
    pub const DISABLE_TELEMETRY_EVENTS: usize = 6;
    pub const CREATE_SESSION: usize = 7;
    pub const RUN: usize = 9;
    pub const CREATE_SESSION_OPTIONS: usize = 10;
    #[cfg(windows)]
    pub const DISABLE_MEM_PATTERN: usize = 17;
    pub const DISABLE_CPU_MEM_ARENA: usize = 19;
    pub const SET_INTRA_OP_NUM_THREADS: usize = 24;
    pub const CREATE_TENSOR_WITH_DATA_AS_ORT_VALUE: usize = 49;
    pub const CREATE_CPU_MEMORY_INFO: usize = 69;
    pub const RELEASE_ENV: usize = 92;
    pub const RELEASE_STATUS: usize = 93;
    pub const RELEASE_MEMORY_INFO: usize = 94;
    pub const RELEASE_SESSION: usize = 95;
    pub const RELEASE_VALUE: usize = 96;
    pub const RELEASE_SESSION_OPTIONS: usize = 100;
    pub const ADD_SESSION_CONFIG_ENTRY: usize = 130;
    #[cfg(windows)]
    pub const GET_EXECUTION_PROVIDER_API: usize = 195;
    #[cfg(windows)]
    pub const SESSION_OPTIONS_SET_CUSTOM_CREATE_THREAD_FN: usize = 196;
    #[cfg(windows)]
    pub const SESSION_OPTIONS_SET_CUSTOM_THREAD_CREATION_OPTIONS: usize = 197;
    #[cfg(windows)]
    pub const SESSION_OPTIONS_SET_CUSTOM_JOIN_THREAD_FN: usize = 198;
}

const LOG_ONLY_ERRORS: c_int = 3;
const ARENA_ALLOCATOR: c_int = 1;
const DEFAULT_MEMORY: c_int = 0;
const FLOAT: c_int = 1;

pub type Handle = *mut c_void;
/// Null, or an error that has to be released.
pub type Status = *mut c_void;

/// Something of the library that is given back when it is dropped.
struct Owned {
    handle: Handle,
    release: extern "system" fn(Handle),
}

impl Drop for Owned {
    fn drop(&mut self) {
        (self.release)(self.handle);
    }
}

/// Declared in the order in which they have to go.
pub struct Session {
    session: Owned,
    memory: Owned,
    _environment: Owned,
    api: Api,
}

// It belongs to one thread at a time, and ONNX Runtime does not care which.
unsafe impl Send for Session {}

impl Session {
    pub fn on_cpu(folder: &Path, threads: usize) -> Result<Self, Error> {
        Self::open(folder, |api, options| {
            // Keeping the memory of every step for the next one makes it a little faster, but takes
            // twice as much: 2.7 GB.
            api.check(unsafe {
                api.function::<extern "system" fn(Handle) -> Status>(place::DISABLE_CPU_MEM_ARENA)(
                    options,
                )
            })?;
            api.threads(options, threads)
        })
    }

    #[cfg(not(windows))]
    pub fn on_gpu(_folder: &Path) -> Result<Self, Error> {
        Err(Error::Network("only Windows has DirectML".into()))
    }

    #[cfg(windows)]
    pub fn on_gpu(folder: &Path) -> Result<Self, Error> {
        crate::windows::keep_directml(&folder.join(LIBRARY))?;
        Self::open(folder, |api, options| {
            api.threads(options, 2)?;
            // It takes several steps together, and gets those of this network wrong.
            api.configure(options, c"ep.dml.disable_graph_fusion", c"1")?;
            api.check(unsafe {
                api.function::<extern "system" fn(Handle) -> Status>(place::DISABLE_MEM_PATTERN)(
                    options,
                )
            })?;
            crate::windows::use_directml(api, options)
        })
    }

    fn open(
        folder: &Path,
        configure: impl FnOnce(&Api, Handle) -> Result<(), Error>,
    ) -> Result<Self, Error> {
        let api = Api::load(&folder.join(LIBRARY))?;
        type CreateEnv = extern "system" fn(c_int, *const c_char, *mut Handle) -> Status;
        type Create = extern "system" fn(*mut Handle) -> Status;
        type CreateSession =
            extern "system" fn(Handle, *const c_void, Handle, *mut Handle) -> Status;
        type CreateMemory = extern "system" fn(c_int, c_int, *mut Handle) -> Status;
        type Use = extern "system" fn(Handle) -> Status;
        unsafe {
            let environment = api.create(place::RELEASE_ENV, |out| {
                api.function::<CreateEnv>(place::CREATE_ENV)(
                    LOG_ONLY_ERRORS,
                    c"yapdeck".as_ptr(),
                    out,
                )
            })?;
            api.check(api.function::<Use>(place::DISABLE_TELEMETRY_EVENTS)(
                environment.handle,
            ))?;
            let options = api.create(place::RELEASE_SESSION_OPTIONS, |out| {
                api.function::<Create>(place::CREATE_SESSION_OPTIONS)(out)
            })?;
            // Threads that wait would otherwise keep the processor busy.
            api.configure(options.handle, c"session.intra_op.allow_spinning", c"0")?;
            configure(&api, options.handle)?;
            let model = system_path(&folder.join(MODEL));
            let session = api.create(place::RELEASE_SESSION, |out| {
                api.function::<CreateSession>(place::CREATE_SESSION)(
                    environment.handle,
                    model.as_ptr().cast(),
                    options.handle,
                    out,
                )
            })?;
            let memory = api.create(place::RELEASE_MEMORY_INFO, |out| {
                api.function::<CreateMemory>(place::CREATE_CPU_MEMORY_INFO)(
                    ARENA_ALLOCATOR,
                    DEFAULT_MEMORY,
                    out,
                )
            })?;
            Ok(Self {
                session,
                memory,
                _environment: environment,
                api,
            })
        }
    }

    pub fn run(&mut self, input: &mut [f32], output: &mut [f32]) -> Result<(), Error> {
        assert!(input.len() == INPUT && output.len() == OUTPUT);
        type Run = extern "system" fn(
            Handle,
            *const c_void,
            *const *const c_char,
            *const Handle,
            usize,
            *const *const c_char,
            usize,
            *mut Handle,
        ) -> Status;
        let input = self.tensor(input, &INPUT_SHAPE)?;
        let output = self.tensor(output, &OUTPUT_SHAPE)?;
        let run: Run = unsafe { self.api.function(place::RUN) };
        // The output is given, so the numbers end up in the buffer of the caller.
        self.api.check(run(
            self.session.handle,
            null(),
            &c"spec".as_ptr(),
            &input.handle,
            1,
            &c"out".as_ptr(),
            1,
            &mut output.handle.clone(),
        ))
    }

    /// Describes `numbers`, which has to outlive the result.
    fn tensor(&self, numbers: &mut [f32], shape: &[i64; 4]) -> Result<Owned, Error> {
        type CreateTensor = extern "system" fn(
            Handle,
            *mut c_void,
            usize,
            *const i64,
            usize,
            c_int,
            *mut Handle,
        ) -> Status;
        self.api.create(place::RELEASE_VALUE, |out| unsafe {
            self.api
                .function::<CreateTensor>(place::CREATE_TENSOR_WITH_DATA_AS_ORT_VALUE)(
                self.memory.handle,
                numbers.as_mut_ptr().cast(),
                size_of_val(numbers),
                shape.as_ptr(),
                shape.len(),
                FLOAT,
                out,
            )
        })
    }
}

/// The table of functions, for as long as the library is loaded.
pub struct Api {
    table: *const *const c_void,
    _library: Library,
}

impl Api {
    fn load(path: &Path) -> Result<Self, Error> {
        #[repr(C)]
        struct Base {
            table: extern "system" fn(u32) -> *const *const c_void,
        }
        let failed = |error: libloading::Error| Error::Network(error.to_string());
        unsafe {
            let library = open_library(path).map_err(failed)?;
            let base: extern "system" fn() -> *const Base =
                *library.get(b"OrtGetApiBase\0").map_err(failed)?;
            let table = ((*base()).table)(VERSION);
            if table.is_null() {
                return Err(Error::Network("this ONNX Runtime is too old".into()));
            }
            Ok(Self {
                table,
                _library: library,
            })
        }
    }

    /// # Safety
    /// `F` is the type of the function at this place.
    pub unsafe fn function<F: Copy>(&self, place: usize) -> F {
        const { assert!(size_of::<F>() == size_of::<*const c_void>()) };
        std::mem::transmute_copy(&*self.table.add(place))
    }

    pub fn check(&self, status: Status) -> Result<(), Error> {
        if status.is_null() {
            return Ok(());
        }
        type Message = extern "system" fn(Status) -> *const c_char;
        unsafe {
            let message = self.function::<Message>(place::GET_ERROR_MESSAGE)(status);
            let message = CStr::from_ptr(message).to_string_lossy().into_owned();
            self.function::<extern "system" fn(Status)>(place::RELEASE_STATUS)(status);
            Err(Error::Network(message))
        }
    }

    fn create(
        &self,
        release: usize,
        create: impl FnOnce(*mut Handle) -> Status,
    ) -> Result<Owned, Error> {
        let mut handle = null_mut();
        self.check(create(&mut handle))?;
        let release = unsafe { self.function(release) };
        Ok(Owned { handle, release })
    }

    fn configure(&self, options: Handle, key: &CStr, value: &CStr) -> Result<(), Error> {
        type Add = extern "system" fn(Handle, *const c_char, *const c_char) -> Status;
        let add: Add = unsafe { self.function(place::ADD_SESSION_CONFIG_ENTRY) };
        self.check(add(options, key.as_ptr(), value.as_ptr()))
    }

    fn threads(&self, options: Handle, count: usize) -> Result<(), Error> {
        type Set = extern "system" fn(Handle, c_int) -> Status;
        let set: Set = unsafe { self.function(place::SET_INTRA_OP_NUM_THREADS) };
        self.check(set(options, count as c_int))?;
        #[cfg(windows)]
        crate::windows::share_priority(self, options)?;
        Ok(())
    }
}

#[cfg(windows)]
unsafe fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    crate::windows::open_library(path)
}

#[cfg(not(windows))]
unsafe fn open_library(path: &Path) -> Result<Library, libloading::Error> {
    Library::new(path)
}

/// Ends with a zero.
#[cfg(windows)]
fn system_path(path: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    path.as_os_str().encode_wide().chain([0]).collect()
}

#[cfg(not(windows))]
fn system_path(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    let mut bytes = path.as_os_str().as_bytes().to_vec();
    bytes.push(0);
    bytes
}
