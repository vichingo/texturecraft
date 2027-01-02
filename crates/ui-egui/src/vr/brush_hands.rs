use texturecraft_engine::geom::glam::Vec3;
use texturecraft_xr::Hand;

use super::figure::Figure;
use super::hand_command::HandCommand;

/// The left and the right hand in a [`texturecraft_xr::Wearer`]
const LEFT: usize = 0;
const RIGHT: usize = 1;

/// The hand that paints; the other one undoes and redoes
pub(super) const PAINT_HAND: usize = RIGHT;
const OTHER_HAND: usize = LEFT;

/// How far the trigger goes in to start painting, and how far back to stop
const START_PAINTING: f32 = 0.25;
const STOP_PAINTING: f32 = 0.15;

/// How close to the model the brush attaches at any size, in meters, so a small brush needs no exact touch
const TOUCH: f32 = 0.015;

/// How much farther away an attached brush lets go, in meters, so it stays on while the hands wander
const HOLD_ON: f32 = 0.045;

/// How far the thumbstick moves before it does something, so a resting thumb changes nothing
const STICK_REST: f32 = 0.3;

/// How far the thumbstick goes to undo or redo one step, and how far back before it can again
const FLICK: f32 = 0.7;
const FLICK_BACK: f32 = 0.4;

/// What a fully tilted thumbstick does in a second: the brush grows by this power of e, and the
/// opacity changes by this much
const GROWTH: f32 = 1.5;
const STRENGTHENING: f32 = 0.6;

/// Turns what the hands do into commands
#[derive(Default)]
pub(super) struct BrushHands {
    painting: bool,
    flicked: bool,
    attached: bool,
}

impl BrushHands {
    /// How close to the model the brush paints now, in units of the model. `near` tells
    /// whether the surface is within a distance of a point.
    pub(super) fn reach(&mut self, hand: Option<&Hand>, figure: &Figure, radius: f32, near: impl Fn(Vec3, f32) -> bool) -> f32 {
        let attach = radius.max(figure.to_model_length(TOUCH));
        let let_go = attach + figure.to_model_length(HOLD_ON);
        let reach = if self.attached { let_go } else { attach };

        self.attached = hand.is_some_and(|hand| near(figure.to_model(hand.tip), reach));
        if self.attached { let_go } else { attach }
    }

    /// What the hands want after another `seconds`, with a brush that paints within `reach` of the model
    pub(super) fn commands(&mut self, hands: &[Option<Hand>; 2], figure: &Figure, reach: f32, seconds: f32) -> Vec<HandCommand> {
        let mut commands = Vec::new();

        // A hand that holds the model does not paint
        let brush = hands[PAINT_HAND].filter(|hand| !hand.gripping);
        let pull = if self.painting { STOP_PAINTING } else { START_PAINTING };
        match brush.filter(|hand| hand.trigger >= pull) {
            Some(hand) => {
                self.painting = true;
                commands.push(HandCommand::Paint { point: figure.to_model(hand.tip), reach });
            }
            None => commands.extend(self.let_go()),
        }

        // A stroke keeps the brush it started with, and undoing would take it away
        if !self.painting {
            commands.extend(brush.and_then(|hand| adjust(&hand, seconds)));
        }
        let flick = hands[OTHER_HAND].and_then(|hand| self.flick(&hand));
        commands.extend(flick.filter(|_| !self.painting));
        commands
    }

    /// Finish the stroke, if there is one
    pub(super) fn let_go(&mut self) -> Option<HandCommand> {
        std::mem::take(&mut self.painting).then_some(HandCommand::Lift)
    }

    /// Undo or redo once for each push of the thumbstick to a side
    fn flick(&mut self, hand: &Hand) -> Option<HandCommand> {
        let side = hand.stick.x;
        if self.flicked {
            self.flicked = side.abs() > FLICK_BACK;
            return None;
        }
        if side.abs() < FLICK || side.abs() < hand.stick.y.abs() {
            return None;
        }

        self.flicked = true;
        Some(if side < 0.0 { HandCommand::Undo } else { HandCommand::Redo })
    }
}

/// Change the brush along the direction the thumbstick goes most, so one value does not disturb the other
fn adjust(hand: &Hand, seconds: f32) -> Option<HandCommand> {
    let moved = |tilt: f32| tilt.signum() * (tilt.abs() - STICK_REST) / (1.0 - STICK_REST);
    let stick = hand.stick;
    if stick.abs().max_element() < STICK_REST {
        None
    } else if stick.y.abs() >= stick.x.abs() {
        Some(HandCommand::Resize((moved(stick.y) * GROWTH * seconds).exp()))
    } else {
        Some(HandCommand::Strengthen(moved(stick.x) * STRENGTHENING * seconds))
    }
}

