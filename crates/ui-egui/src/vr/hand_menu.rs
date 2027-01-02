use egui::{Color32, FontId, Rect, pos2, vec2};
use texturecraft_engine::geom::glam::{Quat, Vec2, Vec3};
use texturecraft_render::{Renderer, wgpu};
use texturecraft_xr::{Hand, Wearer};

use super::controller_signs::{BACKGROUND, INK, draw_symbol};
use super::figure::Figure;
use super::menu_item::{Menu, MenuItem};
use super::menu_press::MenuPress;
use super::picture_maker::{PictureMaker, Sign, facing};
use super::thumbstick::Thumbstick;
use super::window_command::WindowCommand;
use crate::vr_settings::{PaintingHand, VrSettings};

/// Pictures and sizes in the room, in meters, of the buttons and of the rows beside them
const BUTTON_PIXELS: [u32; 2] = [256, 256];
const BUTTON_WIDTH: f32 = 0.032;
const ROW_PIXELS: [u32; 2] = [1024, 256];
const ROW_WIDTH: f32 = 0.128;

/// Space between the signs, in meters. Buttons and rows are equally high.
const GAP: f32 = 0.005;

/// How far the buttons are from the thumbstick, on the outer side of the controller, in meters
const OUTWARD: f32 = 0.085;

/// How far the controller may be in front of or behind a button to touch it, in meters
const DEPTH: f32 = 0.03;

/// Two buttons that float beside the controller of the hand that does not paint, and the rows of the menu they
/// open. The front of the other controller touches them and its trigger presses them.
pub(super) struct HandMenu {
    buttons: [Slot; 2],
    rows: [Slot; 2],
    open: Option<Menu>,
    press: MenuPress,
    /// The middle of the buttons in the room and how all signs are turned, while there is a hand to hold them
    place: Option<(Vec3, Quat)>,
    touched: Option<Target>,
}

/// A place for a sign
struct Slot {
    sign: Sign,
    size: Vec2,
    drawn: Option<Look>,
}

/// What a sign shows
#[derive(Clone, Copy, PartialEq)]
struct Look {
    target: Target,
    lit: bool,
    settings: VrSettings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Target {
    Button(Menu),
    Row(MenuItem),
}

impl HandMenu {
    pub(super) fn new(renderer: &mut Renderer, device: &wgpu::Device) -> HandMenu {
        let mut slot = |pixels: [u32; 2], width: f32| Slot {
            sign: Sign::new(renderer, device, pixels),
            size: Vec2::new(width, width * pixels[1] as f32 / pixels[0] as f32),
            drawn: None,
        };
        HandMenu {
            buttons: [slot(BUTTON_PIXELS, BUTTON_WIDTH), slot(BUTTON_PIXELS, BUTTON_WIDTH)],
            rows: [slot(ROW_PIXELS, ROW_WIDTH), slot(ROW_PIXELS, ROW_WIDTH)],
            open: None,
            press: MenuPress::default(),
            place: None,
            touched: None,
        }
    }

    /// Whether the painting hand is at a button, where its brush would be in the way
    pub(super) fn is_touched(&self) -> bool {
        self.touched.is_some()
    }

    /// Hold the menu beside the controller and let the painting hand press it, unless it is `painting` a stroke.
    /// Returns what a press asks for. A trigger the menu uses is let go in `hands`.
    pub(super) fn follow(&mut self, hands: &mut [Option<Hand>; 2], wearer: &Wearer, settings: VrSettings, painting: bool) -> Option<WindowCommand> {
        let (holder, presser, outward) = match settings.painting_hand {
            PaintingHand::Right => (0, 1, -1.0),
            PaintingHand::Left => (1, 0, 1.0),
        };
        self.place = hands[holder].and_then(|hand| {
            let Thumbstick { middle, axes } = Thumbstick::of(holder);
            let center = hand.aim_position + hand.aim_rotation * (middle + axes * Vec3::X * outward * OUTWARD);
            Some((center, facing(center, wearer.eyes[0].position)?))
        });

        let tip = hands[presser].filter(|hand| !painting && !hand.gripping).map(|hand| hand.tip);
        self.touched =
            tip.and_then(|tip| self.targets(outward).into_iter().find(|(_, center, size)| self.touches(tip, *center, *size))).map(|(target, ..)| target);
        if !self.press.follow(hands, presser, self.touched.is_some()) {
            return None;
        }

        match self.touched? {
            Target::Button(menu) => {
                self.open = if self.open == Some(menu) { None } else { Some(menu) };
                None
            }
            Target::Row(item) => Some(item.command(settings)),
        }
    }

