//! Shares one Vulkan device between wgpu and the OpenXR runtime

use std::ffi::{CStr, CString};

use ash::vk::{self, Handle};
use openxr::{FrameStream, FrameWaiter, Instance, Session, SystemId, Vulkan};
use texturecraft_render::wgpu::hal::vulkan::{self as hal, Api};
use texturecraft_render::wgpu::{self, hal as wgpu_hal};

/// A GPU device made the way the runtime asks for it
pub(crate) struct VrGpu {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    binding: openxr::vulkan::SessionCreateInfo,
}

pub(crate) struct VulkanSession {
    pub(crate) session: Session<Vulkan>,
    pub(crate) waiter: FrameWaiter,
    pub(crate) stream: FrameStream<Vulkan>,
}

impl VrGpu {
    /// Open the GPU the headset of `system` is connected to
    pub(crate) fn open(runtime: &Instance, system: SystemId) -> Result<VrGpu, String> {
        // The runtime refuses a session without this question
        let _ = runtime.graphics_requirements::<Vulkan>(system).map_err(|error| error.to_string())?;

        let instance_extensions = names(&runtime.vulkan_legacy_instance_extensions(system).map_err(|error| error.to_string())?)?;
        let device_extensions = names(&runtime.vulkan_legacy_device_extensions(system).map_err(|error| error.to_string())?)?;

        let descriptor = wgpu_hal::InstanceDescriptor {
            name: "TextureCraft VR",
            flags: wgpu::InstanceFlags::empty(),
            memory_budget_thresholds: texturecraft_render::gpu_memory::instance_thresholds(),
            backend_options: wgpu::BackendOptions::default(),
            telemetry: None,
            display: None,
        };

        // SAFETY: the callback only adds extensions the runtime requires, and creation fails when the driver lacks one
        let instance = unsafe { hal::Instance::init_with_callback(&descriptor, Some(Box::new(move |args| add(args.extensions, &instance_extensions)))) }
            .map_err(|error| error.to_string())?;
        let vk_instance = instance.shared_instance().raw_instance().handle();

        // SAFETY: `vk_instance` is alive and was made with the extensions the runtime asked for
        let physical = unsafe { runtime.vulkan_graphics_device(system, vk_instance.as_raw() as _) }.map_err(|error| error.to_string())?;
        let vk_physical = vk::PhysicalDevice::from_raw(physical as _);
        let exposed = instance.expose_adapter(vk_physical).ok_or("the GPU of the headset cannot run TextureCraft")?;

        // SAFETY: `exposed` comes from `instance`, which wgpu keeps alive with the adapter
        let adapter = unsafe { wgpu::Instance::from_hal::<Api>(instance).create_adapter_from_hal(exposed) };
        let mut descriptor = wgpu::DeviceDescriptor {
            label: Some("tc_vr"),
            required_limits: checked_limits(texturecraft_render::device_limits(&adapter)),
            ..Default::default()
        };
        texturecraft_render::gpu_memory::configure_device_memory(&adapter, &mut descriptor);

        // SAFETY: the callback only adds extensions the runtime requires, and creation fails when the driver lacks one
        let opened = unsafe {
            adapter.as_hal::<Api>().ok_or("the GPU of the headset does not use Vulkan")?.open_with_callback(
                descriptor.required_features,
                &descriptor.required_limits,
                &descriptor.memory_hints,
                Some(Box::new(|args| add(args.extensions, &device_extensions))),
            )
        }
        .map_err(|error| error.to_string())?;
        let binding = openxr::vulkan::SessionCreateInfo {
            instance: vk_instance.as_raw() as _,
            physical_device: physical,
            device: opened.device.raw_device().handle().as_raw() as _,
            queue_family_index: opened.device.queue_family_index(),
            queue_index: 0,
        };

        // SAFETY: `opened` comes from `adapter`, with the features and limits of `descriptor`
        let (device, queue) = unsafe { adapter.create_device_from_hal(opened, &descriptor) }.map_err(|error| error.to_string())?;

        Ok(VrGpu { device, queue, binding })
    }
}

/// Start a session that takes its pictures from `gpu`. The session must be dropped before `gpu`, and
/// only the thread that runs the session may use the queue of `gpu`.
pub(crate) fn create_session(runtime: &Instance, system: SystemId, gpu: &VrGpu) -> Result<VulkanSession, String> {
    // SAFETY: the handles in `binding` belong to the live device of `gpu`, on the GPU the runtime chose
    let (session, waiter, stream) = unsafe { runtime.create_session::<Vulkan>(system, &gpu.binding) }.map_err(|error| error.to_string())?;
    Ok(VulkanSession { session, waiter, stream })
}

/// Let wgpu draw into a swapchain image of the runtime. `image` must come from a swapchain of a session on
/// `device` with the size and format given, and the texture must be dropped before the swapchain.
pub(crate) fn wrap_image(device: &wgpu::Device, image: u64, size: [u32; 2], format: wgpu::TextureFormat) -> Result<wgpu::Texture, String> {
    let extent = wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 };

    // SAFETY: wgpu leaves the image alone when the texture is dropped (the callback does nothing), as the runtime
    // owns it. OpenXR hands color images over in the color attachment layout and expects them back in it, and a
    // texture that is only rendered to stays in it.
    unsafe {
        let guard = device.as_hal::<Api>().ok_or("the VR device does not use Vulkan")?;
        let texture = guard.texture_from_raw(
            vk::Image::from_raw(image),
            &wgpu_hal::TextureDescriptor {
                label: None,
                size: extent,
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUses::COLOR_TARGET,
                memory_flags: wgpu_hal::MemoryFlags::empty(),
                view_formats: Vec::new(),
            },
            Some(Box::new(|| {})),
            hal::TextureMemory::External,
        );
        drop(guard);

        let descriptor = wgpu::TextureDescriptor {
            label: Some("tc_vr_eye"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        };
        Ok(device.create_texture_from_hal::<Api>(texture, &descriptor, wgpu::TextureUses::COLOR_TARGET))
    }
}

/// wgpu checks indirect draws with 32-bit offsets. It lowers these limits for the adapters it lists
/// itself, but not for one made from a Vulkan device.
fn checked_limits(limits: wgpu::Limits) -> wgpu::Limits {
    const LARGEST_OFFSET: u64 = u32::MAX as u64;

    // Storage buffers are read in words of 4 bytes
    const LARGEST_STORAGE: u64 = LARGEST_OFFSET & !3;

    wgpu::Limits {
        max_buffer_size: limits.max_buffer_size.min(LARGEST_OFFSET),
        max_uniform_buffer_binding_size: limits.max_uniform_buffer_binding_size.min(LARGEST_OFFSET),
        max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size.min(LARGEST_STORAGE),
        ..limits
    }
}

fn add(extensions: &mut Vec<&'static CStr>, required: &[&'static CStr]) {
    for name in required {
        if !extensions.contains(name) {
            extensions.push(name);
        }
    }
}

/// The extension names in a list separated by spaces
fn names(list: &str) -> Result<Vec<&'static CStr>, String> {
    list.split_ascii_whitespace()
        .map(|name| {
            // wgpu keeps the names for as long as the device lives; a few hundred bytes per VR session
            let name = CString::new(name).map_err(|error| error.to_string())?;
            Ok(&*Box::leak(name.into_boxed_c_str()))
        })
        .collect()
}
