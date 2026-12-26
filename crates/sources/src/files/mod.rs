//! Names and folders for downloaded audio.

mod names;
mod sniff;
mod staging;

pub(crate) use names::safe_stem;
pub(crate) use sniff::extension_for;
pub(crate) use staging::Staging;
