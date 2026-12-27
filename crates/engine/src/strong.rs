//! Loads the strong noise filter, which is a library of its own. See `crates/strong`.

use crate::RATE;
use libloading::Library;
use std::{
    ffi::c_void,
    io,
    path::{Path, PathBuf},
    ptr::NonNull,
    sync::{Mutex, PoisonError},
};

const INTERFACE: u32 = 1;
pub(crate) const FRAME: usize = RATE as usize / 100;

/// Where the library is, once somebody has it, and the library once it was used.
static HOME: Mutex<(Option<PathBuf>, Option<&'static Functions>)> = Mutex::new((None, None));

struct Functions {
    open: extern "C" fn() -> *mut c_void,
    close: unsafe extern "C" fn(*mut c_void),
    delay: unsafe extern "C" fn(*const c_void) -> usize,
    limit: unsafe extern "C" fn(*mut c_void, f32),
    clean: unsafe extern "C" fn(*mut c_void, *mut f32) -> f32,
}

/// Tells where the library of the strong filter is. Until then, [`crate::NoiseMode::Strong`] fails.
pub fn set_strong_filter(library: PathBuf) {
    let mut home = HOME.lock().unwrap_or_else(PoisonError::into_inner);
    home.0 = Some(library);
}

/// Whether the library at this place can be used.
pub fn check_strong_filter(library: &Path) -> io::Result<()> {
    load(library).map(drop)
}

fn load(path: &Path) -> io::Result<(Library, Functions)> {
    let other = |error: libloading::Error| io::Error::other(error.to_string());
    unsafe {
        let library = Library::new(path).map_err(other)?;
        let interface: extern "C" fn() -> u32 =
            *library.get(b"yapdeck_strong_interface\0").map_err(other)?;
        if interface() != INTERFACE {
            return Err(io::Error::other("this noise filter is for another Yapdeck"));
        }
        let functions = Functions {
            open: *library.get(b"yapdeck_strong_open\0").map_err(other)?,
            close: *library.get(b"yapdeck_strong_close\0").map_err(other)?,
            delay: *library.get(b"yapdeck_strong_delay\0").map_err(other)?,
            limit: *library.get(b"yapdeck_strong_limit\0").map_err(other)?,
            clean: *library.get(b"yapdeck_strong_clean\0").map_err(other)?,
        };
        Ok((library, functions))
    }
}

fn functions() -> io::Result<&'static Functions> {
    let mut home = HOME.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(functions) = home.1 {
        return Ok(functions);
    }
    let path = home.0.as_deref().ok_or(io::ErrorKind::NotFound)?;
    let (library, functions) = load(path)?;
    // Once used it stays until the program ends, so the functions never go away.
    std::mem::forget(library);
    let functions = Box::leak(Box::new(functions));
    home.1 = Some(functions);
    Ok(functions)
}

pub(crate) struct Model {
    functions: &'static Functions,
    filter: NonNull<c_void>,
}

// Belongs to one thread at a time, and the model inside does not care which.
unsafe impl Send for Model {}

impl Model {
    pub fn new() -> io::Result<Self> {
        let functions = functions()?;
        let filter = NonNull::new((functions.open)())
            .ok_or_else(|| io::Error::other("the noise filter does not start"))?;
        Ok(Self { functions, filter })
    }

    pub fn delay(&self) -> usize {
        unsafe { (self.functions.delay)(self.filter.as_ptr()) }
    }

    pub fn limit(&mut self, decibels: f32) {
        unsafe { (self.functions.limit)(self.filter.as_ptr(), decibels) }
    }

    /// The ratio of voice to noise in dB, or NaN after a failure.
    pub fn clean(&mut self, frame: &mut [f32; FRAME]) -> f32 {
        unsafe { (self.functions.clean)(self.filter.as_ptr(), frame.as_mut_ptr()) }
    }
}

impl Drop for Model {
    fn drop(&mut self) {
        unsafe { (self.functions.close)(self.filter.as_ptr()) }
    }
}
