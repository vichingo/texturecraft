use texturecraft_engine::geom::OrbitCamera;
use texturecraft_engine::geom::glam::{Mat4, Quat, Vec3};
use texturecraft_xr::{Eye, Hand};

/// The largest side of the model in the room, in meters: a figure to hold in the hand
const FIGURE_SIZE: f32 = 0.6;

/// Where the model first stands, as seen from the head, in meters
const AHEAD: f32 = 0.8;
const BELOW: f32 = 0.2;

/// How small and large the hands can make the model in the room, in meters: too small would be hard
/// to find back, and too large would reach beyond what the eyes see
const SMALLEST_FIGURE: f32 = 0.05;
const LARGEST_FIGURE: f32 = 10.0;

/// How close to the eye the model can come before the picture cuts into it, in meters
const NEAREST: f32 = 0.005;

/// The camera cuts this part of its scene radius away in front
const CUT_PART: f32 = 0.01;

/// Hands closer together than this, in meters, do not show a clear direction
const CLEAR_DISTANCE: f32 = 0.01;

const SMALLEST_MODEL: f32 = 1e-4;

/// The model as an object in the room
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Figure {
    /// Middle and largest side of the model, in its own units
    center: Vec3,
    largest: f32,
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
            largest,
            scale: FIGURE_SIZE / largest,
            position: head + ahead * AHEAD - Vec3::Y * BELOW,
            rotation: Quat::from_rotation_y(toward_head.x.atan2(toward_head.z)),
        }
    }

    /// Move and turn the model with a hand that goes from `from` to `to`
    pub(super) fn carry(&mut self, from: &Hand, to: &Hand) {
        let turn = to.rotation * from.rotation.inverse();
        self.position = to.position + turn * (self.position - from.position);
        self.rotation = (turn * self.rotation).normalize();
    }

    /// Move, turn and resize the model with two hands that go from `from` to `to`
    pub(super) fn stretch(&mut self, from: [Vec3; 2], to: [Vec3; 2]) {
        let [before, after] = [from[1] - from[0], to[1] - to[0]];
        let (mut turn, mut grow) = (Quat::IDENTITY, 1.0);
        if before.length() > CLEAR_DISTANCE && after.length() > CLEAR_DISTANCE {
            turn = small_turn(before.normalize(), after.normalize());
            let scale = self.scale * after.length() / before.length();
            grow = scale.clamp(SMALLEST_FIGURE / self.largest, LARGEST_FIGURE / self.largest) / self.scale;
        }

        let [middle_before, middle_after] = [from, to].map(|[left, right]| (left + right) * 0.5);
        self.position = middle_after + turn * (self.position - middle_before) * grow;
        self.rotation = (turn * self.rotation).normalize();
        self.scale *= grow;
    }

    /// How many times larger the model is in the room than it was as `before`
    pub(super) fn growth_since(self, before: Figure) -> f32 {
        self.scale / before.scale
    }

    /// The point of the model at `point` in the room
    pub(super) fn to_model(self, point: Vec3) -> Vec3 {
        self.center + self.rotation.inverse() * (point - self.position) / self.scale
    }

    /// How long something of `meters` in the room is in units of the model
    pub(super) fn to_model_length(self, meters: f32) -> f32 {
        meters / self.scale
    }

    /// Takes points in the room to the model
    pub(super) fn model_from_room(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(Vec3::splat(self.scale), self.rotation, self.position - self.rotation * self.center * self.scale).inverse()
    }

    /// Where `point` of the model is in the room
    #[cfg(test)]
    pub(super) fn to_room(self, point: Vec3) -> Vec3 {
        self.position + self.rotation * (point - self.center) * self.scale
    }

    /// The camera that sees the model as `eye` sees it in the room
    pub(super) fn camera(&self, eye: &Eye) -> OrbitCamera {
        let position = self.to_model(eye.position);
        let orient = (self.rotation.inverse() * eye.rotation).normalize();

        // The distance and radius only set what is cut away, which must not change with the size of the model
        let distance = NEAREST / CUT_PART / self.scale;
        OrbitCamera {
            target: position - orient * Vec3::Z * distance,
            distance,
            fov: (eye.half_height.atan() * 2.0).to_degrees(),
            scene_radius: distance,
            ortho: false,
            free: true,
            orient,
            ..OrbitCamera::default()
        }
    }
}

/// The turn from one direction to another that lies close by. `Quat::from_rotation_arc` ignores the
/// tiny turns of a slow hand between two frames.
fn small_turn(from: Vec3, to: Vec3) -> Quat {
    let axis = from.cross(to);
    let turn = Quat::from_xyzw(axis.x, axis.y, axis.z, 1.0 + from.dot(to));
    if turn.length_squared() > f32::EPSILON { turn.normalize() } else { Quat::IDENTITY }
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
                let in_room = figure.to_room(corner);
                let expected = seen(eye, in_room);
                let drawn = view_projection.project_point3(corner);

                const TOLERANCE: f32 = 1e-3;
                assert!((drawn.x - expected[0]).abs() < TOLERANCE && (drawn.y - expected[1]).abs() < TOLERANCE, "{drawn} is not {expected:?}");
                assert!((0.0..1.0).contains(&drawn.z), "inside the clip planes");
            }
        }
    }

    #[test]
    fn the_model_is_not_cut_off_close_by_or_far_away_at_any_size() {
        let eye = eyes()[0];
        let ahead = eye.rotation * Vec3::NEG_Z;
        for stretched in [0.01, 1.0, 100.0] {
            let mut figure = Figure::in_front_of(&eyes(), (LOW, HIGH));
            figure.stretch([Vec3::ZERO, Vec3::X * 0.1], [Vec3::ZERO, Vec3::X * 0.1 * stretched]);

            let view_projection = figure.camera(&eye).view_proj(1.0);
            for distance in [0.02, 1.0, 15.0] {
                let depth = view_projection.project_point3(figure.to_model(eye.position + ahead * distance)).z;
                assert!((0.0..1.0).contains(&depth), "{distance} m away, stretched {stretched}: {depth}");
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
