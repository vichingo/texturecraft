use egui::{Color32, FontId, Rect, pos2, vec2};
use texturecraft_engine::geom::glam::{Quat, Vec3};
use texturecraft_render::{Renderer, wgpu};
use texturecraft_xr::Hand;

use super::brush_hands::FLICK;
use super::figure::Figure;
use super::picture_maker::{PictureMaker, Sign};
use super::symbol::Symbol;
use crate::i18n::tr;
use crate::vr_settings::PaintingHand;

const PIXELS: [u32; 2] = [256, 256];

/// Width of a sign in the room, in meters
const WIDTH: f32 = 0.032;

/// The foot of the thumbstick of the left PICO 4 Ultra controller, from where its driver puts the model, in
/// meters, and how far the top plate around it slopes down to the front, in radians. Measured on that model.
const STICK: Vec3 = Vec3::new(-0.0142, 0.003, 0.041);
const SLOPE: f32 = 0.41;

/// How far the signs are from the thumbstick, in meters, just outside the left controller. The stick is not
/// in the middle of the plate.
const OUTWARD: f32 = 0.045;
const INWARD: f32 = 0.065;
const FRONT: f32 = 0.043;

const SYMBOLS: [Symbol; 3] = [Symbol::Undo, Symbol::Redo, Symbol::GrabBrush];

const BACKGROUND: Color32 = Color32::from_gray(28);
const INK: Color32 = Color32::WHITE;

/// Signs around the controller of the hand that does not paint, which tell what it does
pub(super) struct ControllerSigns {
    signs: [(Symbol, Sign); 3],
    /// Which signs are lit, or `None` before the first picture
    lit: [Option<bool>; 3],
}

impl ControllerSigns {
    pub(super) fn new(renderer: &mut Renderer, device: &wgpu::Device) -> ControllerSigns {
        ControllerSigns { signs: SYMBOLS.map(|symbol| (symbol, Sign::new(renderer, device, PIXELS))), lit: [None; 3] }
    }

    /// Draw the signs again that were just lit or went out: while their button works, and the magnet already
    /// when it `can_pull` the brush
    pub(super) fn light(&mut self, maker: &mut PictureMaker, device: &wgpu::Device, queue: &wgpu::Queue, hand: Option<&Hand>, can_pull: bool) {
        for ((symbol, sign), lit) in self.signs.iter().zip(&mut self.lit) {
            let pressed = match symbol {
                Symbol::Undo => hand.is_some_and(|hand| hand.stick.x <= -FLICK),
                Symbol::Redo => hand.is_some_and(|hand| hand.stick.x >= FLICK),
                Symbol::GrabBrush => can_pull,
            };
            if *lit != Some(pressed) {
                *lit = Some(pressed);
                maker.draw(device, queue, sign, |ui| draw(ui, *symbol, pressed));
            }
        }
    }

    /// Hold the signs around the controller in `hand`, which is not the `painting` one: flat in its top plate
    /// and on the axes of its thumbstick
    pub(super) fn place(&self, renderer: &mut Renderer, queue: &wgpu::Queue, hand: Option<&Hand>, painting: PaintingHand, figure: &Figure) {
        // The right controller is the mirror image of the left one
        let (stick, left, right) = match painting {
            PaintingHand::Right => (STICK, OUTWARD, INWARD),
            PaintingHand::Left => (Vec3::new(-STICK.x, STICK.y, STICK.z), INWARD, OUTWARD),
        };
        let plate = Quat::from_rotation_x(-SLOPE);
        for (symbol, sign) in &self.signs {
            let along = match symbol {
                Symbol::Undo => Vec3::NEG_X * left,
                Symbol::Redo => Vec3::X * right,
                Symbol::GrabBrush => Vec3::NEG_Z * FRONT,
            };
            let place = hand.map(|hand| (hand.aim_position + hand.aim_rotation * (stick + plate * along), hand.aim_rotation * plate));
            sign.place(renderer, queue, place, WIDTH, figure.model_from_room());
        }
    }
}

/// A symbol with its word below, in reversed colors while it is pressed
fn draw(ui: &mut egui::Ui, symbol: Symbol, pressed: bool) {
    let (background, ink) = if pressed { (INK, BACKGROUND) } else { (BACKGROUND, INK) };
    let all = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(all, 0.0, background);

    let square = Rect::from_center_size(pos2(all.center().x, all.top() + all.height() * 0.4), vec2(1.0, 1.0) * all.height() * 0.55);
    symbol.draw(painter, square, ink);
    let word = pos2(all.center().x, all.bottom() - all.height() * 0.06);
    painter.text(word, egui::Align2::CENTER_BOTTOM, tr(symbol.word()), FontId::proportional(all.height() * 0.17), ink);
}
