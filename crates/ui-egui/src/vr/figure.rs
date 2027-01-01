use texturecraft_engine::geom::OrbitCamera;
use texturecraft_engine::geom::glam::{Quat, Vec3};
use texturecraft_xr::Eye;

/// The largest side of the model in the room, in meters: a figure to hold in the hand
const FIGURE_SIZE: f32 = 0.6;

/// Where the model first stands, as seen from the head, in meters
const AHEAD: f32 = 0.8;
const BELOW: f32 = 0.2;

const SMALLEST_MODEL: f32 = 1e-4;

/// The model as an object in the room
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Figure {
    /// Middle and largest side of the model, in its own units
    center: Vec3,
    radius: f32,
    /// Room meters per model unit
    scale: f32,
    /// Where the middle of the model is in the room, and how the model is turned
    position: Vec3,
    rotation: Quat,
}

impl Figure {
    /// Stand a model with the box `bounds` in front of `eyes`, facing them
    pub(super) fn in_front_of(eyes: &[Eye; 2], (low, high): (Vec3, Vec3)) -> Figure {
        let head = (eyes[0].position + eyes[1].position) * 0.5;
        let gaze = eyes[0].rotation * Vec3::NEG_Z;
        let ahead = Vec3::new(gaze.x, 0.0, gaze.z).try_normalize().unwrap_or(Vec3::NEG_Z);

        let size = high - low;
        let largest = size.max_element();
        let largest = if largest.is_finite() { largest.max(SMALLEST_MODEL) } else { 1.0 };
        let center = (low + high) * 0.5;

        // Models face +Z
        let toward_head = -ahead;
        Figure {
            center: if center.is_finite() { center } else { Vec3::ZERO },
            radius: largest * 0.5,
            scale: FIGURE_SIZE / largest,
            position: head + ahead * AHEAD - Vec3::Y * BELOW,
            rotation: Quat::from_rotation_y(toward_head.x.atan2(toward_head.z)),
        }
    }

    /// The camera that sees the model as `eye` sees it in the room
    pub(super) fn camera(&self, eye: &Eye) -> OrbitCamera {
        let to_model = self.rotation.inverse();
        let position = self.center + to_model * (eye.position - self.position) / self.scale;
        let orient = (to_model * eye.rotation).normalize();

        // The distance only sets the clip planes: close enough to bring the near one to a few millimeters
        let distance = self.radius;
        OrbitCamera {
            target: position - orient * Vec3::Z * distance,
            distance,
            fov: (eye.half_height.atan() * 2.0).to_degrees(),
            scene_radius: self.radius,
            ortho: false,
            free: true,
            orient,
            ..OrbitCamera::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: Vec3 = Vec3::new(-40.0, 0.0, -10.0);
    const HIGH: Vec3 = Vec3::new(40.0, 180.0, 30.0);

    /// Eyes of a tilted head that looks along +X
    fn eyes() -> [Eye; 2] {
        let rotation = Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) * Quat::from_rotation_x(-0.2) * Quat::from_rotation_z(0.1);
        let head = Vec3::new(1.0, 1.6, -2.0);
        [-0.032, 0.032].map(|side| Eye { position: head + rotation * Vec3::X * side, rotation, half_height: 1.1, size: [2000, 2200] })
    }

    /// Where `eye` sees a point of the room, from -1 to 1 over its picture
    fn seen(eye: &Eye, point: Vec3) -> [f32; 2] {
        let local = eye.rotation.inverse() * (point - eye.position);
        let half_width = eye.half_height * eye.size[0] as f32 / eye.size[1] as f32;
        [local.x / -local.z / half_width, local.y / -local.z / eye.half_height]
    }

    #[test]
    fn the_camera_shows_the_model_where_the_figure_stands() {
        let eyes = eyes();
        let figure = Figure::in_front_of(&eyes, (LOW, HIGH));
        for eye in &eyes {
            let aspect = eye.size[0] as f32 / eye.size[1] as f32;
            let view_projection = figure.camera(eye).view_proj(aspect);
            for corner in [LOW, HIGH, Vec3::new(LOW.x, HIGH.y, LOW.z)] {
                let in_room = figure.position + figure.rotation * (corner - figure.center) * figure.scale;
                let expected = seen(eye, in_room);
                let drawn = view_projection.project_point3(corner);

                const TOLERANCE: f32 = 1e-3;
                assert!((drawn.x - expected[0]).abs() < TOLERANCE && (drawn.y - expected[1]).abs() < TOLERANCE, "{drawn} is not {expected:?}");
                assert!((0.0..1.0).contains(&drawn.z), "inside the clip planes");
            }
        }
    }

    #[test]
    fn the_model_stands_upright_and_faces_the_head() {
        let eyes = eyes();
        let figure = Figure::in_front_of(&eyes, (LOW, HIGH));
        let toward_head = eyes[0].position - figure.position;

        assert!((figure.rotation * Vec3::Z).dot(Vec3::new(toward_head.x, 0.0, toward_head.z).normalize()) > 0.99);
        assert!((figure.rotation * Vec3::Y).dot(Vec3::Y) > 0.999);
    }
}
