use crate::{Eye, Hand};

/// Where the eyes and hands of the user are in one frame, the left one first
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Wearer {
    pub eyes: [Eye; 2],
    /// A hand is `None` while the headset does not know where its controller is
    pub hands: [Option<Hand>; 2],
}
