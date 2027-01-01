use std::time::Duration;

/// How well the pictures keep up with the headset
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameTimes {
    pub frames: u32,
    /// Headset refreshes that had to repeat an older picture
    pub missed: u32,
    /// Time between two refreshes of the headset
    pub refresh: Duration,
    /// Total time spent drawing, until the GPU had the work
    pub drawing: Duration,
    pub slowest: Duration,
}

impl FrameTimes {
    pub(crate) fn add(&mut self, since_last: Option<Duration>, refresh: Duration, drawing: Duration) {
        self.frames += 1;
        self.refresh = refresh;
        self.drawing += drawing;
        self.slowest = self.slowest.max(drawing);

        if let Some(since_last) = since_last.filter(|_| !refresh.is_zero()) {
            let refreshes = (since_last.as_secs_f64() / refresh.as_secs_f64()).round() as u32;
            self.missed += refreshes.saturating_sub(1);
        }
    }

    pub fn average(&self) -> Duration {
        self.drawing / self.frames.max(1)
    }
}
