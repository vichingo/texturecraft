//! # texturecraft-xr
//!
//! VR for TextureCraft through OpenXR. [`find_headset`] looks for the installed OpenXR runtime and
//! the headset connected to it, without starting any VR software.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[cfg(windows)]
mod find_headset;
mod headset;
mod headset_status;
#[cfg(windows)]
mod runtime_entry;
#[cfg(any(windows, test))]
mod runtime_manifest;

pub use headset::Headset;
pub use headset_status::HeadsetStatus;

#[cfg(windows)]
pub use find_headset::find_headset;

/// VR is only available on Windows so far
#[cfg(not(windows))]
pub fn find_headset() -> HeadsetStatus {
    HeadsetStatus::NoRuntime
}
