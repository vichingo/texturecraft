use eframe::egui_wgpu::{self, RendererOptions, ScreenDescriptor};
use texturecraft_engine::geom::glam::{Mat3, Mat4, Quat, Vec3};
use texturecraft_engine::geom::primitives;
use texturecraft_render::{Renderer, wgpu};

/// Pixels per point of text
const PIXELS_PER_POINT: f32 = 4.0;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// Draws texts and symbols with egui on flat signs in the room
pub(super) struct PictureMaker {
    context: egui::Context,
    painter: egui_wgpu::Renderer,
}

/// A flat sign that stands in the room
pub(super) struct Sign {
    picture: wgpu::TextureView,
    pixels: [u32; 2],
    /// Its number in the renderer
    prop: usize,
}

impl PictureMaker {
    /// Draw texts in the UI language `language`
    pub(super) fn new(device: &wgpu::Device, language: &str) -> PictureMaker {
        let context = egui::Context::default();
        crate::fonts::install_fonts(&context, language);
        PictureMaker { context, painter: egui_wgpu::Renderer::new(device, FORMAT, RendererOptions::default()) }
    }

    /// Show `contents` on `sign`
    pub(super) fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, sign: &Sign, mut contents: impl FnMut(&mut egui::Ui)) {
        let size = egui::vec2(sign.pixels[0] as f32, sign.pixels[1] as f32) / PIXELS_PER_POINT;
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().native_pixels_per_point = Some(PIXELS_PER_POINT);
        let mut output = self.context.run_ui(input, |ui| contents(ui));
        let mut textures = std::mem::take(&mut output.textures_delta);
        for (id, delta) in std::mem::take(&mut textures.set).iter().flat_map(|(id, deltas)| deltas.iter().map(move |delta| (id, delta))) {
            self.painter.update_texture(device, queue, *id, delta);
        }

        let shapes = self.context.tessellate(output.shapes, output.pixels_per_point);
        let screen = ScreenDescriptor { size_in_pixels: sign.pixels, pixels_per_point: output.pixels_per_point };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("tc_vr_sign") });
        let mut commands = self.painter.update_buffers(device, queue, &mut encoder, &shapes, &screen);
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tc_vr_sign"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &sign.picture,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            ..Default::default()
        });
        self.painter.render(&mut pass.forget_lifetime(), &shapes, &screen);
        commands.push(encoder.finish());
        queue.submit(commands);

        for id in std::mem::take(&mut textures.free) {
            self.painter.free_texture(&id);
        }
    }
}

impl Sign {
    /// A hidden sign with a picture of this many pixels
    pub(super) fn new(renderer: &mut Renderer, device: &wgpu::Device, pixels: [u32; 2]) -> Sign {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tc_vr_sign"),
            size: wgpu::Extent3d { width: pixels[0], height: pixels[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let picture = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let prop = renderer.add_prop(device, &primitives::plane(1.0, 1), &picture);
        Sign { picture, pixels, prop }
    }

    /// Put the sign somewhere in the room, `width` meters wide, or hide it. `place` is its middle and how it
    /// is turned; unturned it lies flat with its top at -Z. `model_from_room` takes points in the room to the model.
    pub(super) fn place(&self, renderer: &mut Renderer, queue: &wgpu::Queue, place: Option<(Vec3, Quat)>, width: f32, model_from_room: Mat4) {
        let height = width * self.pixels[1] as f32 / self.pixels[0] as f32;
        let size = Vec3::new(width, 1.0, height);
        let placement = place.map(|(center, turn)| model_from_room * Mat4::from_scale_rotation_translation(size, turn, center));
        renderer.place_prop(queue, self.prop, placement);
    }
}

/// The turn of a sign at `center` that faces `head` upright
pub(super) fn facing(center: Vec3, head: Vec3) -> Option<Quat> {
    let toward = (head - center).try_normalize()?;
    let right = Vec3::Y.cross(toward).try_normalize()?;
    Some(Quat::from_mat3(&Mat3::from_cols(right, toward, right.cross(toward))))
}
