//! Drives the component the way the Windows audio engine does: aggregated, locked, processed.

#![cfg(windows)]
#![allow(non_snake_case)]

use std::{ffi::c_void, ptr::null_mut};
use windows_sys::core::{GUID, HRESULT};
use yapdeck_apo::{com::*, DllCanUnloadNow, DllGetClassObject, CLSID_YAPDECK};

#[repr(C)]
struct Outer {
    vtbl: &'static UnknownVtbl,
    refs: i32,
    inner: This,
}

unsafe extern "system" fn outer_query(this: This, iid: *const GUID, out: *mut This) -> HRESULT {
    let outer = &mut *(this as *mut Outer);
    if same(&*iid, &IID_IUNKNOWN) {
        outer.refs += 1;
        *out = this;
        return S_OK;
    }
    let inner = *(outer.inner as *const *const UnknownVtbl);
    ((*inner).QueryInterface)(outer.inner, iid, out)
}
unsafe extern "system" fn outer_add(this: This) -> u32 {
    let outer = &mut *(this as *mut Outer);
    outer.refs += 1;
    outer.refs as u32
}
unsafe extern "system" fn outer_release(this: This) -> u32 {
    let outer = &mut *(this as *mut Outer);
    outer.refs -= 1;
    outer.refs as u32
}
static OUTER: UnknownVtbl = UnknownVtbl {
    QueryInterface: outer_query,
    AddRef: outer_add,
    Release: outer_release,
};

#[repr(C)]
struct Format {
    vtbl: &'static MediaTypeVtbl,
    refs: i32,
    format: UncompressedFormat,
}
unsafe extern "system" fn format_query(_: This, _: *const GUID, _: *mut This) -> HRESULT {
    E_NOINTERFACE
}
unsafe extern "system" fn format_add(this: This) -> u32 {
    (*(this as *mut Format)).refs += 1;
    1
}
unsafe extern "system" fn format_release(this: This) -> u32 {
    (*(this as *mut Format)).refs -= 1;
    1
}
unsafe extern "system" fn compressed(_: This, out: *mut i32) -> HRESULT {
    *out = 0;
    S_OK
}
unsafe extern "system" fn equal(_: This, _: This, _: *mut u32) -> HRESULT {
    S_OK
}
unsafe extern "system" fn wave_format(_: This) -> *const c_void {
    null_mut()
}
unsafe extern "system" fn uncompressed(this: This, out: *mut UncompressedFormat) -> HRESULT {
    *out = (*(this as *mut Format)).format;
    S_OK
}
static FORMAT: MediaTypeVtbl = MediaTypeVtbl {
    base: UnknownVtbl {
        QueryInterface: format_query,
        AddRef: format_add,
        Release: format_release,
    },
    IsCompressedFormat: compressed,
    IsEqual: equal,
    GetAudioFormat: wave_format,
    GetUncompressedAudioFormat: uncompressed,
};

fn float_format() -> Format {
    Format {
        vtbl: &FORMAT,
        refs: 1,
        format: UncompressedFormat {
            format: FORMAT_FLOAT,
            channels: 2,
            container_bytes: 4,
            valid_bits: 32,
            sample_rate: 48000.0,
            channel_mask: 3,
        },
    }
}

unsafe fn face<V>(outer: &mut Outer, iid: &GUID) -> (This, &'static V) {
    let mut found = null_mut();
    let this = outer as *mut Outer as This;
    assert_eq!(outer_query(this, iid, &mut found), S_OK);
    (found, &**(found as *const *const V))
}

