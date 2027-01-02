//! Live strokes that follow a point in space, such as the tip of a tracked controller, instead of
//! a viewport pixel

use texturecraft_geom::glam::Vec3;
use texturecraft_paint::nearest_surface_filtered;

use crate::session::{Session, Tool};
use crate::{EngineError, Result};

/// The surface point may move this many times as far as the point in space that it follows, before
/// it counts as a jump to another part of the mesh
const LONGEST_SLIDE: f32 = 4.0;

/// Surface points this many brush radii apart still belong together, however little the point moved
const SAME_PLACE: f32 = 2.0;

impl Session {
    /// Start a stroke at the surface nearest to `point` (mesh space), at most `reach` away.
    /// Returns false when nothing is in reach: the stroke starts anyway and paints once the point
    /// comes near the mesh. Continue with [`Session::continue_surface_stroke`] and finish with
    /// [`Session::end_stroke`] or [`Session::cancel_stroke`]. The camera does not hide any
    /// surface from these strokes, and the brush's lazy mouse does not apply.
    pub fn begin_surface_stroke(&mut self, point: Vec3, reach: f32, pressure: f32) -> Result<bool> {
        self.prepare_stroke_start()?;
        if !matches!(self.tool.tool, Tool::Paint | Tool::Eraser | Tool::Smudge | Tool::Clone) {
            return Err(EngineError::Other("use a brush tool (Paint, Eraser, Smudge or Clone) to paint from a point in space".into()));
        }

        let first_uv = if self.tool.tool == Tool::Clone {
            nearest_surface_filtered(&self.mesh, &self.bvh, point, reach.max(0.0), &|_| true).map(|hit| hit.uv)
        } else {
            None
        };

        // A stencil is placed in the camera's view, which these strokes do not use
        self.start_stroke(self.viewport, false, first_uv, true)?;

        // A replay repaints through the camera's view and would drop what it could not see
        if let Some(active) = self.stroke.as_mut() {
            active.replay = None;
        }

        Ok(self.continue_surface_stroke(point, reach, pressure))
    }

    /// Add a point in space to the active stroke. Returns whether the mesh was in reach; the
    /// stroke lifts off the surface when it was not. It also starts a new run when the nearest
    /// surface jumps to another part of the mesh, so no line joins an arm and the body beside it.
    pub fn continue_surface_stroke(&mut self, point: Vec3, reach: f32, pressure: f32) -> bool {
        let Some(active) = self.stroke.as_mut().filter(|active| !active.releasing) else { return false };
        let Some(hit) = nearest_surface_filtered(&self.mesh, &active.bvh, point, reach.max(0.0), &|_| true) else {
            active.stroke.lift();
            return false;
        };

        let moved = active.surface_tip.replace(point).map_or(0.0, |tip| tip.distance(point));
        let slid = active.stroke.last_hit().map_or(0.0, |last| last.pos.distance(hit.pos));
        if slid > (moved * LONGEST_SLIDE).max(active.stroke.radius * SAME_PLACE) {
            active.stroke.lift();
        }

        self.continue_stroke_with(false, |stroke, context| stroke.add_surface(context, hit, pressure))
    }
}
