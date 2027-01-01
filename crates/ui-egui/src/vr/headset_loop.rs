use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use texturecraft_engine::geom::glam::{Quat, Vec3};
use texturecraft_render::gpu_composite::{CompositeProgram, GPU_PIPELINES_PENDING, GPU_SURFACE_PENDING};
use texturecraft_render::{Frame, Renderer, ViewKind, wgpu};
use texturecraft_xr::{Eye, FrameTimes, VrSession, VrStep, Wearer};

use super::controller_model::ControllerModel;
use super::controller_shape::controller_shape;
use super::figure::Figure;
use super::hold::Hold;
use super::project_scene::{Look, SceneUpdate, SetMaterial};
use super::{Picture, Request};

/// The renderer's view for each eye
const EYE_VIEWS: [u64; 2] = [1, 2];

/// Time between two looks at a headset that shows nothing
const IDLE: Duration = Duration::from_millis(20);

/// Someone who looks straight ahead, for a picture while the headset is not worn
const RESTING: Wearer = Wearer { eyes: [resting_eye(-0.032), resting_eye(0.032)], hands: [None; 2] };

const fn resting_eye(side: f32) -> Eye {
    Eye { position: Vec3::new(side, 0.0, 0.0), rotation: Quat::IDENTITY, half_height: 1.0, size: [1600, 1600] }
}

/// Draws the project in the headset until it is told to stop
pub(super) struct HeadsetLoop {
    scene: Scene,
    vr: VrSession,
    /// The first error the GPU reported
    gpu_error: Arc<Mutex<Option<String>>>,
}

struct Scene {
    renderer: Renderer,
    bounds: Option<(Vec3, Vec3)>,
    look: Option<Look>,
    /// Texture sets whose layers the GPU still has to put together
    waiting: BTreeMap<usize, Box<CompositeProgram>>,
    figure: Option<Figure>,
    hold: Hold,
    /// The real controllers, or `None` to show bars
    controllers: Option<[ControllerModel; 2]>,
    pictures: Vec<Sender<Picture>>,
}

impl HeadsetLoop {
    pub(super) fn start() -> Result<HeadsetLoop, String> {
        let vr = VrSession::start()?;
        let gpu_error = Arc::new(Mutex::new(None));
        let reported = gpu_error.clone();
        vr.device().on_uncaptured_error(Arc::new(move |error: wgpu::Error| {
            reported.lock().unwrap_or_else(PoisonError::into_inner).get_or_insert_with(|| error.to_string());
        }));

        let mut renderer = Renderer::new(vr.device(), vr.queue(), vr.format());
        let controllers = if vr.has_pico_controllers() {
            ControllerModel::load_both(&mut renderer, vr.device(), vr.queue()).inspect_err(|error| log::warn!("bars stand for the controllers: {error}")).ok()
        } else {
            None
        };
        let scene =
            Scene { renderer, bounds: None, look: None, waiting: BTreeMap::new(), figure: None, hold: Hold::default(), controllers, pictures: Vec::new() };
        Ok(HeadsetLoop { scene, vr, gpu_error })
    }

    pub(super) fn run(mut self, requests: &Receiver<Request>, stop: &AtomicBool) -> Result<FrameTimes, String> {
        while !stop.load(Ordering::Relaxed) {
            for request in requests.try_iter() {
                match request {
                    Request::Scene(update) => self.scene.apply(self.vr.device(), self.vr.queue(), *update),
                    Request::Picture(sender) => self.scene.pictures.push(sender),
                }
            }

            // Also while nobody wears the headset, so the project is ready when it is put on
            let scene = &mut self.scene;
            scene.composite_next(self.vr.device(), self.vr.queue())?;

            let step = self.vr.step(|device, queue, wearer, pictures| scene.draw(device, queue, wearer, pictures))?;
            if let Some(error) = self.gpu_error.lock().unwrap_or_else(PoisonError::into_inner).take() {
                return Err(error);
            }

            match step {
                VrStep::Drawn => {}
                VrStep::Waiting => {
                    self.scene.forget_place();

                    if !self.scene.pictures.is_empty() {
                        self.scene.render(self.vr.device(), self.vr.queue(), &RESTING, false);
                        self.scene.answer_pictures(self.vr.device(), self.vr.queue());
                    }
                    std::thread::sleep(IDLE);
                }
                VrStep::Ended => break,
            }
        }
        Ok(self.vr.times())
    }
}

