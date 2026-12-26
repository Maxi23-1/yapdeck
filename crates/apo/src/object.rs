//! The COM object the Windows audio engine creates for each capture stream.
//!
//! The engine aggregates it, so the object keeps two identities: the private `Core` unknown that
//! owns its lifetime, and public interfaces that defer to whoever is on the outside.

#![allow(non_snake_case)]

use crate::{com::*, mixer::Mixer, CLSID_YAPDECK, OBJECTS};
use std::{
    ptr::null_mut,
    slice,
    sync::atomic::{AtomicU32, AtomicU64, Ordering::*},
};
use windows_sys::{
    core::{GUID, HRESULT},
    Win32::System::{Com::CoTaskMemAlloc, Threading::GetCurrentProcessId},
};
use yapdeck_bus::{now_ms, Section};

static STREAMS: AtomicU64 = AtomicU64::new(1);

/// Interface pointers come first and in the order of [`Face`], so a face's `this` pointer minus
/// its index is the object.
#[repr(C)]
pub struct Object {
    apo: &'static ApoVtbl,
    rt: &'static ApoRtVtbl,
    config: &'static ApoConfigVtbl,
    effects: &'static EffectsVtbl,
    core: &'static UnknownVtbl,
    /// The aggregating object, or our own `core`.
    outer: This,
    refs: AtomicU32,
    initialized: bool,
    channels: u32,
    stream: Option<Stream>,
}

#[repr(usize)]
#[derive(Clone, Copy)]
enum Face {
    Apo = 0,
    Rt = 1,
    Config = 2,
    Effects = 3,
    Core = 4,
}

/// Everything that exists only between lock and unlock.
struct Stream {
    owner: u64,
    slot: Option<usize>,
    section: Option<Section>,
    mixer: Mixer,
    channels: usize,
    max_frames: usize,
}

impl Drop for Stream {
    fn drop(&mut self) {
        if let (Some(section), Some(slot)) = (&self.section, self.slot) {
            section.release(slot, self.owner);
        }
    }
}

impl Object {
    /// Returns the object's private unknown with one reference.
    pub fn create(outer: This) -> This {
        let object = Box::into_raw(Box::new(Object {
            apo: &APO,
            rt: &RT,
            config: &CONFIG,
            effects: &EFFECTS,
            core: &CORE,
            outer,
            refs: AtomicU32::new(1),
            initialized: false,
            channels: 0,
            stream: None,
        }));
        OBJECTS.fetch_add(1, SeqCst);
        unsafe {
            let core = (*object).face(Face::Core);
            if outer.is_null() {
                (*object).outer = core;
            }
            core
        }
    }

    unsafe fn face(&self, face: Face) -> This {
        (self as *const Self as *const usize).add(face as usize) as This
    }
}

unsafe fn object<'a>(this: This, face: Face) -> &'a mut Object {
    &mut *((this as *mut usize).sub(face as usize) as *mut Object)
}

// The object's own identity.

unsafe extern "system" fn core_query(this: This, iid: *const GUID, out: *mut This) -> HRESULT {
    if out.is_null() || iid.is_null() {
        return E_POINTER;
    }
    let object = object(this, Face::Core);
    let iid = &*iid;
    let face = if same(iid, &IID_IUNKNOWN) {
        Face::Core
    } else if same(iid, &IID_APO) {
        Face::Apo
    } else if same(iid, &IID_APO_RT) {
        Face::Rt
    } else if same(iid, &IID_APO_CONFIG) {
        Face::Config
    } else if same(iid, &IID_EFFECTS) || same(iid, &IID_EFFECTS2) {
        Face::Effects
    } else {
        *out = null_mut();
        return E_NOINTERFACE;
    };
    let found = object.face(face);
    add_ref(found);
    *out = found;
    S_OK
}

unsafe extern "system" fn core_add_ref(this: This) -> u32 {
    object(this, Face::Core).refs.fetch_add(1, Relaxed) + 1
}

unsafe extern "system" fn core_release(this: This) -> u32 {
    let object: *mut Object = object(this, Face::Core);
    let left = (*object).refs.fetch_sub(1, AcqRel) - 1;
    if left == 0 {
        drop(Box::from_raw(object));
        OBJECTS.fetch_sub(1, SeqCst);
    }
    left
}

