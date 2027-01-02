use serde::{Deserialize, Serialize};

use crate::i18n::n_;

/// What happens to the brush when the hands make the model larger or smaller
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum BrushScaling {
    /// The brush stays as large as it is in the hand, so a larger model takes finer detail
    SameInHand,
    /// The brush covers the same part of the model at any size. An unknown value from a newer
    /// settings file also loads as this, which serde wants last.
    #[default]
    #[serde(other)]
    WithModel,
}

impl BrushScaling {
    pub const ALL: [BrushScaling; 2] = [BrushScaling::WithModel, BrushScaling::SameInHand];

    /// The English label, translated where it is shown
    pub fn label(self) -> &'static str {
        match self {
            BrushScaling::WithModel => n_("Resizes with the model"),
            BrushScaling::SameInHand => n_("Stays the same size in the hand"),
        }
    }
}
