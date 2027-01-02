use glam::{Quat, Vec2, Vec3};
use openxr::{Action, ActionSet, ActiveActionSet, Binding, Instance, Path, Posef, Session, Space, SpaceLocationFlags, SystemId, Time, Vector2f, Vulkan};

use crate::Hand;

/// The user's hands in OpenXR, the left one first
const SIDES: [&str; 2] = ["/user/hand/left", "/user/hand/right"];

/// Kinds of controllers and what their grip button and thumbstick are called; the trigger has the same
/// name on all. The VR software translates these for controllers that are not listed.
const CONTROLLERS: [(&str, &str, &str); 4] = [
    ("/interaction_profiles/oculus/touch_controller", "squeeze/value", "thumbstick"),
    ("/interaction_profiles/valve/index_controller", "squeeze/value", "thumbstick"),
    ("/interaction_profiles/htc/vive_controller", "squeeze/click", "trackpad"),
    ("/interaction_profiles/microsoft/motion_controller", "squeeze/click", "thumbstick"),
];

/// How far the grip button goes in to take hold, and how far back to let go.
/// The gap keeps a half-pressed button from flickering.
const TAKE_HOLD: f32 = 0.6;
const LET_GO: f32 = 0.4;

/// The front of a PICO 4 Ultra controller in the aim pose SteamVR gives, in meters, from the `tip` part
/// of PICO's own SteamVR driver. That aim pose starts about 4 cm above the front.
const PICO_TIP: Vec3 = Vec3::new(0.0, -0.04, 0.02);

/// The controllers of a VR session
pub(crate) struct Controllers {
    actions: ActionSet,
    grip: Action<f32>,
    trigger: Action<f32>,
    stick: Action<Vector2f>,
    sides: [Path; 2],
    palms: [Space; 2],
    aims: [Space; 2],
    tip: Vec3,
    is_pico: bool,
    gripping: [bool; 2],
}

impl Controllers {
    /// Connect the controllers to `session`, which takes this only once
    pub(crate) fn attach(instance: &Instance, system: SystemId, session: &Session<Vulkan>) -> Result<Controllers, String> {
        let text = |error: openxr::sys::Result| error.to_string();
        let sides = [instance.string_to_path(SIDES[0]).map_err(text)?, instance.string_to_path(SIDES[1]).map_err(text)?];

        let actions = instance.create_action_set("hands", "Hands", 0).map_err(text)?;
        let pose = actions.create_action::<Posef>("hand_pose", "Hand position", &sides).map_err(text)?;
        let aim = actions.create_action::<Posef>("hand_aim", "Brush position", &sides).map_err(text)?;
        let grip = actions.create_action::<f32>("hold_model", "Hold the model", &sides).map_err(text)?;
        let trigger = actions.create_action::<f32>("trigger", "Paint", &sides).map_err(text)?;
        let stick = actions.create_action::<Vector2f>("stick", "Brush size and opacity, undo and redo", &sides).map_err(text)?;

        let mut known = 0;
        for (profile, grip_button, thumbstick) in CONTROLLERS {
            let mut bindings = Vec::new();
            for side in SIDES {
                let path = |input: &str| instance.string_to_path(&format!("{side}/input/{input}")).map_err(text);
                bindings.push(Binding::new(&pose, path("grip/pose")?));
                bindings.push(Binding::new(&aim, path("aim/pose")?));
                bindings.push(Binding::new(&trigger, path("trigger/value")?));
                bindings.push(Binding::new(&grip, path(grip_button)?));
                bindings.push(Binding::new(&stick, path(thumbstick)?));
            }

            match instance.suggest_interaction_profile_bindings(instance.string_to_path(profile).map_err(text)?, &bindings) {
                Ok(()) => known += 1,
                Err(error) => log::info!("the VR software does not know {profile}: {error}"),
            }
        }
        if known == 0 {
            return Err("the VR software knows none of the supported controllers".into());
        }

        session.attach_action_sets(&[&actions]).map_err(text)?;
        let space = |action: &Action<Posef>, side| action.create_space(session, side, Posef::IDENTITY).map_err(text);
        let palms = [space(&pose, sides[0])?, space(&pose, sides[1])?];
        let aims = [space(&aim, sides[0])?, space(&aim, sides[1])?];

        // PICO controllers report themselves as another kind, so only the headset tells them apart
        let headset = instance.system_properties(system).map_err(text)?.system_name;
        let is_pico = headset.to_lowercase().contains("pico");
        log::info!("VR headset {headset:?}, PICO controllers: {is_pico}");
        let tip = if is_pico { PICO_TIP } else { Vec3::ZERO };
        Ok(Controllers { actions, grip, trigger, stick, sides, palms, aims, tip, is_pico, gripping: [false; 2] })
    }

