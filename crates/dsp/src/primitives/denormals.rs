/// Makes the CPU treat denormal numbers as zero until the returned guard is dropped.
///
/// Decaying filters otherwise reach denormals in silence, which some processors handle a hundred
/// times slower than normal numbers.
pub(crate) fn flush_denormals() -> Guard {
    let saved = read_control();
    write_control(saved | FLUSH_BITS);
    Guard { saved }
}

pub(crate) struct Guard {
    saved: Control,
}

impl Drop for Guard {
    fn drop(&mut self) {
        write_control(self.saved);
    }
}

#[cfg(target_arch = "x86_64")]
mod arch {
    use std::arch::asm;

    pub type Control = u32;
    /// Flush-to-zero and denormals-are-zero.
    pub const FLUSH_BITS: Control = 0x8040;

    pub fn read_control() -> Control {
        let mut value: Control = 0;
        // SAFETY: stores MXCSR into a valid, aligned local.
        unsafe { asm!("stmxcsr [{}]", in(reg) &mut value, options(nostack, preserves_flags)) };
        value
    }

    pub fn write_control(value: Control) {
        // SAFETY: only the denormal bits differ from a value read from MXCSR, so no reserved bit
        // is set and rounding and exception masks are untouched.
        unsafe { asm!("ldmxcsr [{}]", in(reg) &value, options(nostack, preserves_flags)) };
    }
}

#[cfg(target_arch = "aarch64")]
mod arch {
    use std::arch::asm;

    pub type Control = u64;
    pub const FLUSH_BITS: Control = 1 << 24;

    pub fn read_control() -> Control {
        let value: Control;
        // SAFETY: reading FPCR has no side effects.
        unsafe { asm!("mrs {}, fpcr", out(reg) value, options(nomem, nostack)) };
        value
    }

    pub fn write_control(value: Control) {
        // SAFETY: only the flush-to-zero bit differs from a value read from FPCR.
        unsafe { asm!("msr fpcr, {}", in(reg) value, options(nomem, nostack)) };
    }
}

/// Other processors keep their default behaviour: slower in silence at worst.
#[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
mod arch {
    pub type Control = u32;
    pub const FLUSH_BITS: Control = 0;

    pub fn read_control() -> Control {
        0
    }

    pub fn write_control(_: Control) {}
}

use arch::{read_control, write_control, Control, FLUSH_BITS};
