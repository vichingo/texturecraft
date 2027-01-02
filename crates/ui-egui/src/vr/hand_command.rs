use texturecraft_engine::geom::glam::Vec3;

use super::window_command::WindowCommand;

/// What the hands in the headset ask the window to do with the project
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum HandCommand {
    /// Paint the surface nearest to a point of the model, at most `reach` away, in units of the model
    Paint {
        point: Vec3,
        reach: f32,
    },
    /// The stroke is finished
    Lift,
    Undo,
    Redo,
    /// Make the brush this many times as large
    Resize(f32),
    /// The model grew this many times in the room, and the brush keeps its size in the hand
    Rescale(f32),
    /// The brush stays at this place beside the controller, in meters as a right hand holds it
    PlaceBrush(Vec3),
    /// Add this to the opacity of the stroke, which goes from 0 to 1
    Strengthen(f32),
    Window(WindowCommand),
}