#[cfg(test)]
mod tests {
    use texturecraft_engine::geom::glam::{Quat, Vec2};
    use texturecraft_xr::Eye;

    use super::*;

    const REACH: f32 = 1.0;
    const FRAME: f32 = 0.01;

    fn figure() -> Figure {
        let eye = Eye { position: Vec3::ZERO, rotation: Quat::IDENTITY, half_height: 1.0, size: [1000, 1000] };
        Figure::in_front_of(&[eye; 2], (Vec3::ZERO, Vec3::splat(100.0)))
    }

    fn hand(trigger: f32, stick: Vec2) -> Hand {
        Hand {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            aim_position: Vec3::ZERO,
            aim_rotation: Quat::IDENTITY,
            tip: Vec3::ZERO,
            trigger,
            squeeze: 0.0,
            gripping: false,
            stick,
        }
    }

    fn brush_hand(hands: &mut BrushHands, hand: Option<Hand>) -> Vec<HandCommand> {
        hands.commands(&[None, hand], &figure(), REACH, FRAME)
    }

    #[test]
    fn a_pull_of_the_trigger_is_one_stroke_however_it_ends() {
        let gripping = Hand { gripping: true, ..hand(1.0, Vec2::ZERO) };
        for end in [Some(hand(0.0, Vec2::ZERO)), Some(gripping), None] {
            let mut hands = BrushHands::default();
            for trigger in [0.5, 1.0, 0.2] {
                assert!(matches!(brush_hand(&mut hands, Some(hand(trigger, Vec2::ZERO)))[..], [HandCommand::Paint { .. }]), "{trigger}");
            }

            assert_eq!(brush_hand(&mut hands, end), [HandCommand::Lift]);
            assert_eq!(brush_hand(&mut hands, end), []);
        }
    }

    #[test]
    fn the_stick_of_the_brush_changes_one_value_at_a_time_and_none_during_a_stroke() {
        let mut hands = BrushHands::default();
        let mut tilted = |x, y| brush_hand(&mut hands, Some(hand(0.0, Vec2::new(x, y))));

        assert!(matches!(tilted(0.4, 0.9)[..], [HandCommand::Resize(growth)] if growth > 1.0), "to the front");
        assert!(matches!(tilted(0.4, -0.9)[..], [HandCommand::Resize(growth)] if growth < 1.0), "to the back");
        assert!(matches!(tilted(0.9, 0.4)[..], [HandCommand::Strengthen(more)] if more > 0.0), "to the right");
        assert!(matches!(tilted(-0.9, 0.4)[..], [HandCommand::Strengthen(more)] if more < 0.0), "to the left");
        assert_eq!(tilted(0.1, -0.1), [], "a resting thumb");

        assert!(matches!(brush_hand(&mut hands, Some(hand(1.0, Vec2::X)))[..], [HandCommand::Paint { .. }]));
    }

    #[test]
    fn one_push_of_the_other_stick_undoes_or_redoes_one_step() {
        let mut hands = BrushHands::default();
        let mut pushed = |side, trigger| hands.commands(&[Some(hand(0.0, Vec2::new(side, 0.0))), Some(hand(trigger, Vec2::ZERO))], &figure(), REACH, FRAME);

        assert_eq!(pushed(-1.0, 0.0), [HandCommand::Undo]);
        assert_eq!(pushed(-1.0, 0.0), [], "held");
        assert_eq!(pushed(-0.6, 0.0), [], "not back yet");
        assert_eq!(pushed(0.0, 0.0), []);
        assert_eq!(pushed(1.0, 0.0), [HandCommand::Redo]);
        assert_eq!(pushed(0.0, 0.0), []);
        assert!(matches!(pushed(-1.0, 1.0)[..], [HandCommand::Paint { .. }]), "a stroke under way stays");
    }

    #[test]
    fn an_attached_brush_holds_on_farther_than_it_attaches() {
        let figure = figure();
        let mut hands = BrushHands::default();
        let mut reaches = |away: f32| {
            let away = figure.to_model_length(away);
            let reach = hands.reach(Some(&hand(0.0, Vec2::ZERO)), &figure, 0.0, |_, reach| away <= reach);
            away <= reach
        };

        let between = TOUCH + HOLD_ON * 0.5;
        assert!(!reaches(between), "not attached yet");
        assert!(reaches(TOUCH * 0.5));
        assert!(reaches(between), "holds on");
        assert!(!reaches((TOUCH + HOLD_ON) * 2.0), "pulled away");
        assert!(!reaches(between), "has to touch again");
    }
}