static CORE: UnknownVtbl = UnknownVtbl {
    QueryInterface: core_query,
    AddRef: core_add_ref,
    Release: core_release,
};

/// `IUnknown` for a public interface: every call goes to the outer object.
macro_rules! delegating {
    ($face:expr) => {{
        unsafe extern "system" fn query(this: This, iid: *const GUID, out: *mut This) -> HRESULT {
            let outer = object(this, $face).outer;
            let vtbl = *(outer as *const *const UnknownVtbl);
            ((*vtbl).QueryInterface)(outer, iid, out)
        }
        unsafe extern "system" fn add(this: This) -> u32 {
            let outer = object(this, $face).outer;
            let vtbl = *(outer as *const *const UnknownVtbl);
            ((*vtbl).AddRef)(outer)
        }
        unsafe extern "system" fn release(this: This) -> u32 {
            let outer = object(this, $face).outer;
            let vtbl = *(outer as *const *const UnknownVtbl);
            ((*vtbl).Release)(outer)
        }
        UnknownVtbl {
            QueryInterface: query,
            AddRef: add,
            Release: release,
        }
    }};
}

// IAudioProcessingObject

unsafe extern "system" fn Reset(_: This) -> HRESULT {
    S_OK
}

unsafe extern "system" fn GetLatency(_: This, out: *mut i64) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    *out = 0;
    S_OK
}

unsafe extern "system" fn GetRegistrationProperties(
    _: This,
    out: *mut *mut RegProperties,
) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    let properties = CoTaskMemAlloc(size_of::<RegProperties>()) as *mut RegProperties;
    *out = properties;
    if properties.is_null() {
        return E_OUTOFMEMORY;
    }
    let mut name = [0u16; 256];
    for (to, from) in name.iter_mut().zip("Yapdeck".encode_utf16()) {
        *to = from;
    }
    properties.write(RegProperties {
        clsid: CLSID_YAPDECK,
        flags: FLAGS_DEFAULT,
        friendly_name: name,
        copyright: [0; 256],
        major: 1,
        minor: 0,
        min_inputs: 1,
        max_inputs: 1,
        min_outputs: 1,
        max_outputs: 1,
        max_instances: u32::MAX,
        interface_count: 1,
        interfaces: [IID_APO],
    });
    S_OK
}

unsafe extern "system" fn Initialize(this: This, size: u32, data: *const u8) -> HRESULT {
    let object = object(this, Face::Apo);
    if object.initialized {
        return APOERR_ALREADY_INITIALIZED;
    }
    if size > 0 && data.is_null() {
        return E_INVALIDARG;
    }
    object.initialized = true;
    S_OK
}

/// The audio engine works in 32-bit float. Anything else is declined and it converts for us.
unsafe extern "system" fn IsFormatSupported(
    _: This,
    _opposite: This,
    requested: This,
    out: *mut This,
) -> HRESULT {
    if out.is_null() || requested.is_null() {
        return E_POINTER;
    }
    *out = null_mut();
    match format_of(requested) {
        Some(format) if same(&format.format, &FORMAT_FLOAT) && format.container_bytes == 4 => {
            add_ref(requested);
            *out = requested;
            S_OK
        }
        _ => APOERR_FORMAT_NOT_SUPPORTED,
    }
}

unsafe extern "system" fn GetInputChannelCount(this: This, out: *mut u32) -> HRESULT {
    if out.is_null() {
        return E_POINTER;
    }
    *out = object(this, Face::Apo).channels;
    S_OK
}

static APO: ApoVtbl = ApoVtbl {
    base: delegating!(Face::Apo),
    Reset,
    GetLatency,
    GetRegistrationProperties,
    Initialize,
    IsInputFormatSupported: IsFormatSupported,
    IsOutputFormatSupported: IsFormatSupported,
    GetInputChannelCount,
};

// IAudioProcessingObjectConfiguration