#[test]
fn survives_a_whole_stream_inside_an_aggregate() {
    unsafe {
        let mut factory = null_mut();
        let result = DllGetClassObject(&CLSID_YAPDECK, &IID_ICLASSFACTORY, &mut factory);
        assert_eq!(result, S_OK);
        let factory_vtbl = &**(factory as *const *const ClassFactoryVtbl);

        let mut outer = Outer {
            vtbl: &OUTER,
            refs: 1,
            inner: null_mut(),
        };
        let outer_this = &mut outer as *mut Outer as This;
        let mut inner = null_mut();
        let wrong = (factory_vtbl.CreateInstance)(factory, outer_this, &IID_APO, &mut inner);
        assert_eq!(wrong, CLASS_E_NOAGGREGATION);
        let made = (factory_vtbl.CreateInstance)(factory, outer_this, &IID_IUNKNOWN, &mut inner);
        assert_eq!(made, S_OK);
        outer.inner = inner;
        assert_eq!(DllCanUnloadNow(), S_FALSE);

        let (apo, apo_vtbl) = face::<ApoVtbl>(&mut outer, &IID_APO);
        let (config, config_vtbl) = face::<ApoConfigVtbl>(&mut outer, &IID_APO_CONFIG);
        let (rt, rt_vtbl) = face::<ApoRtVtbl>(&mut outer, &IID_APO_RT);
        let (effects, effects_vtbl) = face::<EffectsVtbl>(&mut outer, &IID_EFFECTS2);
        // Identity rule: any interface leads back to the outer object.
        let mut identity = null_mut();
        (apo_vtbl.base.QueryInterface)(apo, &IID_IUNKNOWN, &mut identity);
        assert_eq!(identity, &mut outer as *mut Outer as This);

        assert_eq!((apo_vtbl.Initialize)(apo, 0, null_mut()), S_OK);
        let mut properties = null_mut();
        assert_eq!(
            (apo_vtbl.GetRegistrationProperties)(apo, &mut properties),
            S_OK
        );
        assert!(same(&(*properties).clsid, &CLSID_YAPDECK));

        let mut format = float_format();
        let format_this = &mut format as *mut Format as This;
        let mut supported = null_mut();
        let answer =
            (apo_vtbl.IsInputFormatSupported)(apo, null_mut(), format_this, &mut supported);
        assert_eq!((answer, supported), (S_OK, format_this));
        format.format.container_bytes = 2;
        let answer =
            (apo_vtbl.IsInputFormatSupported)(apo, null_mut(), format_this, &mut supported);
        assert_eq!(answer, APOERR_FORMAT_NOT_SUPPORTED);
        format.format.container_bytes = 4;

        let descriptor = ConnectionDescriptor {
            kind: 0,
            buffer: 0,
            max_frames: 480,
            format: format_this,
            signature: 0,
        };
        let descriptors = [&descriptor as *const _];
        let locked =
            (config_vtbl.LockForProcess)(config, 1, descriptors.as_ptr(), 1, descriptors.as_ptr());
        assert_eq!(locked, S_OK);
        let mut channels = 0;
        (apo_vtbl.GetInputChannelCount)(apo, &mut channels);
        assert_eq!(channels, 2);

        let source: Vec<f32> = (0..960).map(|n| (n as f32 * 0.05).sin() * 0.5).collect();
        let mut target = vec![9.0f32; 960];
        for flags in [BUFFER_VALID, BUFFER_SILENT] {
            let input = ConnectionProperty {
                buffer: source.as_ptr() as usize,
                valid_frames: 480,
                flags,
                signature: 0,
            };
            let mut output = ConnectionProperty {
                buffer: target.as_mut_ptr() as usize,
                valid_frames: 0,
                flags: 0,
                signature: 0,
            };
            let inputs = [&input as *const _];
            let outputs = [&mut output as *mut _];
            (rt_vtbl.APOProcess)(rt, 1, inputs.as_ptr(), 1, outputs.as_ptr());
            assert_eq!((output.valid_frames, output.flags), (480, flags));
            if flags == BUFFER_VALID {
                assert_eq!(source, target);
            } else {
                assert!(target.iter().all(|s| *s == 0.0));
            }
        }

        let (mut list, mut count) = (null_mut(), 9);
        (effects_vtbl.GetEffectsList)(effects, &mut list, &mut count, null_mut());
        assert_eq!(count, 0);

        assert_eq!((config_vtbl.UnlockForProcess)(config), S_OK);
        outer_release(identity);
        (apo_vtbl.base.Release)(apo);
        (config_vtbl.base.Release)(config);
        (rt_vtbl.base.Release)(rt);
        (effects_vtbl.base.Release)(effects);
        assert_eq!((outer.refs, format.refs), (1, 2));
        let inner_vtbl = &**(inner as *const *const UnknownVtbl);
        assert_eq!((inner_vtbl.Release)(inner), 0);
        assert_eq!(DllCanUnloadNow(), S_OK);
    }
}
