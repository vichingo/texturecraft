use texturecraft_engine::geom::glam::Vec3;
use texturecraft_xr::Hand;

use crate::vr_settings::PaintingHand;

/// How far the trigger goes in to grab the brush, and how far back to let go
const GRAB: f32 = 0.25;
const LET_GO: f32 = 0.15;

/// How far from the controller the brush can go, in meters
const FARTHEST: f32 = 0.5;

/// Let go this close to the front of the controller, in meters, the brush is back on it
const SNAP: f32 = 0.02;

/// How close to the brush the front of the other controller has to be to pull it, in meters. Farther away
/// its trigger is free for something else.
const INFLUENCE: f32 = 0.05;

/// Keeps the brush at a place beside the controller that holds it. The trigger of the other hand pulls
/// it there from close by.
#[derive(Default)]
pub(super) struct BrushGrab {
    /// From the front of the controller to the brush, in meters, as a right hand holds it
    offset: Vec3,
    pull: Option<Pull>,
    near: bool,
    /// Whether the trigger of the other hand was pulled in the frame before
    pulled: bool,
}

/// Where the other hand and the brush were in the room when the hand took hold
struct Pull {
    hand: Vec3,
    brush: Vec3,
}

impl BrushGrab {
    pub(super) fn new(offset: Vec3) -> BrushGrab {
        let offset = if offset.is_finite() { offset.clamp_length_max(FARTHEST) } else { Vec3::ZERO };
        BrushGrab { offset, ..BrushGrab::default() }
    }

    /// Pull the brush along with the `other` hand when that pulls its trigger close to it, unless it is `painting` now. Returns the new place once
    /// the hand lets go.
    pub(super) fn follow(&mut self, side: PaintingHand, brush: Option<&Hand>, other: Option<&Hand>, painting: bool) -> Option<Vec3> {
        let free = other.filter(|other| !other.gripping && !painting);
        self.near = brush.zip(free).is_some_and(|(brush, other)| {
            let held = brush.tip + brush.aim_rotation * mirrored(self.offset, side);
            other.tip.distance(held) <= INFLUENCE
        });

        // A trigger that was already pulled does something else
        let pulled_before = std::mem::replace(&mut self.pulled, other.is_some_and(|other| other.trigger >= GRAB));
        let takes_hold = self.near && !pulled_before;
        let hands = brush.zip(free.filter(|other| if self.pull.is_some() { other.trigger >= LET_GO } else { takes_hold && other.trigger >= GRAB }));
        let Some((brush, other)) = hands else {
            self.pull.take()?;
            if self.offset.length() < SNAP {
                self.offset = Vec3::ZERO;
            }
            return Some(self.offset);
        };

        let held = brush.tip + brush.aim_rotation * mirrored(self.offset, side);
        let pull = self.pull.get_or_insert(Pull { hand: other.position, brush: held });
        let wanted = pull.brush + other.position - pull.hand;
        self.offset = mirrored(brush.aim_rotation.inverse() * (wanted - brush.tip), side).clamp_length_max(FARTHEST);
        None
    }

    /// Whether the other hand pulls the brush, or is close enough to
    pub(super) fn can_pull(&self) -> bool {
        self.near || self.is_pulling()
    }

    pub(super) fn is_pulling(&self) -> bool {
        self.pull.is_some()
    }

    /// The `hand` with its tip at the brush. It does not paint while the other hand pulls the brush.
    pub(super) fn with_brush(&self, side: PaintingHand, hand: Hand) -> Hand {
        let tip = hand.tip + hand.aim_rotation * mirrored(self.offset, side);
        Hand { tip, trigger: if self.is_pulling() { 0.0 } else { hand.trigger }, ..hand }
    }
}

/// A place beside the right controller as one beside the controller in the hand on `side`, and back
fn mirrored(offset: Vec3, side: PaintingHand) -> Vec3 {
    match side {
        PaintingHand::Right => offset,
        PaintingHand::Left => Vec3::new(-offset.x, offset.y, offset.z),
    }
}

#[cfg(test)]
mod tests {
    use texturecraft_engine::geom::glam::{Quat, Vec2};

    use super::*;

    const RIGHT: PaintingHand = PaintingHand::Right;

