/// What the hands do with the brush now
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BrushState {
    Ready,
    Painting,
    /// The other hand pulls it to another place beside the controller
    Moving,
}
