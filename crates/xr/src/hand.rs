use glam::{Quat, Vec2, Vec3};

/// A controller in the user's hand for one frame: where it is in the room and what it does.
/// The room is in meters with +Y up.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hand {
    /// The palm that holds the controller
    pub position: Vec3,
    pub rotation: Quat,
    /// Where PICO's SteamVR driver puts the model of the controller: OpenXR's aim pose
    pub aim_position: Vec3,
    pub aim_rotation: Quat,
    /// The front of the controller
    pub tip: Vec3,
    /// How far the trigger and the grip button are pressed, from 0 to 1
    pub trigger: f32,
    pub squeeze: f32,
    /// Whether the grip button is squeezed enough to hold something
    pub gripping: bool,
    /// The thumbstick: to the right along X and to the front along Y, from -1 to 1
    pub stick: Vec2,
    pub stick_pressed: bool,
    /// X on the left controller and A on the right one
    pub lower_button: bool,
    /// Y on the left controller and B on the right one
    pub upper_button: bool,
}
