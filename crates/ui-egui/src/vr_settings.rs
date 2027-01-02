//! What the user can choose about VR (Settings > VR options)

use serde::{Deserialize, Serialize};

mod brush_scaling;
mod painting_hand;

pub use brush_scaling::BrushScaling;
pub use painting_hand::PaintingHand;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct VrSettings {
    pub painting_hand: PaintingHand,
    pub brush_scaling: BrushScaling,
}
