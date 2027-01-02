use serde_json::Value;
use texturecraft_engine::brush_ranges::{MAX_BRUSH_SIZE, MIN_BRUSH_SIZE, PERCENT};
use texturecraft_engine::geom::glam::Vec3;
use texturecraft_engine::paint::nearest_surface_filtered;
use texturecraft_engine::{Result, Session, execute};

use super::brush_look::BrushLook;
use super::hand_command::HandCommand;
use crate::i18n::{tr, trf};

/// The trigger only switches painting on, so the thumbstick alone decides how strong it is
const PRESSURE: f32 = 1.0;

/// Percentages below this show a decimal
const SMALL_PERCENT: f32 = 10.0;

/// Carries out what the hands ask for in the project
#[derive(Default)]
pub(super) struct Painter {
    stroke: Option<HandStroke>,
    /// The mesh whose diagonal was measured, and that diagonal
    diagonal: Option<(u64, f32)>,
    /// The size a brush that keeps its size in the hand should have, also beyond what a brush can have,
    /// so it is back at its old size when the model is
    size_in_hand: Option<f32>,
    /// Where the brush is beside the controller, in meters as a right hand holds it
    pub(super) brush_offset: Vec3,
}

/// A pull of the trigger, also when the project refused the stroke
struct HandStroke {
    /// The stroke as [`Session::pending_display_stroke`] names it
    id: Option<u64>,
}

impl Painter {
    pub(super) fn new(brush_offset: Vec3) -> Painter {
        Painter { brush_offset, ..Painter::default() }
    }

    /// Do `command`; returns what the user should read in the headset
    pub(super) fn run(&mut self, session: &mut Session, command: HandCommand) -> Option<String> {
        let result = match command {
            HandCommand::Paint { point, reach } => self.paint(session, point, reach),
            HandCommand::Lift => self.lift(session).map(|()| None),
            HandCommand::Undo => execute(session, "edit.undo", &Value::Null).map(|_| Some(tr("Undo").to_owned())),
            HandCommand::Redo => execute(session, "edit.redo", &Value::Null).map(|_| Some(tr("Redo").to_owned())),
            HandCommand::Resize(growth) => {
                let size = &mut session.tool.brush.size;
                *size = (*size * growth).clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);
                Ok(Some(brush_values(session)))
            }
            HandCommand::Rescale(growth) => {
                let size = &mut session.tool.brush.size;
                let limited = |size: f32| size.clamp(MIN_BRUSH_SIZE, MAX_BRUSH_SIZE);

                // The user may have chosen another size since
                let before = self.size_in_hand.filter(|before| limited(*before) == *size).unwrap_or(*size);
                let wanted = before / growth;
                self.size_in_hand = Some(wanted);
                *size = limited(wanted);
                Ok(Some(brush_values(session)))
            }
            HandCommand::PlaceBrush(offset) => {
                self.brush_offset = offset;
                Ok(None)
            }
            HandCommand::Strengthen(more) => {
                let opacity = &mut session.tool.brush.opacity;
                *opacity = (*opacity + more).clamp(0.0, 1.0);
                Ok(Some(brush_values(session)))
            }
            // For the window, which takes these out before
            HandCommand::Window(_) => Ok(None),
        };
        result.unwrap_or_else(|error| Some(error.to_string()))
    }

    fn paint(&mut self, session: &mut Session, point: Vec3, reach: f32) -> Result<Option<String>> {
        if let Some(stroke) = &self.stroke {
            // The desktop may have ended this stroke or started its own
            if stroke.id.is_some() && stroke.id == active_stroke(session) {
                session.continue_surface_stroke(point, reach, PRESSURE);
            }
            return Ok(None);
        }

        self.stroke = Some(HandStroke { id: None });
        if session.stroke_active() {
            return Ok(None);
        }

        // The headset has its own GPU device and cannot see what the window's GPU brush paints
        let gpu_brush = session.brush_device.take();
        let started = session.begin_surface_stroke(point, reach, PRESSURE);
        session.brush_device = gpu_brush;
        started?;

        self.stroke = Some(HandStroke { id: active_stroke(session) });
        Ok(inactive_set_at(session, point, reach)
            .map(|name| trf("Texture set '{name}' is not active for painting. Select it in the Texture Sets list.", &[("name", &name)])))
    }

    /// Finish the stroke, if there is one
    pub(super) fn lift(&mut self, session: &mut Session) -> Result<()> {
        let Some(stroke) = self.stroke.take() else { return Ok(()) };
        if stroke.id.is_some() && stroke.id == active_stroke(session) { session.end_stroke() } else { Ok(()) }
    }

    pub(super) fn brush_look(&mut self, session: &Session) -> BrushLook {
        let measured = self.diagonal.filter(|(mesh, _)| *mesh == session.mesh_id);
        let (_, diagonal) = *self.diagonal.insert(measured.unwrap_or_else(|| {
            let (low, high) = session.mesh.bounds();
            (session.mesh_id, (high - low).length())
        }));
        let brush = &session.tool.brush;
        BrushLook { radius: brush.size * diagonal, opacity: brush.opacity, hardness: brush.hardness }
    }
}

fn active_stroke(session: &Session) -> Option<u64> {
    session.pending_display_stroke(session.stroke_texture_set()?).map(|(id, _)| id)
}

/// The name of the texture set at `point` when it is not the one that takes the paint
fn inactive_set_at(session: &Session, point: Vec3, reach: f32) -> Option<String> {
    let hit = nearest_surface_filtered(&session.mesh, &session.bvh, point, reach, &|_| true)?;
    let active = session.doc.project.texture_sets.get(session.ts())?;
    if active.material == hit.material {
        return None;
    }
    session.doc.project.texture_sets.iter().find(|set| set.material == hit.material).map(|set| set.name.clone())
}

/// The size and opacity of the brush as the desktop shows them
fn brush_values(session: &Session) -> String {
    let percent = |value: f32| if value < SMALL_PERCENT { format!("{value:.1} %") } else { format!("{value:.0} %") };
    let brush = &session.tool.brush;
    let (size, opacity) = (percent(brush.size / MAX_BRUSH_SIZE * PERCENT), percent(brush.opacity * PERCENT));
    format!("{} {size}\n{} {opacity}", tr("Size"), tr("Stroke opacity"))
}

#[cfg(test)]
mod tests {
    use texturecraft_engine::geom::primitives;

    use super::*;

    #[test]
    fn a_brush_that_keeps_its_size_in_the_hand_covers_less_of_a_larger_model_and_comes_back() {
        let mut session = Session::new_project("t", primitives::sphere(1.0, 8, 6), "builtin:sphere", None, 128).unwrap();
        let mut painter = Painter::default();
        let start = session.tool.brush.size;

        painter.run(&mut session, HandCommand::Rescale(2.0));
        assert!((session.tool.brush.size - start / 2.0).abs() < 1e-6);

        // Far beyond the smallest brush and back
        painter.run(&mut session, HandCommand::Rescale(1e6));
        assert!(session.tool.brush.size >= MIN_BRUSH_SIZE);
        painter.run(&mut session, HandCommand::Rescale(0.5e-6));
        assert!((session.tool.brush.size - start).abs() < 1e-4);
    }
}
