use texturecraft_engine::geom::glam::{Quat, Vec3};

/// The middle of the thumbstick's cap on the left and the right PICO 4 Ultra controller, from where the driver puts
/// the model, in meters. Measured on that model, like the slope.
const MIDDLES: [Vec3; 2] = [Vec3::new(-0.0142, 0.0043, 0.04), Vec3::new(0.0132, 0.0041, 0.0398)];

/// How far the shaft of the thumbstick leans to the front, in radians. The buttons beside it lean about as much.
const SLOPE: f32 = 0.485;

/// How far below the middle of the cap the thumbstick turns, in meters. The round foot of the model is part of a
/// ball around this point, so it rolls in the plate.
const PIVOT: f32 = 0.0102;

/// Where the thumbstick is on a controller and which way it points
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Thumbstick {
    pub(super) middle: Vec3,
    /// From the axes of the thumbstick, with X to the right, +Y up along its shaft and -Z to the front, to those of the controller
    pub(super) axes: Quat,
}

impl Thumbstick {
    /// The left controller has number 0 and the right one 1
    pub(super) fn of(controller: usize) -> Thumbstick {
        Thumbstick { middle: MIDDLES[controller.min(1)], axes: Quat::from_rotation_x(-SLOPE) }
    }

    /// The point around which the thumbstick leans
    pub(super) fn pivot(self) -> Vec3 {
        self.middle + self.axes * Vec3::NEG_Y * PIVOT
    }
}
