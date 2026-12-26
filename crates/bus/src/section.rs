use crate::{Bus, MAGIC, VERSION};
use std::{mem::size_of, ops::Deref, ptr::null_mut, sync::atomic::Ordering::*};
use windows_sys::{
    w,
    Win32::{
        Foundation::{CloseHandle, LocalFree, HANDLE, INVALID_HANDLE_VALUE},
        Security::{
            Authorization::{
                ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
            },
            SECURITY_ATTRIBUTES,
        },
        System::{
            Memory::{
                CreateFileMappingW, MapViewOfFile, OpenFileMappingW, UnmapViewOfFile,
                FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
            },
            SystemInformation::GetTickCount64,
        },
    },
};

const NAME: *const u16 = w!("Global\\YapdeckBus1");

/// Milliseconds since boot. The same clock in every process.
pub fn now_ms() -> u64 {
    unsafe { GetTickCount64() }
}

/// A mapped view of the shared [`Bus`].
pub struct Section {
    handle: HANDLE,
    view: *const Bus,
}

// The view stays mapped for the life of the value and holds nothing but atomics.
unsafe impl Send for Section {}
unsafe impl Sync for Section {}

impl Section {
    /// Creates the section or joins the existing one. Only services may create global objects, so
    /// this is the component's side of the handshake.
    pub fn create() -> Option<Self> {
        unsafe {
            let mut descriptor = null_mut();
            // Full access for the system and services; read and write for the signed-in user.
            let sddl = w!("D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;GA;;;BA)(A;;GRGW;;;IU)");
            if ConvertStringSecurityDescriptorToSecurityDescriptorW(
                sddl,
                SDDL_REVISION_1,
                &mut descriptor,
                null_mut(),
            ) == 0
            {
                return None;
            }
            let attributes = SECURITY_ATTRIBUTES {
                nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
                lpSecurityDescriptor: descriptor,
                bInheritHandle: 0,
            };
            let handle = CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                &attributes,
                PAGE_READWRITE,
                0,
                size_of::<Bus>() as u32,
                NAME,
            );
            LocalFree(descriptor);
            let section = Self::map(handle)?;
            section.version.store(VERSION, Relaxed);
            section.magic.store(MAGIC, Release);
            Some(section)
        }
    }

    /// Joins the section if the component has created it.
    pub fn open() -> Option<Self> {
        let handle = unsafe { OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, NAME) };
        Self::map(handle).filter(|section| section.is_compatible())
    }

    fn map(handle: HANDLE) -> Option<Self> {
        if handle.is_null() {
            return None;
        }
        let view = unsafe {
            MapViewOfFile(
                handle,
                FILE_MAP_READ | FILE_MAP_WRITE,
                0,
                0,
                size_of::<Bus>(),
            )
        };
        if view.Value.is_null() {
            unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self {
            handle,
            view: view.Value as *const Bus,
        })
    }
}

impl Deref for Section {
    type Target = Bus;
    fn deref(&self) -> &Bus {
        unsafe { &*self.view }
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        unsafe {
            UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                Value: self.view as *mut _,
            });
            CloseHandle(self.handle);
        }
    }
}
