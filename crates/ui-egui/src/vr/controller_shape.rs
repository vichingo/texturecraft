use texturecraft_engine::geom::glam::{Mat3, Vec3};
use texturecraft_render::OverlayQuad;
use texturecraft_xr::{Eye, Hand};

use super::figure::Figure;

/// Half the width of the bar that stands for a controller, in meters
const HALF_WIDTH: f32 = 0.008;

const OPEN_COLOR: [f32; 3] = [0.75, 0.75, 0.75];
const GRIPPING_COLOR: [f32; 3] = [0.95, 0.5, 0.15];

/// How light the sides along X, Y and Z are, so their edges can be told apart
const SIDE_LIGHT: [f32; 3] = [0.7, 1.0, 0.5];

/// The sides that `eye` sees of a bar from the palm of `hand` to the front of its controller, in units
/// of the model
pub(super) fn controller_shape(hand: &Hand, eye: &Eye, figure: &Figure) -> Vec<OverlayQuad> {
    let color = if hand.gripping { GRIPPING_COLOR } else { OPEN_COLOR };

    let length = hand.tip - hand.position;
    let Some(along) = length.try_normalize() else { return Vec::new() };
    let across = along.any_orthonormal_vector();
    let turn = Mat3::from_cols(across, along.cross(across), along);
    let center = (hand.position + hand.tip) * 0.5;
    let half_size = Vec3::new(HALF_WIDTH, HALF_WIDTH, length.length() * 0.5);

    let mut quads = Vec::new();
    for (axis, light) in SIDE_LIGHT.into_iter().enumerate() {
        let [across, along] = [Vec3::AXES[(axis + 1) % 3], Vec3::AXES[(axis + 2) % 3]].map(|edge| edge * half_size);
        for outward in [Vec3::AXES[axis], -Vec3::AXES[axis]] {
            let middle = outward * half_size;
            let in_room = |point: Vec3| center + turn * point;

            // Overlay sides do not hide each other, so the far ones are left out
            if (eye.position - in_room(middle)).dot(turn * outward) > 0.0 {
                let corners = [-across - along, across - along, across + along, along - across];
                quads.push(OverlayQuad {
                    corners: corners.map(|corner| figure.to_model(in_room(middle + corner))),
                    color: color.map(|part| part * light),
                    opacity: 1.0,
                });
            }
        }
    }
    quads
}
