//! Keeps track of whether a VR headset is connected, without holding up the window

use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::{Duration, Instant};

use texturecraft_xr::HeadsetStatus;

/// Time between two looks while the window has the focus
const LOOK_INTERVAL: Duration = Duration::from_secs(10);

/// Looks for a headset on a thread of its own, and only while the user is at the window: another
/// VR app running in front of it is left alone
pub struct HeadsetWatch {
    look: fn() -> HeadsetStatus,
    status: HeadsetStatus,
    answer: Option<Receiver<HeadsetStatus>>,
    last_look: Option<Instant>,
}

impl HeadsetWatch {
    /// Watch with `look`, normally [`texturecraft_xr::find_headset`]
    pub fn new(look: fn() -> HeadsetStatus) -> HeadsetWatch {
        HeadsetWatch { look, status: HeadsetStatus::default(), answer: None, last_look: None }
    }

    pub fn status(&self) -> &HeadsetStatus {
        &self.status
    }

    /// Take a finished look's answer and start the next look when it is due
    pub(crate) fn frame(&mut self, ctx: &egui::Context) {
        if let Some(answer) = &self.answer {
            match answer.try_recv() {
                Ok(status) => {
                    self.answer = None;
                    self.set_status(status);
                }
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.answer = None;
                    self.set_status(HeadsetStatus::Failed("the search for a headset stopped unexpectedly".into()));
                }
            }
        }

        if !ctx.input(|input| input.focused) {
            return;
        }

        let since_look = self.last_look.map(|last| last.elapsed());
        if let Some(remaining) = since_look.and_then(|since| LOOK_INTERVAL.checked_sub(since)).filter(|remaining| !remaining.is_zero()) {
            ctx.request_repaint_after(remaining);
            return;
        }

        self.start_look(ctx);
    }

    fn start_look(&mut self, ctx: &egui::Context) {
        let (sender, receiver) = channel();
        let (look, wake) = (self.look, ctx.clone());
        self.last_look = Some(Instant::now());

        let started = std::thread::Builder::new().name("headset-watch".into()).spawn(move || {
            // The window may have closed in the meantime
            let _ = sender.send(look());
            wake.request_repaint();
        });
        match started {
            Ok(_) => self.answer = Some(receiver),
            Err(error) => self.set_status(HeadsetStatus::Failed(error.to_string())),
        }
    }

    fn set_status(&mut self, status: HeadsetStatus) {
        if self.status == status {
            return;
        }

        match &status {
            HeadsetStatus::Failed(error) => log::warn!("could not look for a VR headset: {error}"),
            other => log::info!("VR headset: {other:?}"),
        }
        self.status = status;
    }
}