unsafe extern "system" fn LockForProcess(
    this: This,
    inputs: u32,
    input: *const *const ConnectionDescriptor,
    outputs: u32,
    output: *const *const ConnectionDescriptor,
) -> HRESULT {
    if inputs != 1 || outputs != 1 || input.is_null() || output.is_null() {
        return APOERR_NUM_CONNECTIONS_INVALID;
    }
    let input = &**input;
    let Some(format) = format_of(input.format) else {
        return APOERR_FORMAT_NOT_SUPPORTED;
    };
    let object = object(this, Face::Config);
    object.channels = format.channels;

    let owner = (GetCurrentProcessId() as u64) << 32 | STREAMS.fetch_add(1, Relaxed);
    let section = Section::create();
    let slot = section
        .as_ref()
        .and_then(|section| section.claim(owner, now_ms()));
    if let (Some(section), Some(slot)) = (&section, slot) {
        section.slots[slot]
            .sample_rate
            .store(format.sample_rate as u32, Release);
    }
    let (channels, max_frames) = (format.channels.max(1) as usize, input.max_frames as usize);
    object.stream = Some(Stream {
        owner,
        slot,
        section,
        mixer: Mixer::new(format.sample_rate, channels, max_frames),
        channels,
        max_frames,
    });
    S_OK
}

unsafe extern "system" fn UnlockForProcess(this: This) -> HRESULT {
    object(this, Face::Config).stream = None;
    S_OK
}

static CONFIG: ApoConfigVtbl = ApoConfigVtbl {
    base: delegating!(Face::Config),
    LockForProcess,
    UnlockForProcess,
};

// IAudioProcessingObjectRT

unsafe extern "system" fn APOProcess(
    this: This,
    _inputs: u32,
    input: *const *const ConnectionProperty,
    _outputs: u32,
    output: *const *mut ConnectionProperty,
) {
    let (input, output) = (&**input, &mut **output);
    output.valid_frames = input.valid_frames;
    output.flags = input.flags;
    let Some(stream) = &mut object(this, Face::Rt).stream else {
        return;
    };
    let frames = input.valid_frames as usize;
    if frames == 0 || frames > stream.max_frames || output.buffer == 0 {
        return;
    }

    let count = frames * stream.channels;
    let samples = output.buffer as *mut f32;
    if input.flags == BUFFER_VALID {
        if input.buffer != output.buffer {
            (input.buffer as *const f32).copy_to(samples, count);
        }
    } else {
        samples.write_bytes(0, count);
    }

    let (Some(section), Some(slot)) = (&stream.section, stream.slot) else {
        return;
    };
    let now = now_ms();
    let slot = &section.slots[slot];
    slot.heartbeat.store(now, Relaxed);
    slot.block.store(frames as u32, Relaxed);
    let samples = slice::from_raw_parts_mut(samples, count);
    if stream.mixer.process(slot, section.app_alive(now), samples) {
        output.flags = BUFFER_VALID;
    } else if input.flags != BUFFER_VALID {
        output.flags = BUFFER_SILENT;
    }
}

unsafe extern "system" fn CalcFrames(_: This, frames: u32) -> u32 {
    frames
}

static RT: ApoRtVtbl = ApoRtVtbl {
    base: delegating!(Face::Rt),
    APOProcess,
    CalcInputFrames: CalcFrames,
    CalcOutputFrames: CalcFrames,
};

// IAudioSystemEffects2

unsafe extern "system" fn GetEffectsList(
    _: This,
    list: *mut *mut GUID,
    count: *mut u32,
    _changed: *mut std::ffi::c_void,
) -> HRESULT {
    if list.is_null() || count.is_null() {
        return E_POINTER;
    }
    *list = null_mut();
    *count = 0;
    S_OK
}

static EFFECTS: EffectsVtbl = EffectsVtbl {
    base: delegating!(Face::Effects),
    GetEffectsList,
};

const _: () = {
    // `object()` relies on the interface pointers sitting where `Face` says they are.
    assert!(std::mem::offset_of!(Object, apo) == Face::Apo as usize * size_of::<usize>());
    assert!(std::mem::offset_of!(Object, rt) == Face::Rt as usize * size_of::<usize>());
    assert!(std::mem::offset_of!(Object, config) == Face::Config as usize * size_of::<usize>());
    assert!(std::mem::offset_of!(Object, effects) == Face::Effects as usize * size_of::<usize>());
    assert!(std::mem::offset_of!(Object, core) == Face::Core as usize * size_of::<usize>());
};

/// Keeps the class factory out of this file's business.
pub unsafe fn query(core: This, iid: *const GUID, out: *mut This) -> HRESULT {
    let vtbl = *(core as *const *const UnknownVtbl);
    let result = ((*vtbl).QueryInterface)(core, iid, out);
    ((*vtbl).Release)(core);
    result
}
