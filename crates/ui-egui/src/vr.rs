//! The open project in a VR headset. A thread of its own draws it on a GPU device of its own, at the
//! pace of the headset; the window sends it what changed in the project.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use texturecraft_engine::Session;
use texturecraft_xr::FrameTimes;

mod controller_model;
mod controller_shape;
mod figure;
mod headset_loop;
mod hold;
mod part_motion;
mod project_scene;

use crate::TextureCraftApp;
use crate::i18n::{tr, trf};
use headset_loop::HeadsetLoop;
use project_scene::{SceneUpdate, SentScene};

/// A picture of one eye: width, height and RGBA8 (sRGB) pixels
pub type Picture = (u32, u32, Vec<u8>);

enum Request {
    Scene(Box<SceneUpdate>),
    Picture(Sender<Picture>),
}

/// The project in the headset; dropping it ends the VR session
pub struct VrView {
    requests: Sender<Request>,
    ended: Receiver<Result<FrameTimes, String>>,
    stop: Arc<AtomicBool>,
    sent: SentScene,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl VrView {
    /// Show `session` in the headset; `wake` runs when the VR session has ended
    pub fn start(session: &mut Session, wake: impl FnOnce() + Send + 'static) -> Result<VrView, String> {
        let (requests, received) = channel();
        let (sender, ended) = channel();
        let stop = Arc::new(AtomicBool::new(false));

        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("vr-view".into())
            .spawn(move || {
                let result = HeadsetLoop::start().and_then(|view| view.run(&received, &stopped));

                // The window may have closed in the meantime
                let _ = sender.send(result);
                wake();
            })
            .map_err(|error| error.to_string())?;

        let mut view = VrView { requests, ended, stop, sent: SentScene::default(), thread: Some(thread) };
        view.update(session);
        Ok(view)
    }

    /// Send what changed in `session` since the last update
    pub fn update(&mut self, session: &mut Session) {
        if let Some(update) = self.sent.update(session) {
            // A session that ended reports why through `ended`
            let _ = self.requests.send(Request::Scene(Box::new(update)));
        }
    }

    /// How the VR session went, once it has ended
    pub fn ended(&self) -> Option<Result<FrameTimes, String>> {
        match self.ended.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("the VR view stopped unexpectedly".into())),
        }
    }

    /// End the VR session and wait for it
    pub fn stop(mut self) -> Result<FrameTimes, String> {
        self.finish();
        self.ended().unwrap_or_else(|| Err("the VR view stopped unexpectedly".into()))
    }

    /// What the left eye sees once the project is ready, or would see when nobody wears the headset
    pub fn picture(&self) -> Receiver<Picture> {
        let (sender, picture) = channel();
        let _ = self.requests.send(Request::Picture(sender));
        picture
    }

    fn finish(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            // A crash shows as a missing result
            let _ = thread.join();
        }
    }
}

impl Drop for VrView {
    fn drop(&mut self) {
        self.finish();
    }
}

/// Enter VR, or leave it
pub(crate) fn toggle(app: &mut TextureCraftApp, ctx: &egui::Context) {
    if let Some(view) = app.vr.take() {
        report(app, view.stop());
        return;
    }

    let ctx = ctx.clone();
    match VrView::start(&mut app.session, move || ctx.request_repaint()) {
        Ok(view) => app.vr = Some(view),
        Err(error) => report(app, Err(error)),
    }
}

/// Keep the headset up to date with the project and notice when the VR session ended
pub(crate) fn frame(app: &mut TextureCraftApp, _ctx: &egui::Context) {
    let Some(view) = &mut app.vr else { return };
    if let Some(result) = view.ended() {
        app.vr = None;
        report(app, result);
        return;
    }

    if !app.session.project_open {
        if let Some(view) = app.vr.take() {
            report(app, view.stop());
        }
        return;
    }
    view.update(&mut app.session);
}

fn report(app: &mut TextureCraftApp, result: Result<FrameTimes, String>) {
    match result {
        Ok(times) => {
            log::info!("VR ended: {times:?}");
            app.toast(tr("Left VR"), false);
        }
        Err(error) => {
            log::warn!("VR failed: {error}");
            app.toast(trf("VR stopped: {error}", &[("error", &error)]), true);
        }
    }
}
