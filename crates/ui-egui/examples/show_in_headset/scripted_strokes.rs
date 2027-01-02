//! Strokes up and down the front of the model, like a hand would paint them

use std::time::{Duration, Instant};

use texturecraft_engine::geom::glam::Vec3;
use texturecraft_engine::{Result, Session};

/// Time between two positions of the hand, at the 90 Hz of a PICO 4 Ultra
pub const HAND_MOVEMENT: Duration = Duration::from_micros(11_111);

/// Hand movements in one stroke, and how far it goes as a fraction of the model's height
const MOVEMENTS: u32 = 90;
const STROKE_HEIGHT: f32 = 0.3;

/// Strokes next to each other before they start again at the first, and the width they cover as a
/// fraction of the model's width
const COLUMNS: u32 = 8;
const COVERED_WIDTH: f32 = 0.1;

const PRESSURE: f32 = 1.0;

pub struct ScriptedStrokes {
    low: Vec3,
    size: Vec3,
    movement: u32,
    first_begin: Option<Duration>,
    begin: Timing,
    paint: Timing,
    end: Timing,
}

/// How long something took each time
#[derive(Default)]
pub struct Timing(Vec<Duration>);

impl ScriptedStrokes {
    pub fn new(session: &mut Session, brush_size: f32) -> ScriptedStrokes {
        session.tool.brush.size = brush_size;
        let (low, high) = session.mesh.bounds();
        ScriptedStrokes { low, size: high - low, movement: 0, first_begin: None, begin: Timing::default(), paint: Timing::default(), end: Timing::default() }
    }

    /// Move the hand once, starting or ending a stroke when it is time
    pub fn step(&mut self, session: &mut Session) -> Result<()> {
        let (stroke, movement) = (self.movement / MOVEMENTS, self.movement % MOVEMENTS);
        self.movement += 1;

        let column = (stroke % COLUMNS) as f32 / COLUMNS as f32 - 0.5;
        let along = movement as f32 / MOVEMENTS as f32 - 0.5;
        let place = Vec3::new(0.5 + column * COVERED_WIDTH, 0.65 + along * STROKE_HEIGHT, 1.0);
        let point = self.low + self.size * place;
        let reach = self.size.length();

        if movement == 0 {
            let started = Instant::now();
            session.begin_surface_stroke(point, reach, PRESSURE)?;
            // The first one also prepares what later strokes reuse
            if self.first_begin.is_none() {
                self.first_begin = Some(started.elapsed());
            } else {
                self.begin.0.push(started.elapsed());
            }
        } else if movement == MOVEMENTS - 1 {
            self.end.measure(|| session.end_stroke())?;
        } else {
            self.paint.measure(|| session.continue_surface_stroke(point, reach, PRESSURE));
        }
        Ok(())
    }

    pub fn report(&self) {
        println!("first stroke started in {:?}", self.first_begin.unwrap_or_default());
        self.begin.report("start a stroke");
        self.paint.report("paint one movement");
        self.end.report("end a stroke");
    }
}

impl Timing {
    pub fn measure<T>(&mut self, work: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let result = work();
        self.0.push(started.elapsed());
        result
    }

    pub fn report(&self, what: &str) {
        let mut times = self.0.clone();
        times.sort_unstable();
        let Some(slowest) = times.last() else { return };
        println!("{what}: median {:?}, 95% within {:?}, slowest {slowest:?} ({} times)", times[times.len() / 2], times[times.len() * 95 / 100], times.len());
    }
}
