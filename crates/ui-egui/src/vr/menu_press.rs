use texturecraft_xr::Hand;

use super::brush_hands::{START_PAINTING, STOP_PAINTING};

/// Tells a press on a menu from a stroke: the trigger that pressed a button does nothing else until it is let go
#[derive(Default)]
pub(super) struct MenuPress {
    pulled: bool,
    /// The hand whose trigger pressed a button, as its number in `hands`
    captured: Option<usize>,
}

impl MenuPress {
    /// Whether the hand with this number presses the button it has `touched`. Lets go of the triggers in `hands`
    /// that belong to the menu, so they do not paint or pull.
    pub(super) fn follow(&mut self, hands: &mut [Option<Hand>; 2], number: usize, touched: bool) -> bool {
        let trigger = hands[number].map_or(0.0, |hand| hand.trigger);
        let pulled = trigger >= if self.pulled { STOP_PAINTING } else { START_PAINTING };
        let pressed = touched && pulled && !self.pulled;
        self.pulled = pulled;
        if pressed {
            self.captured = Some(number);
        }

        // The other hand may have become the painting one since
        self.captured = self.captured.filter(|captured| hands[*captured].is_some_and(|hand| hand.trigger >= STOP_PAINTING));
        for free in [self.captured, touched.then_some(number)].into_iter().flatten() {
            if let Some(hand) = &mut hands[free] {
                hand.trigger = 0.0;
            }
        }
        pressed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: usize = 0;
    const RIGHT: usize = 1;

    fn hands(left: f32, right: f32) -> [Option<Hand>; 2] {
        [left, right].map(|trigger| Some(Hand { trigger, ..Hand::default() }))
    }

    /// Whether the right hand pressed a button, and the triggers that are left for the brush
    fn follow(press: &mut MenuPress, trigger: f32, touched: bool) -> (bool, f32) {
        let mut hands = hands(0.0, trigger);
        let pressed = press.follow(&mut hands, RIGHT, touched);
        (pressed, hands[RIGHT].unwrap().trigger)
    }

    #[test]
    fn a_pull_on_a_button_presses_it_once_and_never_paints() {
        let mut press = MenuPress::default();
        assert_eq!(follow(&mut press, 0.0, true), (false, 0.0));
        assert_eq!(follow(&mut press, 1.0, true), (true, 0.0));
        assert_eq!(follow(&mut press, 1.0, true), (false, 0.0), "still held");
        assert_eq!(follow(&mut press, 1.0, false), (false, 0.0), "moved off the button");
        assert_eq!(follow(&mut press, 0.0, false), (false, 0.0));
        assert_eq!(follow(&mut press, 1.0, false), (false, 1.0), "a new pull paints");
    }

    #[test]
    fn the_press_that_changed_the_painting_hand_does_not_go_on_as_something_else() {
        let mut press = MenuPress::default();
        assert!(press.follow(&mut hands(0.0, 1.0), RIGHT, true));

        let mut held = hands(0.0, 1.0);
        assert!(!press.follow(&mut held, LEFT, false));
        assert_eq!(held[RIGHT].unwrap().trigger, 0.0);

        press.follow(&mut hands(0.0, 0.0), LEFT, false);
        let mut pulled_again = hands(0.0, 1.0);
        press.follow(&mut pulled_again, LEFT, false);
        assert_eq!(pulled_again[RIGHT].unwrap().trigger, 1.0);
    }
}