    pub(crate) fn is_pico(&self) -> bool {
        self.is_pico
    }

    /// Where the hands are in `room` at `time` and what they do now
    pub(crate) fn locate(&mut self, session: &Session<Vulkan>, room: &Space, time: Time) -> Result<[Option<Hand>; 2], String> {
        session.sync_actions(&[ActiveActionSet::new(&self.actions)]).map_err(|error| error.to_string())?;

        let mut hands = [None; 2];
        for (index, hand) in hands.iter_mut().enumerate() {
            let squeeze = pressed(&self.grip, session, self.sides[index])?;
            let trigger = pressed(&self.trigger, session, self.sides[index])?;
            let stick = tilt(&self.stick, session, self.sides[index])?;
            let gripping = grips(self.gripping[index], squeeze);
            self.gripping[index] = gripping;

            let palm = locate(&self.palms[index], room, time)?;
            let aim = locate(&self.aims[index], room, time)?;
            *hand = palm.zip(aim).map(|((position, rotation), (aim_position, aim_rotation))| {
                let tip = aim_position + aim_rotation * self.tip;
                Hand { position, rotation, aim_position, aim_rotation, tip, trigger, squeeze, gripping, stick }
            });
        }
        Ok(hands)
    }
}

/// How far a button is pressed, from 0 to 1; 0 while the controller is off or another program has the focus
fn pressed(button: &Action<f32>, session: &Session<Vulkan>, side: Path) -> Result<f32, String> {
    let state = button.state(session, side).map_err(|error| error.to_string())?;
    Ok(if state.is_active { state.current_state.clamp(0.0, 1.0) } else { 0.0 })
}

/// How far a thumbstick is tilted; zero while the controller is off or another program has the focus
fn tilt(stick: &Action<Vector2f>, session: &Session<Vulkan>, side: Path) -> Result<Vec2, String> {
    let state = stick.state(session, side).map_err(|error| error.to_string())?;
    Ok(if state.is_active { Vec2::new(state.current_state.x, state.current_state.y).clamp(Vec2::NEG_ONE, Vec2::ONE) } else { Vec2::ZERO })
}

/// The position and rotation of `space` in `room`, or `None` while the headset does not know
fn locate(space: &Space, room: &Space, time: Time) -> Result<Option<(Vec3, Quat)>, String> {
    let located = space.locate(room, time).map_err(|error| error.to_string())?;
    let (position, rotation) = (located.pose.position, located.pose.orientation);
    let known = located.location_flags.contains(SpaceLocationFlags::POSITION_VALID | SpaceLocationFlags::ORIENTATION_VALID);
    Ok(known.then(|| (Vec3::new(position.x, position.y, position.z), Quat::from_xyzw(rotation.x, rotation.y, rotation.z, rotation.w).normalize())))
}

/// Whether a button pressed by `squeeze` (0 to 1) holds, given whether it did before
fn grips(before: bool, squeeze: f32) -> bool {
    squeeze >= if before { LET_GO } else { TAKE_HOLD }
}
