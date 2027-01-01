/// A connected headset
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Headset {
    /// The name the runtime gives the headset
    pub name: String,
    /// The OpenXR runtime that drives it, such as SteamVR
    pub runtime: String,
}
