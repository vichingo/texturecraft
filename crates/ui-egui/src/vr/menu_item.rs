use super::symbol::Symbol;
use super::window_command::WindowCommand;
use crate::i18n::{n_, tr};
use crate::vr_settings::{BrushScaling, PaintingHand, VrSettings};

/// The menus that open from the two floating buttons
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Menu {
    Settings,
    Files,
}

/// A row of an open menu
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MenuItem {
    PaintingHand,
    BrushScaling,
    Save,
    LeaveVr,
}

impl Menu {
    pub(super) const ALL: [Menu; 2] = [Menu::Settings, Menu::Files];

    pub(super) fn symbol(self) -> Symbol {
        match self {
            Menu::Settings => Symbol::Settings,
            Menu::Files => Symbol::Files,
        }
    }

    pub(super) fn items(self) -> [MenuItem; 2] {
        match self {
            Menu::Settings => [MenuItem::PaintingHand, MenuItem::BrushScaling],
            Menu::Files => [MenuItem::Save, MenuItem::LeaveVr],
        }
    }
}

impl MenuItem {
    /// The translated name, and the value it has now if it is a setting
    pub(super) fn texts(self, settings: VrSettings) -> (&'static str, Option<&'static str>) {
        match self {
            MenuItem::PaintingHand => (tr("Painting hand"), Some(tr(settings.painting_hand.label()))),
            MenuItem::BrushScaling => (tr("Brush when resizing the model"), Some(tr(settings.brush_scaling.label()))),
            MenuItem::Save => (tr(n_("Save project")), None),
            MenuItem::LeaveVr => (tr(n_("Leave VR")), None),
        }
    }

    /// What a press asks for; a setting goes to its other value
    pub(super) fn command(self, settings: VrSettings) -> WindowCommand {
        match self {
            MenuItem::PaintingHand => WindowCommand::ChangeSettings(VrSettings {
                painting_hand: match settings.painting_hand {
                    PaintingHand::Left => PaintingHand::Right,
                    PaintingHand::Right => PaintingHand::Left,
                },
                ..settings
            }),
            MenuItem::BrushScaling => WindowCommand::ChangeSettings(VrSettings {
                brush_scaling: match settings.brush_scaling {
                    BrushScaling::WithModel => BrushScaling::SameInHand,
                    BrushScaling::SameInHand => BrushScaling::WithModel,
                },
                ..settings
            }),
            MenuItem::Save => WindowCommand::Save,
            MenuItem::LeaveVr => WindowCommand::LeaveVr,
        }
    }
}
