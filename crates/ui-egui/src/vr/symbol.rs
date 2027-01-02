use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

use crate::i18n::n_;

/// Our own simple drawings for the signs around the controller. Each fills a square from -1 to 1 with Y down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Symbol {
    Undo,
    Redo,
    /// A magnet that pulls the brush
    GrabBrush,
    /// A gear
    Settings,
    /// A folder
    Files,
}

/// Width of the lines, and steps in a curve
const LINE: f32 = 0.22;
const STEPS: usize = 24;

/// Of the gear
const TEETH: usize = 8;

impl Symbol {
    /// The English word under the drawing, translated where it is shown
    pub(super) fn word(self) -> &'static str {
        match self {
            Symbol::Undo => n_("Undo"),
            Symbol::Redo => n_("Redo"),
            Symbol::GrabBrush => n_("Grab brush"),
            Symbol::Settings => n_("Settings"),
            Symbol::Files => n_("Files"),
        }
    }

    pub(super) fn draw(self, painter: &Painter, square: Rect, ink: Color32) {
        let half = square.width() * 0.5;
        let at = |x: f32, y: f32| square.center() + vec2(x, y) * half;
        let stroke = Stroke::new(LINE * half, ink);
        let line = |points: Vec<Pos2>| painter.add(Shape::line(points, stroke));

        match self {
            Symbol::Undo | Symbol::Redo => {
                // An arrow that turns back, mirrored for redo
                let side = if self == Symbol::Undo { 1.0 } else { -1.0 };
                let mut points = vec![at(-0.4 * side, -0.4)];
                points.extend(arc(pos2(0.2, 0.1), 0.5, -90.0, 90.0).into_iter().map(|point| at(point.x * side, point.y)));
                points.push(at(-0.5 * side, 0.6));
                line(points);
                painter.add(Shape::convex_polygon(vec![at(-0.9 * side, -0.4), at(-0.35 * side, -0.85), at(-0.35 * side, 0.05)], ink, Stroke::NONE));
            }
            Symbol::GrabBrush => {
                let mut points = vec![at(-0.5, -0.35)];
                points.extend(arc(pos2(0.0, 0.2), 0.5, 180.0, 0.0).into_iter().map(|point| at(point.x, point.y)));
                points.push(at(0.5, -0.35));
                line(points);
                for side in [-0.5, 0.5] {
                    line(vec![at(side, -0.5), at(side, -0.8)]);
                }
            }
            Symbol::Settings => {
                line(arc(Pos2::ZERO, 0.45, 0.0, 360.0).into_iter().map(|point| at(point.x, point.y)).collect());
                for tooth in 0..TEETH {
                    let (sine, cosine) = (tooth as f32 / TEETH as f32 * std::f32::consts::TAU).sin_cos();
                    line(vec![at(cosine * 0.5, sine * 0.5), at(cosine * 0.85, sine * 0.85)]);
                }
            }
            Symbol::Files => {
                let corners = [(-0.8, 0.6), (-0.8, -0.6), (-0.25, -0.6), (-0.05, -0.35), (0.8, -0.35), (0.8, 0.6)];
                painter.add(Shape::closed_line(corners.map(|(x, y)| at(x, y)).to_vec(), stroke));
            }
        }
    }
}

/// Points on a circle from one angle to another, in degrees clockwise from the right
fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    (0..=STEPS)
        .map(|step| {
            let (sine, cosine) = (from + (to - from) * step as f32 / STEPS as f32).to_radians().sin_cos();
            center + vec2(cosine, sine) * radius
        })
        .collect()
}
