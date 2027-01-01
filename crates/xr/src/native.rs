//! The calls into the OpenXR runtime's library and the Vulkan driver; the only unsafe code of the crate
#![allow(unsafe_code)]

mod runtime_entry;
mod vulkan;

pub(crate) use runtime_entry::open_runtime;
pub(crate) use vulkan::{VrGpu, VulkanSession, create_session, wrap_image};
