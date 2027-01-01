use glam::{Quat, Vec3};
use openxr::{Fovf, Posef, Quaternionf, Vector3f};

/// One eye of the headset for one frame: where it is in the room and how wide its picture is.
/// The room is in meters with +Y up. The eye looks along its own -Z.
///
/// The picture is symmetric around that direction and covers what the lens shows, which is usually
/// wider on one side, so any camera with a plain field of view can draw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Eye {
    pub position: Vec3,
    pub rotation: Quat,
    /// Tangent of half the vertical field of view
    pub half_height: f32,
    /// Size of the picture in pixels; its shape gives the horizontal field of view
    pub size: [u32; 2],
}

impl Eye {
    pub(crate) fn new(pose: Posef, lens: Fovf, size: [u32; 2]) -> Eye {
        let (position, rotation) = (pose.position, pose.orientation);
        let [half_width, half_height] = half_extents(lens);
        Eye {
            position: Vec3::new(position.x, position.y, position.z),
            rotation: Quat::from_xyzw(rotation.x, rotation.y, rotation.z, rotation.w).normalize(),
            half_height: half_height.max(half_width / aspect(size)),
            size,
        }
    }

    pub(crate) fn pose(&self) -> Posef {
        let (position, rotation) = (self.position, self.rotation);
        Posef {
            position: Vector3f { x: position.x, y: position.y, z: position.z },
            orientation: Quaternionf { x: rotation.x, y: rotation.y, z: rotation.z, w: rotation.w },
        }
    }

    /// The field of view the picture was drawn with, for the runtime to place it
    pub(crate) fn field_of_view(&self) -> Fovf {
        let up = self.half_height.atan();
        let right = (self.half_height * aspect(self.size)).atan();
        Fovf { angle_left: -right, angle_right: right, angle_up: up, angle_down: -up }
    }
}

/// The picture size that keeps the pixel density of the runtime's `recommended` size over the
/// symmetric picture, which is larger than what the lens shows
pub(crate) fn symmetric_size(lens: Fovf, recommended: [u32; 2], largest: [u32; 2]) -> [u32; 2] {
    let [half_width, half_height] = half_extents(lens);
    let shown = [lens.angle_right.tan() - lens.angle_left.tan(), lens.angle_up.tan() - lens.angle_down.tan()];
    let grow = [2.0 * half_width / shown[0], 2.0 * half_height / shown[1]];
    let wanted = [recommended[0] as f32 * grow[0], recommended[1] as f32 * grow[1]];

    // Shrink both sides alike, so the picture keeps its shape
    let fit = (largest[0] as f32 / wanted[0]).min(largest[1] as f32 / wanted[1]).min(1.0);
    wanted.map(|side| (side * fit).round().max(1.0) as u32)
}

/// Tangents of half the field of view, wide enough for the wider side
fn half_extents(lens: Fovf) -> [f32; 2] {
    [lens.angle_left.tan().abs().max(lens.angle_right.tan().abs()), lens.angle_up.tan().abs().max(lens.angle_down.tan().abs())]
}

fn aspect(size: [u32; 2]) -> f32 {
    size[0].max(1) as f32 / size[1].max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    const LENS: Fovf = Fovf { angle_left: -0.9, angle_right: 0.7, angle_up: 0.8, angle_down: -0.85 };

    #[test]
    fn the_picture_covers_what_the_lens_shows() {
        for largest in [[8192, 8192], [1000, 8192]] {
            let size = symmetric_size(LENS, [2000, 2100], largest);
            assert!(size[0] <= largest[0] && size[1] <= largest[1]);

            const ROUNDING: f32 = 1e-3;
            let drawn = Eye::new(Posef::IDENTITY, LENS, size).field_of_view();
            assert!(drawn.angle_left <= LENS.angle_left + ROUNDING && drawn.angle_right >= LENS.angle_right);
            assert!(drawn.angle_up >= LENS.angle_up && drawn.angle_down <= LENS.angle_down + ROUNDING);
        }
    }
}
