use texturecraft_xr::Hand;

use super::figure::Figure;

/// Lets the hands that grip carry the model. It follows their movement since the frame before, so it
/// does not jump when a hand takes hold or lets go.
#[derive(Default)]
pub(super) struct Hold {
    /// The gripping hands in the frame before
    before: [Option<Hand>; 2],
    used: bool,
}

impl Hold {
    pub(super) fn carry(&mut self, figure: &mut Figure, hands: &[Option<Hand>; 2]) {
        let now = hands.map(|hand| hand.filter(|hand| hand.gripping));
        let [left, right] = [0, 1].map(|side| self.before[side].zip(now[side]));
        self.before = now;
        self.used |= now.iter().any(Option::is_some);

        match (left, right) {
            (Some(left), Some(right)) => figure.stretch([left.0.position, right.0.position], [left.1.position, right.1.position]),
            (Some((from, to)), None) | (None, Some((from, to))) => figure.carry(&from, &to),
            (None, None) => {}
        }
    }

    /// Whether a hand ever held the model
    pub(super) fn was_used(&self) -> bool {
        self.used
    }
}

#[cfg(test)]
mod tests {
    use texturecraft_engine::geom::glam::{Quat, Vec2, Vec3};
    use texturecraft_xr::Eye;

    use super::*;

    const TOLERANCE: f32 = 1e-3;

    /// Number of frames a movement takes, as slow as a careful hand
    const FRAMES: usize = 2000;

    fn figure() -> Figure {
        let eye = Eye { position: Vec3::new(0.0, 1.6, 0.0), rotation: Quat::IDENTITY, half_height: 1.0, size: [1000, 1000] };
        Figure::in_front_of(&[eye; 2], (Vec3::new(-40.0, 0.0, -10.0), Vec3::new(40.0, 180.0, 30.0)))
    }

    fn grip(position: Vec3, rotation: Quat) -> Option<Hand> {
        Some(Hand {
            position,
            rotation,
            aim_position: position,
            aim_rotation: rotation,
            tip: position,
            trigger: 0.0,
            squeeze: 1.0,
            gripping: true,
            stick: Vec2::ZERO,
            ..Hand::default()
        })
    }

    /// Two hands on a line through `middle`, turned by `angle` and `apart` meters from each other
    fn pair(middle: Vec3, angle: f32, apart: f32) -> [Option<Hand>; 2] {
        let side = Quat::from_rotation_y(angle) * Vec3::X * apart * 0.5;
        [grip(middle - side, Quat::IDENTITY), grip(middle + side, Quat::IDENTITY)]
    }

    #[test]
    fn a_held_model_moves_and_turns_with_the_hand() {
        let mut figure = figure();
        let mut hold = Hold::default();
        let start = Vec3::new(0.2, 1.2, -0.5);
        hold.carry(&mut figure, &[grip(start, Quat::IDENTITY), None]);
        let touched = figure.to_model(start);
        let ahead = figure.to_model(start + Vec3::NEG_Z * 0.1);

        let (end, turn) = (Vec3::new(-0.4, 1.9, -0.1), Quat::from_rotation_z(2.5));
        for frame in 1..=FRAMES {
            let part = frame as f32 / FRAMES as f32;
            hold.carry(&mut figure, &[grip(start.lerp(end, part), Quat::from_rotation_z(2.5 * part)), None]);
        }

        assert!((figure.to_room(touched) - end).length() < TOLERANCE);
        assert!((figure.to_room(ahead) - (end + turn * Vec3::NEG_Z * 0.1)).length() < TOLERANCE);
    }

    #[test]
    fn both_hands_keep_hold_of_their_points_while_they_turn_and_pull_apart() {
        let mut figure = figure();
        let mut hold = Hold::default();
        let middle = Vec3::new(0.1, 1.3, -0.7);
        let start = pair(middle, 0.0, 0.2);
        hold.carry(&mut figure, &start);
        let touched = start.map(|hand| figure.to_model(hand.unwrap().position));

        // Past half a turn, where the direction between the hands is reversed
        let (angle, apart) = (4.0, 0.5);
        for frame in 1..=FRAMES {
            let part = frame as f32 / FRAMES as f32;
            hold.carry(&mut figure, &pair(middle, angle * part, 0.2 + (apart - 0.2) * part));
        }

        for (point, hand) in touched.into_iter().zip(pair(middle, angle, apart)) {
            assert!((figure.to_room(point) - hand.unwrap().position).length() < TOLERANCE);
        }
    }

    #[test]
    fn the_model_stays_put_when_a_hand_takes_hold_or_lets_go() {
        let mut figure = figure();
        let mut hold = Hold::default();
        let [left, right] = pair(Vec3::new(0.0, 1.2, -0.6), 0.3, 0.4);
        let open = right.map(|hand| Hand { gripping: false, ..hand });
        let elsewhere = grip(Vec3::new(1.0, 1.0, 1.0), Quat::from_rotation_x(1.0));

        let before = figure;
        for hands in [[left, None], [left, right], [left, open], [None, None], [None, elsewhere], [left, None]] {
            hold.carry(&mut figure, &hands);
            assert!((figure.to_room(Vec3::ZERO) - before.to_room(Vec3::ZERO)).length() < TOLERANCE, "{hands:?}");
        }
    }

    #[test]
    fn a_resized_model_can_always_be_found_back() {
        let mut figure = figure();
        let middle = Vec3::new(0.0, 1.2, -0.6);
        let size = |figure: &Figure| (figure.to_room(Vec3::Y * 180.0) - figure.to_room(Vec3::ZERO)).length();

        for (from, to, sensible) in [(0.9, 0.05, 0.01..0.2), (0.05, 0.9, 2.0..20.0)] {
            for _ in 0..20 {
                let mut hold = Hold::default();
                hold.carry(&mut figure, &pair(middle, 0.0, from));
                hold.carry(&mut figure, &pair(middle, 0.0, to));
            }
            assert!(sensible.contains(&size(&figure)), "{} m", size(&figure));
        }
    }
}
