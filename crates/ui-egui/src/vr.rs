//! The open project in a VR headset. A thread of its own draws it on a GPU device of its own, at the
//! pace of the headset; the window sends it what changed in the project.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use texturecraft_engine::Session;
use texturecraft_engine::geom::glam::Vec3;
use texturecraft_xr::FrameTimes;

mod brush_grab;
mod brush_hands;
mod brush_look;
mod brush_ring;
mod brush_sphere;
mod brush_state;
mod controller_model;
mod controller_shape;
mod controller_signs;
mod figure;
mod hand_command;
mod hand_menu;
mod headset_loop;
mod hold;
mod label;
mod menu_item;
mod menu_press;
mod painter;
mod part_motion;
mod picture_maker;
mod project_scene;
mod symbol;
mod thumbstick;
mod thumbstick_axes;
mod window_command;

use crate::TextureCraftApp;
use crate::i18n::{tr, trf};
use crate::vr_settings::VrSettings;
use brush_look::BrushLook;
use hand_command::HandCommand;
use headset_loop::HeadsetLoop;
use painter::Painter;
use project_scene::{SceneUpdate, SentScene};
use window_command::WindowCommand;

/// A picture of one eye: width, height and RGBA8 (sRGB) pixels
pub type Picture = (u32, u32, Vec<u8>);

enum Request {
    Scene(Box<SceneUpdate>),
    Settings(VrSettings),
    /// Where the brush is beside the controller, in meters as a right hand holds it
    BrushOffset(Vec3),
    Brush(BrushLook),
    /// Show a text above the brush
    Label(String),
    Picture(Sender<Picture>),
}

/// The project in the headset; dropping it ends the VR session
pub struct VrView {
    requests: Sender<Request>,
    commands: Receiver<HandCommand>,
    /// What the hands asked the window to do, not done yet
    window_commands: Vec<WindowCommand>,
    painter: Painter,
    brush_look: Option<BrushLook>,
    settings: VrSettings,
    ended: Receiver<Result<FrameTimes, String>>,
    stop: Arc<AtomicBool>,
    sent: SentScene,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl VrView {
    /// Show `session` in the headset, with the brush at `brush_offset` beside the controller
    /// ([`VrView::brush_offset`]). `wake` runs when the hands did something, which [`VrView::update`]
    /// carries out, and when the VR session has ended.
    pub fn start(session: &mut Session, settings: VrSettings, brush_offset: [f32; 3], wake: impl Fn() + Clone + Send + 'static) -> Result<VrView, String> {
        let (requests, received) = channel();
        let (sender, ended) = channel();
        let (command_sender, commands) = channel();
        let stop = Arc::new(AtomicBool::new(false));

        let stopped = stop.clone();
        let language = crate::i18n::current().code;
        let thread = std::thread::Builder::new()
            .name("vr-view".into())
            .spawn(move || {
                let wake_window = wake.clone();
                let send = move |commands: Vec<HandCommand>| {
                    let any = !commands.is_empty();
                    for command in commands {
                        // The window may have closed in the meantime
                        let _ = command_sender.send(command);
                    }
                    if any {
                        wake_window();
                    }
                };
                let result = HeadsetLoop::start(language, Box::new(send)).and_then(|view| view.run(&received, &stopped));

                // The window may have closed in the meantime
                let _ = sender.send(result);
                wake();
            })
            .map_err(|error| error.to_string())?;

        let brush_offset = Vec3::from(brush_offset);
        let _ = requests.send(Request::Settings(settings));
        let _ = requests.send(Request::BrushOffset(brush_offset));
        let mut view = VrView {
            requests,
            commands,
            window_commands: Vec::new(),
            painter: Painter::new(brush_offset),
            brush_look: None,
            settings,
            ended,
            stop,
            sent: SentScene::default(),
            thread: Some(thread),
        };
        view.update(session);
        Ok(view)
    }

    /// Use `settings` from now on, also in the middle of a session
    pub fn change_settings(&mut self, settings: VrSettings) {
        if self.settings != settings {
            self.settings = settings;
            let _ = self.requests.send(Request::Settings(settings));
        }
    }

    /// Where the hands put the brush beside the controller, in meters as a right hand holds it
    pub fn brush_offset(&self) -> [f32; 3] {
        self.painter.brush_offset.to_array()
    }

    /// Show a message above the brush
    pub(crate) fn say(&self, text: String) {
        let _ = self.requests.send(Request::Label(text));
    }

    /// Do in `session` what the hands did, and show what changed in it since the last update
    pub fn update(&mut self, session: &mut Session) {
        let mut text = None;
        for command in self.commands.try_iter() {
            match command {
                HandCommand::Window(command) => self.window_commands.push(command),
                command => text = self.painter.run(session, command).or(text),
            }
        }
        if let Some(text) = text {
            self.say(text);
        }

        let look = self.painter.brush_look(session);
        if self.brush_look != Some(look) {
            self.brush_look = Some(look);
            let _ = self.requests.send(Request::Brush(look));
        }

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

    /// Keep the paint of a stroke under way, now that the headset no longer finishes it
    fn finish_stroke(&mut self, session: &mut Session) -> Result<(), String> {
        self.painter.lift(session).map_err(|error| error.to_string())
    }

    /// End the VR session and wait for it
    pub fn stop(mut self, session: &mut Session) -> Result<FrameTimes, String> {
        self.finish();
        self.finish_stroke(session)?;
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
        let result = view.stop(&mut app.session);
        report(app, result);
        return;
    }

    let ctx = ctx.clone();
    match VrView::start(&mut app.session, app.ui.prefs.vr, app.ui.vr_brush_offset, move || ctx.request_repaint()) {
        Ok(view) => app.vr = Some(view),
        Err(error) => report(app, Err(error)),
    }
}

/// Keep the headset up to date with the project and notice when the VR session ended
pub(crate) fn frame(app: &mut TextureCraftApp, ctx: &egui::Context) {
    let Some(view) = &mut app.vr else { return };
    if let Some(result) = view.ended() {
        let finished = view.finish_stroke(&mut app.session);
        app.vr = None;
        report(app, result.and_then(|times| finished.map(|()| times)));
        return;
    }

    if !app.session.project_open {
        if let Some(view) = app.vr.take() {
            let result = view.stop(&mut app.session);
            report(app, result);
        }
        return;
    }
    view.change_settings(app.ui.prefs.vr);
    view.update(&mut app.session);
    app.ui.vr_brush_offset = view.brush_offset();
    for command in std::mem::take(&mut view.window_commands) {
        run_window_command(app, ctx, command);
    }
}

fn run_window_command(app: &mut TextureCraftApp, ctx: &egui::Context, command: WindowCommand) {
    match command {
        WindowCommand::ChangeSettings(settings) => app.ui.prefs.vr = settings,
        WindowCommand::Save if app.session.path.is_some() => {
            crate::windows::file_action(app, ctx, "file.save");
        }

        // The file dialog opens on the desktop, where someone in the headset cannot see it
        WindowCommand::Save => app.toast(tr("This project has no file yet. Save it in the window first."), true),
        WindowCommand::LeaveVr if app.vr.is_some() => toggle(app, ctx),
        WindowCommand::LeaveVr => {}
    }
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
