//! Connects to an OpenXR runtime the way the Khronos loader does, without API layers
#![allow(unsafe_code)]

use std::mem::size_of;
use std::path::Path;
use std::ptr;

use libloading::Library;
use openxr::sys::{self, NegotiateLoaderInfo, NegotiateRuntimeRequest, Version};

/// Load the runtime's `library` and agree on an interface version with it
pub(crate) fn open_runtime(library: &Path) -> Result<openxr::Entry, String> {
    // SAFETY: `library` is the OpenXR runtime the system registered, the same file the Khronos loader would load
    let loaded = unsafe { Library::new(library) }.map_err(|error| format!("{}: {error}", library.display()))?;

    // SAFETY: the OpenXR loader interface gives this export exactly this signature
    let negotiate = unsafe { loaded.get::<sys::pfn::NegotiateLoaderRuntimeInterface>(b"xrNegotiateLoaderRuntimeInterface\0") }
        .map(|symbol| *symbol)
        .map_err(|error| format!("{}: {error}", library.display()))?;

    // A runtime may keep threads in its library, so it stays loaded until the app ends
    std::mem::forget(loaded);

    let interface_version = sys::CURRENT_LOADER_RUNTIME_VERSION as u32;
    let loader = NegotiateLoaderInfo {
        struct_type: NegotiateLoaderInfo::TYPE,
        struct_version: NegotiateLoaderInfo::VERSION,
        struct_size: size_of::<NegotiateLoaderInfo>(),
        min_interface_version: interface_version,
        max_interface_version: interface_version,
        min_api_version: Version::new(1, 0, 0),
        max_api_version: Version::new(1, u16::MAX, u32::MAX),
    };
    let mut runtime = NegotiateRuntimeRequest {
        struct_type: NegotiateRuntimeRequest::TYPE,
        struct_version: NegotiateRuntimeRequest::VERSION,
        struct_size: size_of::<NegotiateRuntimeRequest>(),
        runtime_interface_version: 0,
        runtime_api_version: Version::new(0, 0, 0),
        get_instance_proc_addr: None,
    };

    // SAFETY: both structs are filled in as the loader interface requires and outlive the call
    let result = unsafe { negotiate(ptr::from_ref(&loader), ptr::from_mut(&mut runtime)) };
    if result != sys::Result::SUCCESS {
        return Err(format!("the OpenXR runtime refused the connection: {result}"));
    }

    let lookup = runtime.get_instance_proc_addr.ok_or("the OpenXR runtime gave no functions")?;

    // SAFETY: a runtime that accepted the connection returns its conforming `xrGetInstanceProcAddr`
    unsafe { openxr::Entry::from_get_instance_proc_addr(lookup, &()) }.map_err(|error| format!("the OpenXR runtime is incomplete: {error}"))
}