    fn hand(position: Vec3, trigger: f32) -> Hand {
        Hand {
            position,
            rotation: Quat::IDENTITY,
            aim_position: position,
            aim_rotation: Quat::IDENTITY,
            tip: position,
            trigger,
            squeeze: 0.0,
            gripping: false,
            stick: Vec2::ZERO,
            ..Hand::default()
        }
    }

    /// The brush after the other hand pulled it from the controller in `brush` by `way`
    fn pulled(brush: Hand, way: Vec3) -> (BrushGrab, Option<Vec3>) {
        let mut grab = BrushGrab::default();
        let other = brush.tip + Vec3::NEG_X * INFLUENCE * 0.5;
        assert_eq!(grab.follow(RIGHT, Some(&brush), Some(&hand(other, 1.0)), false), None);
        assert_eq!(grab.follow(RIGHT, Some(&brush), Some(&hand(other + way, 1.0)), false), None);
        let placed = grab.follow(RIGHT, Some(&brush), Some(&hand(other + way, 0.0)), false);
        (grab, placed)
    }

    #[test]
    fn a_pulled_brush_goes_along_and_then_stays_with_its_controller() {
        let way = Vec3::new(0.05, 0.1, -0.1);
        let start = Hand { aim_rotation: Quat::from_rotation_y(1.0), ..hand(Vec3::Y, 0.0) };
        let (grab, placed) = pulled(start, way);

        assert!(placed.is_some());
        assert!((grab.with_brush(RIGHT, start).tip - (start.tip + way)).length() < 1e-5);

        let turn = Quat::from_rotation_x(0.7);
        let turned = Hand { aim_rotation: turn * start.aim_rotation, ..start };
        assert!((grab.with_brush(RIGHT, turned).tip - (start.tip + turn * way)).length() < 1e-5, "turns with the hand");
    }

    #[test]
    fn a_brush_left_near_the_controller_is_back_on_it() {
        let start = hand(Vec3::Y, 0.0);
        let (grab, placed) = pulled(start, Vec3::X * SNAP * 0.5);

        assert_eq!(placed, Some(Vec3::ZERO));
        assert_eq!(grab.with_brush(RIGHT, start).tip, start.tip);
    }

    #[test]
    fn the_brush_is_not_pulled_during_a_stroke_and_does_not_paint_while_pulled() {
        let (brush, other) = (hand(Vec3::Y, 1.0), hand(Vec3::Y, 1.0));
        let mut grab = BrushGrab::default();

        grab.follow(RIGHT, Some(&brush), Some(&other), true);
        assert!(!grab.is_pulling());
        assert_eq!(grab.with_brush(RIGHT, brush).trigger, 1.0);

        grab.follow(RIGHT, Some(&brush), Some(&hand(Vec3::Y, 0.0)), false);
        grab.follow(RIGHT, Some(&brush), Some(&other), false);
        assert!(grab.is_pulling());
        assert_eq!(grab.with_brush(RIGHT, brush).trigger, 0.0);
    }

    #[test]
    fn only_a_trigger_pulled_close_to_the_brush_takes_hold_of_it() {
        let brush = hand(Vec3::Y, 0.0);
        let (near, far) = (Vec3::Y + Vec3::X * INFLUENCE * 0.5, Vec3::Y + Vec3::X * INFLUENCE * 2.0);
        let mut grab = BrushGrab::default();
        let mut follow = |place, trigger| {
            grab.follow(RIGHT, Some(&brush), Some(&hand(place, trigger)), false);
            (grab.can_pull(), grab.is_pulling())
        };

        assert_eq!(follow(far, 0.0), (false, false));
        assert_eq!(follow(far, 1.0), (false, false), "free for something else");
        assert_eq!(follow(near, 1.0), (true, false), "the trigger was already pulled");
        assert_eq!(follow(near, 0.0), (true, false));
        assert_eq!(follow(near, 1.0), (true, true));
    }

    #[test]
    fn the_other_painting_hand_has_the_brush_at_the_mirrored_place() {
        let grab = BrushGrab::new(Vec3::new(0.1, 0.05, 0.0));
        let start = hand(Vec3::ZERO, 0.0);
        let [right, left] = [PaintingHand::Right, PaintingHand::Left].map(|side| grab.with_brush(side, start).tip);
        assert_eq!(left, Vec3::new(-right.x, right.y, right.z));
    }
}
