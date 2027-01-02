//! Strokes that follow a point in space, as a tracked controller drives them

use serde_json::{Value, json};
use texturecraft_engine::core::Channel;
use texturecraft_engine::geom::glam::{Vec2, Vec3};
use texturecraft_engine::geom::{primitives, surface_at};
use texturecraft_engine::{Session, execute};

const RESOLUTION: u32 = 256;

/// How far the brush tip may be from the surface
const REACH: f32 = 0.2;

/// A unit sphere seen from +Z, painting red
fn red_brush_session() -> Session {
    let mut session = Session::new_project("Surface strokes", primitives::sphere(1.0, 48, 24), "builtin:sphere", None, RESOLUTION).unwrap();
    session.viewport = Vec2::splat(400.0);
    session.camera.yaw = 0.0;
    session.camera.pitch = 0.0;
    execute(&mut session, "tool.paint", &Value::Null).unwrap();
    execute(&mut session, "tool.material", &json!({"channel": "baseColor", "color": [1.0, 0.0, 0.0]})).unwrap();
    execute(&mut session, "tool.brush", &json!({"size": 6, "hardness": 90})).unwrap();
    session
}

/// Whether the surface nearest to `point` shows the painted red
fn red_at(session: &Session, point: Vec3) -> bool {
    let hit = session.bvh.nearest(point, f32::MAX, &|_| true).unwrap();
    let uv = surface_at(&session.mesh, hit.tri, hit.u, hit.v).unwrap().uv;
    let size = session.caches[0].size;
    let color = session.caches[0].composite.value(Channel::BaseColor, (uv.x * size.0 as f32) as u32, (uv.y * size.1 as f32) as u32);
    color[0] > 0.85 && color[1] < 0.15
}

#[test]
fn a_stroke_paints_the_side_the_camera_cannot_see_and_survives_a_resize() {
    let mut session = red_brush_session();
    let (start, end) = (Vec3::new(-0.3, 0.1, -1.0), Vec3::new(0.3, 0.1, -1.0));
    let middle = (start + end) * 0.5;

    assert!(session.begin_surface_stroke(start, REACH, 1.0).unwrap());
    assert!(session.continue_surface_stroke(end, REACH, 1.0));
    session.end_stroke().unwrap();
    session.update();

    assert!(red_at(&session, start) && red_at(&session, middle) && red_at(&session, end), "painted along the back");
    assert!(!red_at(&session, -middle), "nothing on the front");

    execute(&mut session, "textureSet.resolution", &json!({"resolution": RESOLUTION * 2})).unwrap();
    session.update();
    assert_eq!(session.caches[0].size.0, RESOLUTION * 2);
    assert!(red_at(&session, middle), "still there at the new resolution");

    execute(&mut session, "edit.undo", &Value::Null).unwrap();
    execute(&mut session, "edit.undo", &Value::Null).unwrap();
    session.update();
    assert!(!red_at(&session, middle), "one undo step removes the whole stroke");
}

#[test]
fn lifting_the_brush_leaves_a_gap() {
    let mut session = red_brush_session();
    let (left, right) = (Vec3::new(-0.7, 0.0, 0.72), Vec3::new(0.7, 0.0, 0.72));

    assert!(session.begin_surface_stroke(left, REACH, 1.0).unwrap());
    assert!(!session.continue_surface_stroke(Vec3::new(0.0, 0.0, 2.0), REACH, 1.0), "out of reach");
    assert!(session.continue_surface_stroke(right, REACH, 1.0));
    session.end_stroke().unwrap();
    session.update();

    assert!(red_at(&session, left) && red_at(&session, right), "both touches paint");
    assert!(!red_at(&session, Vec3::Z), "the air between them does not");
}

#[test]
fn a_jump_to_another_part_leaves_no_line() {
    let mut session = red_brush_session();

    // Near the middle of the sphere a small move changes which side is nearest
    let (left, right) = (Vec3::new(-0.1, 0.0, 0.1), Vec3::new(0.1, 0.0, 0.1));
    assert!(session.begin_surface_stroke(left, 1.0, 1.0).unwrap());
    assert!(session.continue_surface_stroke(right, 1.0, 1.0));
    session.end_stroke().unwrap();
    session.update();

    // The nearest facet is not exactly straight outward, so look halfway between the two touches
    let touched = |point| {
        let hit = session.bvh.nearest(point, f32::MAX, &|_| true).unwrap();
        surface_at(&session.mesh, hit.tri, hit.u, hit.v).unwrap().pos
    };
    assert!(red_at(&session, left) && red_at(&session, right), "both sides are painted");
    assert!(!red_at(&session, (touched(left) + touched(right)).normalize()), "nothing in between");
}

#[test]
fn lost_tracking_paints_nothing() {
    let mut session = red_brush_session();

    assert!(!session.begin_surface_stroke(Vec3::splat(f32::NAN), REACH, 1.0).unwrap());
    for (point, reach) in [(Vec3::splat(f32::INFINITY), REACH), (Vec3::Z * 1.1, f32::NAN), (Vec3::Z * 1.1, -1.0)] {
        assert!(!session.continue_surface_stroke(point, reach, 1.0), "{point} within {reach}");
    }
    session.end_stroke().unwrap();
    session.update();

    assert!(!red_at(&session, Vec3::Z));
}

#[test]
fn a_tool_without_a_brush_is_refused() {
    let mut session = red_brush_session();
    execute(&mut session, "tool.polygonFill", &Value::Null).unwrap();

    assert!(session.begin_surface_stroke(Vec3::Z, REACH, 1.0).is_err());
    assert!(!session.stroke_active());
}
