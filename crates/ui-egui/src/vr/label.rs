use std::time::{Duration, Instant};

use eframe::egui_wgpu::{self, RendererOptions, ScreenDescriptor};
use texturecraft_engine::geom::glam::{Mat4, Vec3, Vec4};
use texturecraft_engine::geom::primitives;
use texturecraft_render::{Renderer, wgpu};
use texturecraft_xr::Wearer;

use super::brush_hands::PAINT_HAND;
use super::figure::Figure;

/// Size of the picture in pixels, and its pixels per point of text
const PIXELS: [u32; 2] = [800, 288];
const PIXELS_PER_POINT: f32 = 4.0;

/// Width in the room, and how high it floats above the brush, in meters
const WIDTH: f32 = 0.175;
const ABOVE: f32 = 0.08;

const MARGIN: f32 = 4.0;

/// Texts up to this many letters, such as the values of the brush, are written large
const SHORT_TEXT: usize = 40;

/// How long a text stays
const SHOWN: Duration = Duration::from_secs(3);

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

/// A small sign above the brush that shows a text for a moment
pub(super) struct Label {
    context: egui::Context,
    painter: egui_wgpu::Renderer,
    picture: wgpu::TextureView,
    /// Its number in the renderer
    prop: usize,
    written: Option<Instant>,
}

impl Label {
    /// Make the sign for texts in the UI language `language`
    pub(super) fn new(renderer: &mut Renderer, device: &wgpu::Device, language: &str) -> Label {
        let context = egui::Context::default();
        crate::fonts::install_fonts(&context, language);

        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("tc_vr_label"),
            size: wgpu::Extent3d { width: PIXELS[0], height: PIXELS[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let picture = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let prop = renderer.add_prop(device, &primitives::plane(1.0, 1), &picture);
        Label { context, painter: egui_wgpu::Renderer::new(device, FORMAT, RendererOptions::default()), picture, prop, written: None }
    }

    pub(super) fn write(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, text: &str) {
        self.written = Some(Instant::now());

        let text = egui::RichText::new(text).strong();
        let text = if text.text().chars().count() <= SHORT_TEXT { text.heading() } else { text };
        let size = egui::vec2(PIXELS[0] as f32, PIXELS[1] as f32) / PIXELS_PER_POINT;
        let mut input = egui::RawInput { screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)), ..Default::default() };
        input.viewports.entry(input.viewport_id).or_default().native_pixels_per_point = Some(PIXELS_PER_POINT);
        let mut output = self.context.run_ui(input, |ui| {
            let frame = egui::Frame::central_panel(ui.style()).inner_margin(MARGIN);
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                ui.vertical_centered(|ui| ui.add(egui::Label::new(text.clone()).wrap()));
            });
        });
        let mut textures = std::mem::take(&mut output.textures_delta);
        for (id, delta) in std::mem::take(&mut textures.set).iter().flat_map(|(id, deltas)| deltas.iter().map(move |delta| (id, delta))) {
            self.painter.update_texture(device, queue, *id, delta);
        }

        let shapes = self.context.tessellate(output.shapes, output.pixels_per_point);
        let screen = ScreenDescriptor { size_in_pixels: PIXELS, pixels_per_point: output.pixels_per_point };
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("tc_vr_label") });
        let mut commands = self.painter.update_buffers(device, queue, &mut encoder, &shapes, &screen);
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("tc_vr_label"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &self.picture,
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

    /// Hold the sign above the brush, facing the user, until its text is old
    pub(super) fn place(&self, renderer: &mut Renderer, queue: &wgpu::Queue, wearer: &Wearer, figure: &Figure) {
        let fresh = self.written.is_some_and(|written| written.elapsed() < SHOWN);
        let placement = wearer.hands[PAINT_HAND].filter(|_| fresh).and_then(|hand| {
            let center = hand.tip + Vec3::Y * ABOVE;
            let head = (wearer.eyes[0].position + wearer.eyes[1].position) * 0.5;
            Some(figure.model_from_room() * facing(center, head)?)
        });
        renderer.place_prop(queue, self.prop, placement);
    }
}

/// Puts a flat square at `center` so that it faces `head` upright. The square lies along X and Z, with
/// the top of its picture at -Z.
fn facing(center: Vec3, head: Vec3) -> Option<Mat4> {
    let toward = (head - center).try_normalize()?;
    let right = Vec3::Y.cross(toward).try_normalize()?;
    let down = right.cross(toward);
    let height = WIDTH * PIXELS[1] as f32 / PIXELS[0] as f32;
    Some(Mat4::from_cols((right * WIDTH).extend(0.0), toward.extend(0.0), (down * height).extend(0.0), Vec4::from((center, 1.0))))
}
