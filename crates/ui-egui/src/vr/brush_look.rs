/// What the headset shows of the brush
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BrushLook {
    /// In units of the model
    pub(super) radius: f32,
    /// How strong a stroke is, from 0 to 1
    pub(super) opacity: f32,
    /// The part of the radius that paints at full strength, from 0 to 1; it fades out from there
    pub(super) hardness: f32,
}
