use serde_json::Value;
use texturecraft_engine::geom::glam::{Mat4, Quat, Vec3};
use texturecraft_xr::Hand;

use super::thumbstick::Thumbstick;

/// How a part of a controller moves when it is used, from the driver's description
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum PartMotion {
    /// Turns around an axis through `pivot`, by these degrees when released and when fully pressed
    Turn { button: Button, pivot: Vec3, axis: Vec3, degrees: [f32; 2] },
    /// Goes in by this much when pressed
    Push { button: Button, way: Vec3 },
    /// A thumbstick that leans this many degrees at most, and goes in when pressed
    Lean { foot: Vec3, axes: Quat, degrees: f32, press: Vec3 },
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
    /// The motion of a component in the driver's file, if the app knows when that part is used. Buttons and the
    /// thumbstick move along the shaft of the `thumbstick`. The driver names lines beside it, which makes them slide.
    pub(super) fn read(component: &Value, thumbstick: Thumbstick) -> Option<PartMotion> {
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
                Some(PartMotion::Push { button, way: thumbstick.axes * Vec3::NEG_Y * (pressed - released) })
            }
            "joystick" => {
                let [most, _] = numbers(&motion["joystick_rotation_x"])?;
                let (middle, axes) = (thumbstick.middle, thumbstick.axes);
                let shaft = axes * Vec3::Y;
                Some(PartMotion::Lean {
                    foot: middle + shaft * (vector(&motion["center"])? - middle).dot(shaft),
                    axes,
                    degrees: most.abs(),
                    press: shaft * -vector(&motion["press_translate"])?.length(),
                })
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
            PartMotion::Lean { foot, axes, degrees, press } => {
                // The front is at -Z
                let lean = axes * Vec3::new(-hand.stick.y, 0.0, -hand.stick.x) * degrees.to_radians();
                let pushed = if hand.stick_pressed { press } else { Vec3::ZERO };
                Mat4::from_translation(pushed) * turned_around(foot, Quat::from_scaled_axis(lean))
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
    fn a_thumbstick_leans_around_its_shaft_to_where_the_thumb_pushes_it() {
        let component = json!({"motion": {"type": "joystick", "center": [-0.009, -0.01, 0.04], "joystick_rotation_x": [9.0, -9.0], "press_translate": [0.0, -0.0025, 0.0]}});
        for controller in 0..2 {
            let thumbstick = Thumbstick::of(controller);
            let motion = PartMotion::read(&component, thumbstick).unwrap();
            let moved = |stick, stick_pressed| {
                let placement = motion.placement(&Hand { stick, stick_pressed, ..Hand::default() });
                thumbstick.axes.inverse() * (placement.transform_point3(thumbstick.middle) - thumbstick.middle)
            };

            assert!(moved(Vec2::ZERO, false).length() < 1e-6);
            for (stick, way) in [(Vec2::X, Vec3::X), (Vec2::NEG_X, Vec3::NEG_X), (Vec2::Y, Vec3::NEG_Z), (Vec2::NEG_Y, Vec3::Z)] {
                assert!(moved(stick, false).normalize().dot(way) > 0.99, "{stick} moves the cap by {}", moved(stick, false));
            }
            assert!(moved(Vec2::ZERO, true).normalize().dot(Vec3::NEG_Y) > 0.99, "pressed");
        }
    }

    #[test]
    fn a_button_goes_in_only_while_it_is_pressed() {
        let component = json!({"motion": {"type": "translate", "pressed_path": "/input/x/click", "value_mapping": [0.0, 0.001], "axis": [0.0, -0.9, -0.1]}});
        let motion = PartMotion::read(&component, Thumbstick::of(0)).unwrap();
        let height = |hand: Hand| motion.placement(&hand).transform_point3(Vec3::ZERO).y;

        assert!(height(Hand { lower_button: true, ..Hand::default() }) < 0.0);
        assert_eq!(height(Hand { upper_button: true, trigger: 1.0, ..Hand::default() }), 0.0);
    }
}
