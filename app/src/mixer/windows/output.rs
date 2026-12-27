//! Which device a program plays on. Windows offers this in its settings but not to programs, so
//! this talks to the same internal interface that its settings, and EarTrumpet, use.

use std::ffi::c_void;
use windows::{
    core::{Error, Interface, Result, GUID, HRESULT, HSTRING},
    Win32::{
        Foundation::E_NOINTERFACE,
        Media::Audio::{eConsole, eMultimedia, eRender, EDataFlow, ERole},
        System::WinRT::{IActivationFactory, RoGetActivationFactory},
    },
};

/// `IAudioPolicyConfigFactory` since Windows 10 21H2, and before.
const INTERFACES: [GUID; 2] = [
    GUID::from_u128(0xab3d4648_e242_459f_b02f_541c70306324),
    GUID::from_u128(0x2a59116d_6c4f_45e0_a74f_707e3fef9258),
];
/// `IInspectable` has 6 methods, and 19 that are of no interest here follow.
const SKIPPED: usize = 6 + 19;
const PREFIX: &str = r"\\?\SWD#MMDEVAPI#";
/// `DEVINTERFACE_AUDIO_RENDER`
const SUFFIX: &str = "#{e6327cad-dcec-4949-ae8a-991e976a79d2}";

#[repr(C)]
struct Vtbl {
    skipped: [usize; SKIPPED],
    set: unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut c_void) -> HRESULT,
    get: unsafe extern "system" fn(*mut c_void, u32, EDataFlow, ERole, *mut *mut c_void) -> HRESULT,
}

pub struct OutputPolicy(windows::core::IUnknown);

impl OutputPolicy {
    /// `None` where Windows does not have it.
    pub fn new() -> Option<Self> {
        let class = HSTRING::from("Windows.Media.Internal.AudioPolicyConfig");
        let factory: IActivationFactory = unsafe { RoGetActivationFactory(&class) }.ok()?;
        INTERFACES.iter().find_map(|id| {
            let mut found = std::ptr::null_mut();
            unsafe {
                factory
                    .query(id, &mut found)
                    .and_then(|| {
                        if found.is_null() {
                            Err(Error::from(E_NOINTERFACE))
                        } else {
                            Ok(windows::core::IUnknown::from_raw(found))
                        }
                    })
                    .ok()
                    .map(Self)
            }
        })
    }

    fn vtbl(&self) -> &Vtbl {
        unsafe { &**(self.0.as_raw() as *const *const Vtbl) }
    }

    /// `device` is a render device id, or none for the default.
    pub fn set(&self, process: u32, device: Option<&str>) -> Result<()> {
        let device = device.map_or_else(HSTRING::new, |id| {
            HSTRING::from(format!("{PREFIX}{id}{SUFFIX}"))
        });
        for role in [eMultimedia, eConsole] {
            unsafe {
                let device: *mut c_void = std::mem::transmute_copy(&device);
                (self.vtbl().set)(self.0.as_raw(), process, eRender, role, device).ok()?;
            }
        }
        Ok(())
    }

    pub fn get(&self, process: u32) -> Option<String> {
        let device = unsafe {
            let mut device = std::ptr::null_mut();
            (self.vtbl().get)(self.0.as_raw(), process, eRender, eMultimedia, &mut device)
                .ok()
                .ok()?;
            std::mem::transmute::<*mut c_void, HSTRING>(device)
        };
        let device = device.to_string();
        let id = device.strip_prefix(PREFIX)?.strip_suffix(SUFFIX)?;
        Some(id.to_owned())
    }
}
