use glam::{Quat, Vec3};

/// A controller in the user's hand for one frame: where it is in the room and what it does.
/// The room is in meters with +Y up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hand {
    /// The palm that holds the controller
    pub position: Vec3,
    pub rotation: Quat,
    /// The front of the controller
    pub tip: Vec3,
    /// Whether the grip button is squeezed
    pub gripping: bool,
}