impl Scene {
    fn apply(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, update: SceneUpdate) {
        let renderer = &mut self.renderer;
        if let Some(scene) = update.mesh {
            renderer.set_mesh(device, queue, &scene.mesh, scene.id);
            self.bounds = Some(scene.mesh.bounds());
            self.figure = None;
        }
        if let Some(sets) = update.sets {
            renderer.set_texture_sets(device, queue, &sets.layouts, sets.material_count);
            self.waiting.clear();
        }
        if let Some(environment) = update.environment {
            renderer.set_environment(device, queue, &environment.name, environment.image.as_deref());
        }

        for (set, material) in update.materials {
            match material {
                SetMaterial::Layers(program) => {
                    self.waiting.insert(set, program);
                }
                SetMaterial::Tiles(tiles) => {
                    self.waiting.remove(&set);
                    for tile in tiles {
                        renderer.upload_tile(device, queue, set, tile.kind, tile.x, tile.y, &tile.pixels);
                    }
                }
            }
        }
        if let Some(look) = update.look {
            self.look = Some(look);
        }
    }

    /// Put the layers of one texture set together, so several large sets do not hold up one frame
    fn composite_next(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        let Some((set, program)) = self.waiting.pop_first() else { return Ok(()) };
        match self.renderer.composite_on_gpu(device, queue, set, &program) {
            Ok(()) => Ok(()),
            Err(reason) if matches!(reason.as_str(), GPU_PIPELINES_PENDING | GPU_SURFACE_PENDING) => {
                self.waiting.insert(set, program);
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    /// Render what the `wearer` sees of the model. It stays where it first stood in front of a `worn`
    /// headset until the hands move it.
    fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, wearer: &Wearer, worn: bool) {
        if let (Some(look), Some(bounds)) = (&self.look, self.bounds) {
            let mut figure = self.figure.unwrap_or_else(|| Figure::in_front_of(&wearer.eyes, bounds));
            if worn {
                self.hold.carry(&mut figure, &wearer.hands);
                self.figure = Some(figure);
            }

            for (controller, hand) in self.controllers.iter().flatten().zip(&wearer.hands) {
                controller.place(&mut self.renderer, queue, hand.as_ref(), &figure);
            }

            let bars = self.controllers.is_none();
            for (eye, view_id) in wearer.eyes.iter().zip(EYE_VIEWS) {
                let frame = Frame {
                    view_id,
                    size: eye.size,
                    kind: ViewKind::Scene,
                    camera: figure.camera(eye),
                    shade: look.shade,
                    visible: look.visible.clone(),
                    overlay: wearer.hands.iter().flatten().filter(|_| bars).flat_map(|hand| controller_shape(hand, eye, &figure)).collect(),
                };
                self.renderer.submit_view_with_heights(device, queue, &frame, &look.heights);
            }
        }
    }

    fn draw(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, wearer: &Wearer, pictures: &[wgpu::TextureView; 2]) {
        self.render(device, queue, wearer, true);

        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("tc_vr_eyes") });
        for ((eye, picture), view_id) in wearer.eyes.iter().zip(pictures).zip(EYE_VIEWS) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("tc_vr_eye"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: picture,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                })],
                ..Default::default()
            });
            let [width, height] = eye.size;
            self.renderer.blit(queue, &mut pass, view_id, [0.0, 0.0, width as f32, height as f32], eye.size);
        }
        queue.submit([encoder.finish()]);

        self.answer_pictures(device, queue);
    }

    /// Let the model stand in front of the headset again when it shows something next, unless the user
    /// already put the model somewhere. The headset may start while it lies on a table.
    fn forget_place(&mut self) {
        if !self.hold.was_used() {
            self.figure = None;
        }
    }

    fn answer_pictures(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        // A picture of a half-finished project would mislead
        if self.look.is_some() && self.waiting.is_empty() {
            for sender in self.pictures.drain(..) {
                if let Some(picture) = self.renderer.read_view(device, queue, EYE_VIEWS[0]) {
                    let _ = sender.send(picture);
                }
            }
        }
    }
}
