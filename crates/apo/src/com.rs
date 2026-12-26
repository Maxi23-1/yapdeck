//! The slice of `audioenginebaseapo.h` and `audiomediatype.h` this component needs.

#![allow(non_snake_case)]

use std::ffi::c_void;
use windows_sys::core::{GUID, HRESULT};

pub type This = *mut c_void;

pub const S_OK: HRESULT = 0;
pub const S_FALSE: HRESULT = 1;
pub const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
pub const E_POINTER: HRESULT = 0x8000_4003_u32 as i32;
pub const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
pub const E_INVALIDARG: HRESULT = 0x8007_0057_u32 as i32;
pub const CLASS_E_NOAGGREGATION: HRESULT = 0x8004_0110_u32 as i32;
pub const CLASS_E_CLASSNOTAVAILABLE: HRESULT = 0x8004_0111_u32 as i32;
pub const APOERR_ALREADY_INITIALIZED: HRESULT = 0x887D_0001_u32 as i32;
pub const APOERR_FORMAT_NOT_SUPPORTED: HRESULT = 0x887D_0003_u32 as i32;
pub const APOERR_NUM_CONNECTIONS_INVALID: HRESULT = 0x887D_0007_u32 as i32;

pub const IID_IUNKNOWN: GUID = GUID::from_u128(0x00000000_0000_0000_C000_000000000046);
pub const IID_ICLASSFACTORY: GUID = GUID::from_u128(0x00000001_0000_0000_C000_000000000046);
pub const IID_APO: GUID = GUID::from_u128(0xFD7F2B29_24D0_4B5C_B177_592C39F9CA10);
pub const IID_APO_RT: GUID = GUID::from_u128(0x9E1D6A6D_DDBC_4E95_A4C7_AD64BA37846C);
pub const IID_APO_CONFIG: GUID = GUID::from_u128(0x0E5ED805_ABA6_49C3_8F9A_2B8C889C4FA8);
pub const IID_EFFECTS: GUID = GUID::from_u128(0x5FA00F27_ADD6_499A_8A9D_6B98521FA75B);
pub const IID_EFFECTS2: GUID = GUID::from_u128(0xBAFE99D2_7436_44CE_9E0E_4D89AFBFFF56);
pub const FORMAT_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00AA00389B71);

pub fn same(a: &GUID, b: &GUID) -> bool {
    (a.data1, a.data2, a.data3, a.data4) == (b.data1, b.data2, b.data3, b.data4)
}

#[repr(C)]
pub struct UnknownVtbl {
    pub QueryInterface: unsafe extern "system" fn(This, *const GUID, *mut This) -> HRESULT,
    pub AddRef: unsafe extern "system" fn(This) -> u32,
    pub Release: unsafe extern "system" fn(This) -> u32,
}

#[repr(C)]
pub struct ClassFactoryVtbl {
    pub base: UnknownVtbl,
    pub CreateInstance: unsafe extern "system" fn(This, This, *const GUID, *mut This) -> HRESULT,
    pub LockServer: unsafe extern "system" fn(This, i32) -> HRESULT,
}

#[repr(C)]
pub struct ApoVtbl {
    pub base: UnknownVtbl,
    pub Reset: unsafe extern "system" fn(This) -> HRESULT,
    pub GetLatency: unsafe extern "system" fn(This, *mut i64) -> HRESULT,
    pub GetRegistrationProperties:
        unsafe extern "system" fn(This, *mut *mut RegProperties) -> HRESULT,
    pub Initialize: unsafe extern "system" fn(This, u32, *const u8) -> HRESULT,
    pub IsInputFormatSupported: unsafe extern "system" fn(This, This, This, *mut This) -> HRESULT,
    pub IsOutputFormatSupported: unsafe extern "system" fn(This, This, This, *mut This) -> HRESULT,
    pub GetInputChannelCount: unsafe extern "system" fn(This, *mut u32) -> HRESULT,
}

#[repr(C)]
pub struct ApoRtVtbl {
    pub base: UnknownVtbl,
    pub APOProcess: unsafe extern "system" fn(
        This,
        u32,
        *const *const ConnectionProperty,
        u32,
        *const *mut ConnectionProperty,
    ),
    pub CalcInputFrames: unsafe extern "system" fn(This, u32) -> u32,
    pub CalcOutputFrames: unsafe extern "system" fn(This, u32) -> u32,
}

#[repr(C)]
pub struct ApoConfigVtbl {
    pub base: UnknownVtbl,
    pub LockForProcess: unsafe extern "system" fn(
        This,
        u32,
        *const *const ConnectionDescriptor,
        u32,
        *const *const ConnectionDescriptor,
    ) -> HRESULT,
    pub UnlockForProcess: unsafe extern "system" fn(This) -> HRESULT,
}

#[repr(C)]
pub struct EffectsVtbl {
    pub base: UnknownVtbl,
    pub GetEffectsList:
        unsafe extern "system" fn(This, *mut *mut GUID, *mut u32, *mut c_void) -> HRESULT,
}

#[repr(C)]
pub struct MediaTypeVtbl {
    pub base: UnknownVtbl,
    pub IsCompressedFormat: unsafe extern "system" fn(This, *mut i32) -> HRESULT,
    pub IsEqual: unsafe extern "system" fn(This, This, *mut u32) -> HRESULT,
    pub GetAudioFormat: unsafe extern "system" fn(This) -> *const c_void,
    pub GetUncompressedAudioFormat:
        unsafe extern "system" fn(This, *mut UncompressedFormat) -> HRESULT,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UncompressedFormat {
    pub format: GUID,
    pub channels: u32,
    pub container_bytes: u32,
    pub valid_bits: u32,
    pub sample_rate: f32,
    pub channel_mask: u32,
}

#[repr(C)]
pub struct ConnectionDescriptor {
    pub kind: i32,
    pub buffer: usize,
    pub max_frames: u32,
    pub format: This,
    pub signature: u32,
}

#[repr(C)]
pub struct ConnectionProperty {
    pub buffer: usize,
    pub valid_frames: u32,
    pub flags: u32,
    pub signature: u32,
}
pub const BUFFER_VALID: u32 = 1;
pub const BUFFER_SILENT: u32 = 2;

#[repr(C)]
pub struct RegProperties {
    pub clsid: GUID,
    pub flags: i32,
    pub friendly_name: [u16; 256],
    pub copyright: [u16; 256],
    pub major: u32,
    pub minor: u32,
    pub min_inputs: u32,
    pub max_inputs: u32,
    pub min_outputs: u32,
    pub max_outputs: u32,
    pub max_instances: u32,
    pub interface_count: u32,
    pub interfaces: [GUID; 1],
}
/// Same channel count, sample rate and sample size on both sides.
pub const FLAGS_DEFAULT: i32 = 0x2 | 0x4 | 0x8;

/// Reads the uncompressed format behind an `IAudioMediaType`.
pub unsafe fn format_of(media_type: This) -> Option<UncompressedFormat> {
    if media_type.is_null() {
        return None;
    }
    let vtbl = *(media_type as *const *const MediaTypeVtbl);
    let mut format = std::mem::zeroed::<UncompressedFormat>();
    let ok = ((*vtbl).GetUncompressedAudioFormat)(media_type, &mut format) >= 0;
    ok.then_some(format)
}

pub unsafe fn add_ref(object: This) {
    let vtbl = *(object as *const *const UnknownVtbl);
    ((*vtbl).AddRef)(object);
}