    /// Draw the signs that changed and put all where they belong
    pub(super) fn show(
        &mut self,
        maker: &mut PictureMaker,
        renderer: &mut Renderer,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        settings: VrSettings,
        figure: &Figure,
    ) {
        let outward = match settings.painting_hand {
            PaintingHand::Right => -1.0,
            PaintingHand::Left => 1.0,
        };
        let targets = self.targets(outward);
        for (index, slot) in self.buttons.iter_mut().chain(&mut self.rows).enumerate() {
            let shown = self.place.zip(targets.get(index));
            if let Some((_, (target, ..))) = shown {
                let lit = self.touched == Some(*target) || matches!(target, Target::Button(menu) if self.open == Some(*menu));
                let look = Look { target: *target, lit, settings };
                if slot.drawn != Some(look) {
                    slot.drawn = Some(look);
                    maker.draw(device, queue, &slot.sign, |ui| draw(ui, look));
                }
            }
            let place = shown.map(|((middle, turn), (_, center, _))| (middle + turn * flat(*center), turn));
            slot.sign.place(renderer, queue, place, slot.size.x, figure.model_from_room());
        }
    }

    /// Everything that shows now: the buttons and then the rows, each with its middle beside the middle of the buttons,
    /// to the right and down as the user sees it, and its size
    fn targets(&self, outward: f32) -> Vec<(Target, Vec2, Vec2)> {
        let down = |index: usize, height: f32| (index as f32 - 0.5) * (height + GAP);
        let buttons = Menu::ALL.into_iter().zip(&self.buttons).enumerate();
        let rows = self.open.into_iter().flat_map(Menu::items).zip(&self.rows).enumerate();
        let beside = outward * (BUTTON_WIDTH * 0.5 + GAP + ROW_WIDTH * 0.5);
        buttons
            .map(|(index, (menu, slot))| (Target::Button(menu), Vec2::new(0.0, down(index, slot.size.y)), slot.size))
            .chain(rows.map(|(index, (item, slot))| (Target::Row(item), Vec2::new(beside, down(index, slot.size.y)), slot.size)))
            .collect()
    }

    /// Whether a controller with its front at `tip` is at a sign of this `size` at `center`
    fn touches(&self, tip: Vec3, center: Vec2, size: Vec2) -> bool {
        self.place.is_some_and(|(middle, turn)| {
            let away = (turn.inverse() * (tip - middle) - flat(center)).abs();
            away.x <= size.x * 0.5 && away.z <= size.y * 0.5 && away.y <= DEPTH
        })
    }

    /// Where a sign that shows now is in the room
    #[cfg(test)]
    pub(super) fn place_of(&self, wanted: Target, settings: VrSettings) -> Option<Vec3> {
        let outward = if settings.painting_hand == PaintingHand::Right { -1.0 } else { 1.0 };
        let (middle, turn) = self.place?;
        let (_, center, _) = self.targets(outward).into_iter().find(|(target, ..)| *target == wanted)?;
        Some(middle + turn * flat(center))
    }
}

/// A place on the signs, whose top is at -Z
fn flat(place: Vec2) -> Vec3 {
    Vec3::new(place.x, 0.0, place.y)
}

fn draw(ui: &mut egui::Ui, look: Look) {
    match look.target {
        Target::Button(menu) => draw_symbol(ui, menu.symbol(), look.lit),
        Target::Row(item) => draw_row(ui, item, look),
    }
}

/// The name of a row, with the value of a setting below it
fn draw_row(ui: &mut egui::Ui, item: MenuItem, look: Look) {
    let (background, ink): (Color32, Color32) = if look.lit { (INK, BACKGROUND) } else { (BACKGROUND, INK) };
    let all = ui.max_rect();
    let (left, height, width) = (all.left() + all.height() * 0.15, all.height(), all.width() - all.height() * 0.3);
    ui.painter().rect_filled(all, 0.0, background);

    let (name, value) = item.texts(look.settings);
    let lines = match value {
        Some(value) => vec![(name, 0.3, 0.22), (value, 0.68, 0.28)],
        None => vec![(name, 0.5, 0.34)],
    };
    for (text, middle, size) in lines {
        // A long translation is written smaller instead of cut off
        let wanted = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(height * size), ink);
        let fits = (width / wanted.size().x).min(1.0);
        let text = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(height * size * fits), ink);
        let place = Rect::from_min_size(pos2(left, all.top() + height * middle - text.size().y * 0.5), vec2(width, text.size().y));
        ui.painter().galley(place.min, text, ink);
    }
}
