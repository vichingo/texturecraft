use std::f32::consts::{PI, TAU};

use texturecraft_engine::geom::glam::Vec3;
use texturecraft_render::OverlayQuad;

use super::brush_look::BrushLook;

const RINGS: usize = 8;
const SEGMENTS: usize = 32;

/// Linear RGB, and how light the rim is compared to the middle, which makes it look round
const COLOR: [f32; 3] = [0.01, 0.16, 0.8];
const RIM_LIGHT: f32 = 0.5;

/// How much the two spheres cover at full opacity. Together they still let the model show through.
const FULL_SIZE_COVER: f32 = 0.45;
const FULL_STRENGTH_COVER: f32 = 0.55;

/// The brush while a hand moves it: a ball with this color and coarse flat sides, from pole to pole and
/// around. The sides away from the light are this light.
const MOVING_COLOR: [f32; 3] = [1.0, 0.25, 0.0];
const MOVING_COVER: f32 = 0.6;
const SIDES: [usize; 2] = [6, 10];
const SHADE: f32 = 0.45;

/// A see-through sphere as large as the brush at `center`, and one inside it for the part that paints at
/// full strength. They cover more the stronger the brush is. All in units of the model.
pub(super) fn brush_spheres(center: Vec3, look: BrushLook, eye: Vec3) -> Vec<OverlayQuad> {
    let mut quads = sphere(center, look.radius, eye, FULL_SIZE_COVER * look.opacity);
    quads.extend(sphere(center, look.radius * look.hardness, eye, FULL_STRENGTH_COVER * look.opacity));
    quads
}

/// The side of a sphere that `eye` sees, or nothing from inside it
fn sphere(center: Vec3, radius: f32, eye: Vec3, opacity: f32) -> Vec<OverlayQuad> {
    let distance = (eye - center).length();
    if radius <= 0.0 || opacity <= 0.0 || distance <= radius {
        return Vec::new();
    }

    let toward = (eye - center) / distance;
    let (across, up) = toward.any_orthonormal_pair();
    let widest = (radius / distance).acos();
    let point = |ring: usize, segment: usize| {
        let (outward, along) = (widest * ring as f32 / RINGS as f32).sin_cos();
        let (sine, cosine) = (segment as f32 / SEGMENTS as f32 * TAU).sin_cos();
        center + radius * (toward * along + (across * cosine + up * sine) * outward)
    };

    let mut quads = Vec::with_capacity(RINGS * SEGMENTS);
    for ring in 0..RINGS {
        let light = 1.0 + (RIM_LIGHT - 1.0) * ring as f32 / RINGS as f32;
        for segment in 0..SEGMENTS {
            quads.push(OverlayQuad {
                corners: [point(ring, segment), point(ring + 1, segment), point(ring + 1, segment + 1), point(ring, segment + 1)],
                color: COLOR.map(|part| part * light),
                opacity,
            });
        }
    }
    quads
}

/// A see-through ball with flat sides as large as the brush at `center`, which shows that a hand moves it
pub(super) fn moving_ball(center: Vec3, radius: f32, eye: Vec3) -> Vec<OverlayQuad> {
    let point = |ring: usize, segment: usize| {
        let (outward, height) = (PI * ring as f32 / SIDES[0] as f32).sin_cos();
        let (sine, cosine) = (TAU * segment as f32 / SIDES[1] as f32).sin_cos();
        center + radius * Vec3::new(cosine * outward, height, sine * outward)
    };
    // From above, over the user's right shoulder
    let light = (eye - center).normalize_or_zero().any_orthonormal_vector() * 0.5 + Vec3::Y + (eye - center).normalize_or_zero();

    let mut quads = Vec::new();
    for ring in 0..SIDES[0] {
        for segment in 0..SIDES[1] {
            let corners = [point(ring, segment), point(ring + 1, segment), point(ring + 1, segment + 1), point(ring, segment + 1)];
            let middle = corners.iter().sum::<Vec3>() / 4.0;
            let outward = (middle - center).normalize_or_zero();

            // Overlay sides do not hide each other, so the far ones are left out
            if (eye - middle).dot(outward) > 0.0 {
                let lit = SHADE + (1.0 - SHADE) * outward.dot(light.normalize_or_zero()).max(0.0);
                quads.push(OverlayQuad { corners, color: MOVING_COLOR.map(|part| part * lit), opacity: MOVING_COVER });
            }
        }
    }
    quads
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_spheres_show_the_size_strength_and_soft_edge_of_the_brush() {
        let look = BrushLook { radius: 2.0, opacity: 0.5, hardness: 0.25 };
        let (center, eye) = (Vec3::ONE, Vec3::new(1.0, 1.0, 20.0));
        let quads = brush_spheres(center, look, eye);

        let reach = |quad: &OverlayQuad| (quad.corners[1] - center).length();
        assert!(quads.iter().any(|quad| (reach(quad) - 2.0).abs() < 1e-4), "the full size");
        assert!(quads.iter().any(|quad| (reach(quad) - 0.5).abs() < 1e-4), "the part at full strength");

        let strong = brush_spheres(center, BrushLook { opacity: 1.0, ..look }, eye);
        assert!(strong[0].opacity > quads[0].opacity && strong[0].opacity < 1.0, "stronger, and still see-through");
        assert!(brush_spheres(center, BrushLook { opacity: 0.0, ..look }, eye).is_empty());
    }
}
