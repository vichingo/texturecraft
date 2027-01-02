use std::time::{Duration, Instant};

use texturecraft_engine::geom::glam::Vec3;
use texturecraft_render::{Renderer, wgpu};
use texturecraft_xr::{Hand, Wearer};

use super::figure::Figure;
use super::picture_maker::{PictureMaker, Sign, facing};

const PIXELS: [u32; 2] = [800, 288];

/// Width in the room, and how high it floats above the brush, in meters
const WIDTH: f32 = 0.175;
const ABOVE: f32 = 0.08;

const MARGIN: f32 = 4.0;

/// Texts up to this many letters, such as the values of the brush, are written large
const SHORT_TEXT: usize = 40;

/// How long a text stays
const SHOWN: Duration = Duration::from_secs(3);

/// A small sign above the brush that shows a text for a moment
pub(super) struct Label {
    sign: Sign,
    written: Option<Instant>,
}

impl Label {
    pub(super) fn new(renderer: &mut Renderer, device: &wgpu::Device) -> Label {
        Label { sign: Sign::new(renderer, device, PIXELS), written: None }
    }

    pub(super) fn write(&mut self, maker: &mut PictureMaker, device: &wgpu::Device, queue: &wgpu::Queue, text: &str) {
        self.written = Some(Instant::now());

        let text = egui::RichText::new(text).strong();
        let text = if text.text().chars().count() <= SHORT_TEXT { text.heading() } else { text };
        maker.draw(device, queue, &self.sign, |ui| {
            let frame = egui::Frame::central_panel(ui.style()).inner_margin(MARGIN);
            egui::CentralPanel::default().frame(frame).show(ui, |ui| {
                ui.vertical_centered(|ui| ui.add(egui::Label::new(text.clone()).wrap()));
            });
        });
    }

    /// Hold the sign above the brush in the painting `hand`, facing the user, until its text is old
    pub(super) fn place(&self, renderer: &mut Renderer, queue: &wgpu::Queue, wearer: &Wearer, hand: Option<&Hand>, figure: &Figure) {
        let fresh = self.written.is_some_and(|written| written.elapsed() < SHOWN);
        let place = hand.filter(|_| fresh).and_then(|hand| {
            let center = hand.tip + Vec3::Y * ABOVE;
            Some((center, facing(center, wearer.eyes[0].position)?))
        });
        self.sign.place(renderer, queue, place, WIDTH, figure.model_from_room());
    }
}
