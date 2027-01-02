use texturecraft_engine::geom::glam::Vec3;
use texturecraft_engine::geom::{Bvh, Mesh};
use texturecraft_engine::paint::nearest_surface_filtered;
use texturecraft_render::OverlayQuad;

use super::figure::Figure;

const SEGMENTS: usize = 48;

/// Half the width of the light line and of the dark line under it, which keeps it visible on any
/// color, in meters
const HALF_LINE: f32 = 0.0004;
const HALF_OUTLINE: f32 = 0.0009;

const LINE_COLOR: [f32; 3] = [1.0; 3];
const OUTLINE_COLOR: [f32; 3] = [0.0; 3];

/// How far the ring floats above the surface, in meters
const LIFT: f32 = 0.0008;

/// The ring of a tiny brush stays this large, in meters, so the eyes can find it
const SMALLEST_RING: f32 = 0.002;

/// A ring that shows the size of the brush and where it paints, in units of the model: on the surface
/// within `reach` of `tip`, or around the tip and facing `eye` when it touches nothing
pub(super) fn brush_ring(surface: (&Mesh, &Bvh), tip: Vec3, reach: f32, radius: f32, eye: Vec3, figure: &Figure) -> Vec<OverlayQuad> {
    let nearest = |point, distance| nearest_surface_filtered(surface.0, surface.1, point, distance, &|_| true);
    let radius = radius.max(figure.to_model_length(SMALLEST_RING));
    let lift = figure.to_model_length(LIFT);

    let touched = nearest(tip, reach);
    let (center, normal) = touched.as_ref().map_or((tip, eye - tip), |hit| (hit.pos, hit.nrm));
    let Some(normal) = normal.try_normalize() else { return Vec::new() };
    let (across, up) = normal.any_orthonormal_pair();

    // Each point and the direction in the surface away from the middle
    let points: Vec<(Vec3, Vec3)> = (0..SEGMENTS)
        .map(|index| {
            let (sine, cosine) = (index as f32 / SEGMENTS as f32 * std::f32::consts::TAU).sin_cos();
            let outward = across * cosine + up * sine;
            let flat = center + outward * radius;
            let on_surface = touched.as_ref().and_then(|_| nearest(flat, radius));
            on_surface.map_or((flat + normal * lift, outward), |hit| (hit.pos + hit.nrm * lift, outward))
        })
        .collect();

    let mut quads = Vec::with_capacity(SEGMENTS * 2);
    for (half_width, color) in [(HALF_OUTLINE, OUTLINE_COLOR), (HALF_LINE, LINE_COLOR)] {
        let half_width = figure.to_model_length(half_width);
        for (index, (start, start_outward)) in points.iter().enumerate() {
            let (end, end_outward) = points[(index + 1) % SEGMENTS];
            quads.push(OverlayQuad {
                corners: [
                    *start - *start_outward * half_width,
                    *start + *start_outward * half_width,
                    end + end_outward * half_width,
                    end - end_outward * half_width,
                ],
                color,
                opacity: 1.0,
            });
        }
    }
    quads
}
