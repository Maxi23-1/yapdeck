//! DeepFilterNet 3 behind a few plain functions.
//!
//! The model weighs more than all of Yapdeck, and most people never use it. So it is not part of the
//! installer: the app downloads this library once, when somebody chooses the strong filter, and
//! `yapdeck_engine` loads it.

use deep_filter_rt::tract::DfTract;
use ndarray::{Array2, ArrayView2};

/// Changes together with the functions below. The app refuses a library with another number.
const INTERFACE: u32 = 1;
/// Samples in each piece of audio: 10 ms at 48 kHz.
const FRAME: usize = 480;

pub struct Filter {
    model: DfTract,
    clean: Array2<f32>,
}

#[no_mangle]
pub extern "C" fn yapdeck_strong_interface() -> u32 {
    INTERFACE
}

/// Takes a good part of a second. Give the result back to [`yapdeck_strong_close`].
#[no_mangle]
pub extern "C" fn yapdeck_strong_open() -> *mut Filter {
    let model = DfTract::default();
    if model.hop_size != FRAME {
        return std::ptr::null_mut();
    }
    Box::into_raw(Box::new(Filter {
        model,
        clean: Array2::zeros((1, FRAME)),
    }))
}

/// # Safety
/// `filter` comes from [`yapdeck_strong_open`] and is not used afterwards.
#[no_mangle]
pub unsafe extern "C" fn yapdeck_strong_close(filter: *mut Filter) {
    drop(Box::from_raw(filter));
}

/// How far the output lags behind the input, in samples.
///
/// # Safety
/// `filter` comes from [`yapdeck_strong_open`].
#[no_mangle]
pub unsafe extern "C" fn yapdeck_strong_delay(filter: *const Filter) -> usize {
    (*filter).model.delay()
}

/// The most that noise is turned down, in dB.
///
/// # Safety
/// `filter` comes from [`yapdeck_strong_open`], and nobody else uses it meanwhile.
#[no_mangle]
pub unsafe extern "C" fn yapdeck_strong_limit(filter: *mut Filter, decibels: f32) {
    (*filter).model.set_atten_lim(decibels);
}

/// Cleans one frame in place. Answers with the ratio of voice to noise in dB, from -15 to 35, or
/// with NaN if something went wrong and the frame is as it was.
///
/// # Safety
/// `filter` comes from [`yapdeck_strong_open`], nobody else uses it meanwhile, and `frame` points to
/// 480 samples.
#[no_mangle]
pub unsafe extern "C" fn yapdeck_strong_clean(filter: *mut Filter, frame: *mut f32) -> f32 {
    let filter = &mut *filter;
    let frame = std::slice::from_raw_parts_mut(frame, FRAME);
    let Ok(noisy) = ArrayView2::from_shape((1, FRAME), &*frame) else {
        return f32::NAN;
    };
    let Ok(ratio) = filter.model.process(noisy, filter.clean.view_mut()) else {
        return f32::NAN;
    };
    for (out, clean) in frame.iter_mut().zip(&filter.clean) {
        *out = *clean;
    }
    ratio
}
