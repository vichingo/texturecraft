use egui::{Color32, FontId, Rect, pos2, vec2};
use texturecraft_engine::geom::glam::Vec3;
use texturecraft_render::{Renderer, wgpu};
use texturecraft_xr::{Hand, Wearer};

use super::brush_hands::FLICK;
use super::figure::Figure;
use super::picture_maker::{PictureMaker, Sign, facing};
use super::symbol::Symbol;
use super::thumbstick::Thumbstick;
use crate::i18n::tr;
use crate::vr_settings::PaintingHand;

const PIXELS: [u32; 2] = [256, 256];

/// Width of a sign in the room, in meters
const WIDTH: f32 = 0.028;

/// How far the signs are from the middle of the thumbstick, in meters: on the outer side of the controller, on the
/// side of the other hand, and in front. The plate is not centered on the thumbstick; this leaves the same small gap.
const OUTER: f32 = 0.042;
const INNER: f32 = 0.061;
const FRONT: f32 = 0.047;

const ACTIONS: [Action; 3] = [Action::Undo, Action::Redo, Action::GrabBrush];

pub(super) const BACKGROUND: Color32 = Color32::from_gray(28);
pub(super) const INK: Color32 = Color32::WHITE;

/// What the hand that does not paint can do
#[derive(Clone, Copy)]
enum Action {
    Undo,
    Redo,
    GrabBrush,
}

impl Action {
    fn symbol(self) -> Symbol {
        match self {
            Action::Undo => Symbol::Undo,
            Action::Redo => Symbol::Redo,
            Action::GrabBrush => Symbol::GrabBrush,
        }
    }
}

/// Signs around the controller of the hand that does not paint, which tell what it does
pub(super) struct ControllerSigns {
    signs: [(Action, Sign); 3],
    /// Which signs are lit, or `None` before the first picture
    lit: [Option<bool>; 3],
}

impl ControllerSigns {
    pub(super) fn new(renderer: &mut Renderer, device: &wgpu::Device) -> ControllerSigns {
        ControllerSigns { signs: ACTIONS.map(|action| (action, Sign::new(renderer, device, PIXELS))), lit: [None; 3] }
    }

    /// Draw the signs again that were just lit or went out: while their button works, and the magnet already
    /// when it `can_pull` the brush
    pub(super) fn light(&mut self, maker: &mut PictureMaker, device: &wgpu::Device, queue: &wgpu::Queue, hand: Option<&Hand>, can_pull: bool) {
        for ((action, sign), lit) in self.signs.iter().zip(&mut self.lit) {
            let pressed = match action {
                Action::Undo => hand.is_some_and(|hand| hand.stick.x <= -FLICK),
                Action::Redo => hand.is_some_and(|hand| hand.stick.x >= FLICK),
                Action::GrabBrush => can_pull,
            };
            if *lit != Some(pressed) {
                *lit = Some(pressed);
                maker.draw(device, queue, sign, |ui| draw_symbol(ui, action.symbol(), pressed));
            }
        }
    }

    /// Hold the signs on the axes of the thumbstick of the controller in `hand`, which is not the `painting` one, facing the user
    pub(super) fn place(&self, renderer: &mut Renderer, queue: &wgpu::Queue, wearer: &Wearer, hand: Option<&Hand>, painting: PaintingHand, figure: &Figure) {
        let (controller, left, right) = match painting {
            PaintingHand::Right => (0, OUTER, INNER),
            PaintingHand::Left => (1, INNER, OUTER),
        };
        let Thumbstick { middle, axes } = Thumbstick::of(controller);
        for (action, sign) in &self.signs {
            let way = match action {
                Action::Undo => Vec3::NEG_X * left,
                Action::Redo => Vec3::X * right,
                Action::GrabBrush => Vec3::NEG_Z * FRONT,
            };
            let place = hand.and_then(|hand| {
                let center = hand.aim_position + hand.aim_rotation * (middle + axes * way);
                Some((center, facing(center, wearer.eyes[0].position)?))
            });
            sign.place(renderer, queue, place, WIDTH, figure.model_from_room());
        }
    }
}

/// A symbol with its word below, in reversed colors while it is pressed
pub(super) fn draw_symbol(ui: &mut egui::Ui, symbol: Symbol, pressed: bool) {
    let (background, ink) = if pressed { (INK, BACKGROUND) } else { (BACKGROUND, INK) };
    let all = ui.max_rect();
    let painter = ui.painter();
    painter.rect_filled(all, 0.0, background);

    let square = Rect::from_center_size(pos2(all.center().x, all.top() + all.height() * 0.4), vec2(1.0, 1.0) * all.height() * 0.55);
    symbol.draw(painter, square, ink);
    let word = pos2(all.center().x, all.bottom() - all.height() * 0.06);
    painter.text(word, egui::Align2::CENTER_BOTTOM, tr(symbol.word()), FontId::proportional(all.height() * 0.17), ink);
}
