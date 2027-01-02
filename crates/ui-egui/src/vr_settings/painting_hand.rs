use serde::{Deserialize, Serialize};

use crate::i18n::n_;

/// The hand that holds the brush; the other one undoes and redoes
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PaintingHand {
    Left,
    /// An unknown value from a newer settings file also loads as this, which serde wants last
    #[default]
    #[serde(other)]
    Right,
}

impl PaintingHand {
    pub const ALL: [PaintingHand; 2] = [PaintingHand::Right, PaintingHand::Left];

    /// The English label, translated where it is shown
    pub fn label(self) -> &'static str {
        match self {
            PaintingHand::Right => n_("Right hand"),
            PaintingHand::Left => n_("Left hand"),
        }
    }
}
