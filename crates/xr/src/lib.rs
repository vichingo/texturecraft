//! # texturecraft-xr
//!
//! VR for TextureCraft through OpenXR. [`find_headset`] looks for the installed OpenXR runtime and
//! the headset connected to it, without starting any VR software. [`VrSession`] shows pictures in it.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

#[cfg(windows)]
mod connection;
#[cfg(windows)]
mod controllers;
#[cfg(windows)]
mod eye;
#[cfg(windows)]
mod find_headset;
#[cfg(windows)]
mod frame_times;
#[cfg(windows)]
mod hand;
mod headset;
mod headset_status;
#[cfg(windows)]
mod native;
#[cfg(any(windows, test))]
mod runtime_manifest;
#[cfg(windows)]
mod swapchain;
#[cfg(windows)]
mod vr_session;
#[cfg(windows)]
mod wearer;

pub use headset::Headset;
pub use headset_status::HeadsetStatus;

#[cfg(windows)]
pub use eye::Eye;
#[cfg(windows)]
pub use find_headset::find_headset;
#[cfg(windows)]
pub use frame_times::FrameTimes;
#[cfg(windows)]
pub use hand::Hand;
#[cfg(windows)]
pub use vr_session::{VrSession, VrStep};
#[cfg(windows)]
pub use wearer::Wearer;

/// VR is only available on Windows so far
#[cfg(not(windows))]
pub fn find_headset() -> HeadsetStatus {
    HeadsetStatus::NoRuntime
}
