/// Put the RGBA8 (sRGB) `pixels` of an image for [`crate::Renderer::add_prop`] on the GPU
pub fn prop_image(device: &wgpu::Device, queue: &wgpu::Queue, (width, height): (u32, u32), pixels: &[u8]) -> wgpu::TextureView {
    let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("tc_prop"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8UnormSrgb,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(width * 4), rows_per_image: None };
    queue.write_texture(texture.as_image_copy(), pixels, layout, size);
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}
