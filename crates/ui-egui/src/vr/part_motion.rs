use serde_json::Value;
use texturecraft_engine::geom::glam::{Mat4, Quat, Vec3};
use texturecraft_xr::Hand;

/// How a button of a controller turns when it is pressed, from the driver's description
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct PartMotion {
    button: Button,
    pivot: Vec3,
    axis: Vec3,
    /// Degrees when released and when fully pressed
    degrees: [f32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Button {
    Trigger,
    Grip,
}

impl PartMotion {
    /// The motion of a component in the driver's file, if it is a trigger or grip button
    pub(super) fn read(component: &Value) -> Option<PartMotion> {
        let motion = component.get("motion").filter(|motion| motion["type"] == "rotate")?;
        let button = match motion["trigger_path"].as_str()? {
            "/input/trigger" => Button::Trigger,
            "/input/grip" => Button::Grip,
            _ => return None,
        };
        let [released, pressed] = numbers(&motion["value_mapping"])?;
        Some(PartMotion {
            button,
            pivot: Vec3::from(numbers::<3>(&motion["pivot"])?),
            axis: Vec3::from(numbers::<3>(&motion["axis"])?).try_normalize()?,
            degrees: [released, pressed],
        })
    }

    /// Where the part is on the controller while `hand` holds it
    pub(super) fn placement(&self, hand: &Hand) -> Mat4 {
        let pressed = match self.button {
            Button::Trigger => hand.trigger,
            Button::Grip => hand.squeeze,
        };
        let [from, to] = self.degrees;
        let turn = Quat::from_axis_angle(self.axis, (from + (to - from) * pressed).to_radians());
        Mat4::from_translation(self.pivot) * Mat4::from_quat(turn) * Mat4::from_translation(-self.pivot)
    }
}

fn numbers<const COUNT: usize>(value: &Value) -> Option<[f32; COUNT]> {
    let numbers: Vec<f32> = value.as_array()?.iter().filter_map(Value::as_f64).map(|number| number as f32).collect();
    numbers.try_into().ok()
}
