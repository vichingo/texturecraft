use crate::vr_settings::VrSettings;

/// What the hands in the headset ask the window to do, beyond the project itself
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum WindowCommand {
    ChangeSettings(VrSettings),
    Save,
    LeaveVr,
}
