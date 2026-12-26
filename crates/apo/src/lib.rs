//! Loaded by the Windows audio engine on the microphone the user picked. See `docs/ARCHITECTURE.md`.
//!
//! A crash here silences the whole PC, so the component does as little as possible: it hands the
//! microphone to the app through shared memory and mixes in what comes back.

#![cfg_attr(not(windows), allow(dead_code))]

pub mod mixer;

#[cfg(windows)]
#[doc(hidden)]
pub mod com;
#[cfg(windows)]
mod object;

#[cfg(windows)]
pub use exports::*;

#[cfg(windows)]
#[allow(non_snake_case, clippy::missing_safety_doc)]
mod exports {
    use crate::{com::*, object};
    use std::{
        ptr::null_mut,
        sync::atomic::{AtomicU32, Ordering::*},
    };
    use windows_sys::core::{GUID, HRESULT};

    /// {7B0E5B0A-4C1D-4E57-9E0B-59415044454B}
    pub const CLSID_YAPDECK: GUID = GUID::from_u128(0x7B0E5B0A_4C1D_4E57_9E0B_59415044454B);

    pub(crate) static OBJECTS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "system" fn query(this: This, iid: *const GUID, out: *mut This) -> HRESULT {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        if same(&*iid, &IID_IUNKNOWN) || same(&*iid, &IID_ICLASSFACTORY) {
            *out = this;
            return S_OK;
        }
        *out = null_mut();
        E_NOINTERFACE
    }

    // The factory is a static, so its reference count is a formality.
    unsafe extern "system" fn count(_: This) -> u32 {
        1
    }

    unsafe extern "system" fn CreateInstance(
        _: This,
        outer: This,
        iid: *const GUID,
        out: *mut This,
    ) -> HRESULT {
        if out.is_null() || iid.is_null() {
            return E_POINTER;
        }
        *out = null_mut();
        if !outer.is_null() && !same(&*iid, &IID_IUNKNOWN) {
            return CLASS_E_NOAGGREGATION;
        }
        object::query(object::Object::create(outer), iid, out)
    }

    unsafe extern "system" fn LockServer(_: This, lock: i32) -> HRESULT {
        if lock != 0 {
            OBJECTS.fetch_add(1, SeqCst);
        } else {
            OBJECTS.fetch_sub(1, SeqCst);
        }
        S_OK
    }

    static FACTORY_VTBL: ClassFactoryVtbl = ClassFactoryVtbl {
        base: UnknownVtbl {
            QueryInterface: query,
            AddRef: count,
            Release: count,
        },
        CreateInstance,
        LockServer,
    };
    static FACTORY: &ClassFactoryVtbl = &FACTORY_VTBL;

    #[no_mangle]
    pub unsafe extern "system" fn DllGetClassObject(
        clsid: *const GUID,
        iid: *const GUID,
        out: *mut This,
    ) -> HRESULT {
        if clsid.is_null() || out.is_null() {
            return E_POINTER;
        }
        *out = null_mut();
        if !same(&*clsid, &CLSID_YAPDECK) {
            return CLASS_E_CLASSNOTAVAILABLE;
        }
        query(&raw const FACTORY as This, iid, out)
    }

    #[no_mangle]
    pub extern "system" fn DllCanUnloadNow() -> HRESULT {
        if OBJECTS.load(SeqCst) == 0 {
            S_OK
        } else {
            S_FALSE
        }
    }
}
