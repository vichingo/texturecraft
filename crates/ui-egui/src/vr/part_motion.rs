use serde_json::Value;
use texturecraft_engine::geom::glam::{Mat4, Quat, Vec3};
use texturecraft_xr::Hand;

/// How a part of a controller moves when it is used, from the driver's description
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PartMotion {
    /// Turns around an axis through `pivot`, by these degrees when released and when fully pressed
    Turn { button: Button, pivot: Vec3, axis: Vec3, degrees: [f32; 2] },
    /// Goes in by this much when pressed
    Push { button: Button, way: Vec3 },
    /// A thumbstick that leans this many degrees at most, and goes in when pressed
    Lean { foot: Vec3, degrees: f32, press: Vec3 },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Button {
    Trigger,
    Grip,
    /// X or A
    Lower,
    /// Y or B
    Upper,
}

impl PartMotion {
    /// The motion of a component in the driver's file, if the app knows when that part is used
    pub(super) fn read(component: &Value) -> Option<PartMotion> {
        let motion = component.get("motion")?;
        match motion["type"].as_str()? {
            "rotate" => Some(PartMotion::Turn {
                button: match motion["trigger_path"].as_str()? {
                    "/input/trigger" => Button::Trigger,
                    "/input/grip" => Button::Grip,
                    _ => return None,
                },
                pivot: vector(&motion["pivot"])?,
                axis: vector(&motion["axis"])?.try_normalize()?,
                degrees: numbers(&motion["value_mapping"])?,
            }),
            "translate" => {
                let button = match motion["pressed_path"].as_str()? {
                    "/input/x/click" | "/input/a/click" => Button::Lower,
                    "/input/y/click" | "/input/b/click" => Button::Upper,
                    _ => return None,
                };
                let [released, pressed] = numbers(&motion["value_mapping"])?;
                Some(PartMotion::Push { button, way: vector(&motion["axis"])? * (pressed - released) })
            }
            "joystick" => {
                let [most, _] = numbers(&motion["joystick_rotation_x"])?;
                Some(PartMotion::Lean { foot: vector(&motion["center"])?, degrees: most.abs(), press: vector(&motion["press_translate"])? })
            }
            _ => None,
        }
    }

    /// Where the part is on the controller while `hand` holds it
    pub(super) fn placement(&self, hand: &Hand) -> Mat4 {
        match *self {
            PartMotion::Turn { button, pivot, axis, degrees: [from, to] } => {
                let turn = Quat::from_axis_angle(axis, (from + (to - from) * button.pressed(hand)).to_radians());
                turned_around(pivot, turn)
            }
            PartMotion::Push { button, way } => Mat4::from_translation(way * button.pressed(hand)),
            PartMotion::Lean { foot, degrees, press } => {
                // The controller's front is at -Z
                let lean = hand.stick * degrees.to_radians();
                let pushed = if hand.stick_pressed { press } else { Vec3::ZERO };
                Mat4::from_translation(pushed) * turned_around(foot, Quat::from_rotation_x(-lean.y) * Quat::from_rotation_z(-lean.x))
            }
        }
    }
}

impl Button {
    /// How far the button is pressed, from 0 to 1
    fn pressed(self, hand: &Hand) -> f32 {
        match self {
            Button::Trigger => hand.trigger,
            Button::Grip => hand.squeeze,
            Button::Lower => f32::from(hand.lower_button),
            Button::Upper => f32::from(hand.upper_button),
        }
    }
}

fn turned_around(pivot: Vec3, turn: Quat) -> Mat4 {
    Mat4::from_translation(pivot) * Mat4::from_quat(turn) * Mat4::from_translation(-pivot)
}

fn vector(value: &Value) -> Option<Vec3> {
    numbers::<3>(value).map(Vec3::from)
}

fn numbers<const COUNT: usize>(value: &Value) -> Option<[f32; COUNT]> {
    let numbers: Vec<f32> = value.as_array()?.iter().filter_map(Value::as_f64).map(|number| number as f32).collect();
    numbers.try_into().ok()
}

#[cfg(test)]
mod tests {
    use serde_json::json;
    use texturecraft_engine::geom::glam::Vec2;

    use super::*;

    #[test]
    fn a_thumbstick_leans_where_the_thumb_pushes_it() {
        let component =
            json!({"motion": {"type": "joystick", "center": [0.0, -0.01, 0.04], "joystick_rotation_x": [9.0, -9.0], "press_translate": [0.0, -0.0025, 0.0]}});
        let motion = PartMotion::read(&component).unwrap();
        let top = Vec3::new(0.0, 0.01, 0.04);
        let moved = |stick, stick_pressed| motion.placement(&Hand { stick, stick_pressed, ..Hand::default() }).transform_point3(top) - top;

        assert!(moved(Vec2::ZERO, false).length() < 1e-6);
        assert!(moved(Vec2::X, false).x > 0.001, "to the right");
        assert!(moved(Vec2::Y, false).z < -0.001, "to the front");
        assert!(moved(Vec2::ZERO, true).y < -0.001, "pressed");
    }

    #[test]
    fn a_button_goes_in_only_while_it_is_pressed() {
        let component = json!({"motion": {"type": "translate", "pressed_path": "/input/x/click", "value_mapping": [0.0, 0.001], "axis": [0.0, -0.9, -0.1]}});
        let motion = PartMotion::read(&component).unwrap();
        let height = |hand: Hand| motion.placement(&hand).transform_point3(Vec3::ZERO).y;

        assert!(height(Hand { lower_button: true, ..Hand::default() }) < 0.0);
        assert_eq!(height(Hand { upper_button: true, trigger: 1.0, ..Hand::default() }), 0.0);
    }
}
