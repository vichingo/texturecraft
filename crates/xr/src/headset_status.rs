use crate::Headset;

/// What looking for a headset found
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum HeadsetStatus {
    /// No OpenXR runtime is installed, or VR is not available on this system
    #[default]
    NoRuntime,
    /// The runtime is installed but its software is not running; asking it would start it
    RuntimeNotRunning,
    /// The runtime is running without a headset
    NoHeadset,
    /// A headset is ready to use
    Ready(Headset),
    /// The runtime could not be asked, and why
    Failed(String),
}
