use openxr::{Extent2Di, Offset2Di, Rect2Di, Session, SwapchainCreateFlags, SwapchainCreateInfo, SwapchainSubImage, SwapchainUsageFlags, Vulkan};
use texturecraft_render::wgpu;

use crate::native::wrap_image;

/// The pictures of one eye that the runtime shows in turn
pub(crate) struct Swapchain {
    // Dropped before the images they look at
    views: Vec<wgpu::TextureView>,
    handle: openxr::Swapchain<Vulkan>,
    size: [u32; 2],
}

impl Swapchain {
    pub(crate) fn new(
        session: &Session<Vulkan>,
        device: &wgpu::Device,
        size: [u32; 2],
        (format, vk_format): (wgpu::TextureFormat, u32),
    ) -> Result<Self, String> {
        let handle = session
            .create_swapchain(&SwapchainCreateInfo {
                create_flags: SwapchainCreateFlags::EMPTY,
                usage_flags: SwapchainUsageFlags::COLOR_ATTACHMENT | SwapchainUsageFlags::SAMPLED,
                format: vk_format as _,
                sample_count: 1,
                width: size[0],
                height: size[1],
                face_count: 1,
                array_size: 1,
                mip_count: 1,
            })
            .map_err(|error| error.to_string())?;

        let images = handle.enumerate_images().map_err(|error| error.to_string())?;
        let views = images
            .into_iter()
            .map(|image| Ok(wrap_image(device, image, size, format)?.create_view(&wgpu::TextureViewDescriptor::default())))
            .collect::<Result<_, String>>()?;

        Ok(Swapchain { views, handle, size })
    }

    pub(crate) fn size(&self) -> [u32; 2] {
        self.size
    }

    /// The picture to draw next, once the headset is done showing it
    pub(crate) fn acquire(&mut self) -> Result<wgpu::TextureView, String> {
        let index = self.handle.acquire_image().map_err(|error| error.to_string())?;
        self.handle.wait_image(openxr::Duration::INFINITE).map_err(|error| error.to_string())?;
        self.views.get(index as usize).cloned().ok_or_else(|| "the runtime offered an unknown picture".to_string())
    }

    pub(crate) fn release(&mut self) -> Result<(), String> {
        self.handle.release_image().map_err(|error| error.to_string())
    }

    pub(crate) fn sub_image(&self) -> SwapchainSubImage<'_, Vulkan> {
        let extent = Extent2Di { width: self.size[0] as i32, height: self.size[1] as i32 };
        SwapchainSubImage::new().swapchain(&self.handle).image_array_index(0).image_rect(Rect2Di { offset: Offset2Di { x: 0, y: 0 }, extent })
    }
}
