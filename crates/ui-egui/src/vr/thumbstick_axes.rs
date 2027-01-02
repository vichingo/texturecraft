use texturecraft_engine::geom::glam::Vec3;
use texturecraft_render::OverlayQuad;
use texturecraft_xr::Hand;

use super::figure::Figure;
use super::thumbstick::Thumbstick;

/// Set to show the axes of the thumbsticks in the headset, for developers who place something on the controllers
pub(super) const SHOW_AXES: &str = "TEXTURECRAFT_VR_AXES";

/// A mark every centimeter, and a longer one at the middle. All lengths are in meters.
const MARKS: usize = 8;
const STEP: f32 = 0.01;
const HALF_MARK: f32 = 0.0025;
const LONG_MARK: usize = 5;
const HALF_LONG_MARK: f32 = 0.006;
const HALF_LINE: f32 = 0.0005;

const RED: [f32; 3] = [1.0, 0.05, 0.05];
const GREEN: [f32; 3] = [0.05, 0.8, 0.05];
const BLUE: [f32; 3] = [0.05, 0.2, 1.0];

/// Which way each line goes, which way its marks go, and its color
const LINES: [(Vec3, Vec3, [f32; 3]); 5] =
    [(Vec3::X, Vec3::Z, RED), (Vec3::NEG_X, Vec3::Z, RED), (Vec3::NEG_Z, Vec3::X, BLUE), (Vec3::Z, Vec3::X, BLUE), (Vec3::Y, Vec3::X, GREEN)];

/// The axes of a `thumbstick` with a mark every centimeter, in units of the model: red to the sides,
/// blue to the front and the back, and green up along the shaft
pub(super) fn thumbstick_axes(hand: &Hand, thumbstick: Thumbstick, eye: Vec3, figure: &Figure) -> Vec<OverlayQuad> {
    let middle = hand.aim_position + hand.aim_rotation * thumbstick.middle;
    let turn = hand.aim_rotation * thumbstick.axes;
    let line = |from: Vec3, to: Vec3, color| {
        let across = (to - from).cross(eye - from).try_normalize()? * HALF_LINE;
        let corners = [from - across, from + across, to + across, to - across].map(|corner| figure.to_model(corner));
        Some(OverlayQuad { corners, color, opacity: 1.0 })
    };

    let mut quads = Vec::new();
    for (way, side, color) in LINES {
        let (way, side) = (turn * way, turn * side);
        quads.extend(line(middle, middle + way * STEP * MARKS as f32, color));
        for mark in 1..=MARKS {
            let place = middle + way * STEP * mark as f32;
            let half = side * if mark == LONG_MARK { HALF_LONG_MARK } else { HALF_MARK };
            quads.extend(line(place - half, place + half, color));
        }
    }
    quads
}
