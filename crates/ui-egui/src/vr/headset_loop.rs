use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use texturecraft_engine::geom::glam::{Quat, Vec3};
use texturecraft_engine::geom::{Bvh, Mesh};
use texturecraft_engine::paint::nearest_surface_filtered;
use texturecraft_render::gpu_composite::{CompositeProgram, GPU_PIPELINES_PENDING, GPU_SURFACE_PENDING};
use texturecraft_render::{Frame, OverlayQuad, Renderer, ViewKind, wgpu};
use texturecraft_xr::{Eye, FrameTimes, Hand, VrSession, VrStep, Wearer};

use super::brush_grab::BrushGrab;
use super::brush_hands::BrushHands;
use super::brush_look::BrushLook;
use super::brush_ring::{brush_line, brush_ring};
use super::brush_state::BrushState;
use super::controller_model::ControllerModel;
use super::controller_shape::controller_shape;
use super::controller_signs::ControllerSigns;
use super::figure::Figure;
use super::hand_command::HandCommand;
use super::hand_menu::HandMenu;
use super::hold::Hold;
use super::label::Label;
use super::picture_maker::PictureMaker;
use super::project_scene::{Look, SceneUpdate, SetMaterial};
use super::thumbstick::Thumbstick;
use super::thumbstick_axes::{SHOW_AXES, thumbstick_axes};
use super::{Picture, Request};
use crate::vr_settings::{PaintingHand, VrSettings};

/// The renderer's view for each eye
const EYE_VIEWS: [u64; 2] = [1, 2];

/// Changed regions of textures to put together in one frame, which are small while the user paints
const REGIONS_PER_FRAME: usize = 4;

/// After a pause the thumbstick does not catch up more than this, in seconds
const LONGEST_FRAME: f32 = 0.05;

/// Time between two looks at a headset that shows nothing
const IDLE: Duration = Duration::from_millis(20);

/// Someone who looks straight ahead, for a picture while the headset is not worn
const RESTING: Wearer = Wearer { eyes: [resting_eye(-0.032), resting_eye(0.032)], hands: [None; 2] };

const fn resting_eye(side: f32) -> Eye {
    Eye { position: Vec3::new(side, 0.0, 0.0), rotation: Quat::IDENTITY, half_height: 1.0, size: [1600, 1600] }
}

/// Hands what the user does to the window
pub(super) type CommandSender = Box<dyn Fn(Vec<HandCommand>)>;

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
    surface: Option<(Arc<Mesh>, Arc<Bvh>)>,
    /// What the GPU still has to put together for each texture set, in this order
    waiting: BTreeMap<usize, VecDeque<Box<CompositeProgram>>>,
    figure: Option<Figure>,
    hold: Hold,
    /// The real controllers, or `None` to show bars
    controllers: Option<[ControllerModel; 2]>,
    brush: Brush,
    maker: PictureMaker,
    label: Label,
    signs: ControllerSigns,
    menu: HandMenu,
    /// Whether to show the axes of the thumbsticks
    axes: bool,
    pictures: Vec<Sender<Picture>>,
}

/// The brush in the user's hand
struct Brush {
    hands: BrushHands,
    grab: BrushGrab,
    /// `None` until the window tells it
    look: Option<BrushLook>,
    /// How close to the model it paints, in units of the model
    reach: f32,
    moved: Instant,
    commands: CommandSender,
}

impl HeadsetLoop {
    pub(super) fn start(language: &str, commands: CommandSender) -> Result<HeadsetLoop, String> {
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
        let scene = Scene::new(renderer, controllers, vr.device(), language, commands);
        Ok(HeadsetLoop { scene, vr, gpu_error })
    }

    pub(super) fn run(mut self, requests: &Receiver<Request>, stop: &AtomicBool) -> Result<FrameTimes, String> {
        while !stop.load(Ordering::Relaxed) {
            for request in requests.try_iter() {
                match request {
                    Request::Scene(update) => self.scene.apply(self.vr.device(), self.vr.queue(), *update),
                    Request::Settings(settings) => self.scene.brush.change_hands(settings),
                    Request::BrushOffset(offset) => self.scene.brush.grab = BrushGrab::new(offset),
                    Request::Brush(look) => self.scene.brush.look = Some(look),
                    Request::Label(text) => self.scene.write_label(self.vr.device(), self.vr.queue(), &text),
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
                    self.scene.brush.let_go();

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

impl Brush {
    fn change_hands(&mut self, settings: VrSettings) {
        self.let_go();
        self.hands = BrushHands::new(settings);
    }

    /// Let the other hand pull the brush; returns the hands with the tip of the painting one at the brush
    fn hold(&mut self, hands: &[Option<Hand>; 2]) -> [Option<Hand>; 2] {
        let (side, brush) = (self.hands.painting_hand(), self.hands.painting(hands));
        if let Some(offset) = self.grab.follow(side, brush, self.hands.other(hands), self.hands.is_painting()) {
            (self.commands)(vec![HandCommand::PlaceBrush(offset)]);
        }
        let brush = brush.map(|hand| self.grab.with_brush(side, *hand));
        match side {
            PaintingHand::Left => [brush, hands[1]],
            PaintingHand::Right => [hands[0], brush],
        }
    }

    /// Tell the window what the hands do now that the model `grew` this many times
    fn follow(&mut self, hands: &[Option<Hand>; 2], surface: Option<&(Arc<Mesh>, Arc<Bvh>)>, figure: &Figure, grew: f32) {
        let seconds = self.moved.elapsed().as_secs_f32().min(LONGEST_FRAME);
        self.moved = Instant::now();
        if let Some(BrushLook { radius, .. }) = self.look {
            let near = |point, reach| surface.is_some_and(|(mesh, bvh)| nearest_surface_filtered(mesh, bvh, point, reach, &|_| true).is_some());
            self.reach = self.hands.reach(hands, figure, radius, near);
            (self.commands)(self.hands.commands(hands, figure, self.reach, grew, seconds));
        }
    }

    fn let_go(&mut self) {
        (self.commands)(self.hands.let_go().into_iter().collect());
    }

    fn ring(&self, wearer: &Wearer, surface: Option<&(Arc<Mesh>, Arc<Bvh>)>, figure: &Figure) -> Vec<OverlayQuad> {
        let (Some(hand), Some((mesh, bvh)), Some(look)) = (self.hands.painting(&wearer.hands), surface, self.look) else {
            return Vec::new();
        };
        let eye = figure.to_model(wearer.eyes[0].position);
        let state = if self.grab.is_pulling() {
            BrushState::Moving
        } else if self.hands.is_painting() {
            BrushState::Painting
        } else {
            BrushState::Ready
        };
        brush_ring((mesh, bvh), figure.to_model(hand.tip), self.reach, look, eye, state, figure)
    }
}

impl Scene {
    fn new(mut renderer: Renderer, controllers: Option<[ControllerModel; 2]>, device: &wgpu::Device, language: &str, commands: CommandSender) -> Scene {
        let label = Label::new(&mut renderer, device);
        let signs = ControllerSigns::new(&mut renderer, device);
        let menu = HandMenu::new(&mut renderer, device);
        Scene {
            renderer,
            bounds: None,
            look: None,
            surface: None,
            waiting: BTreeMap::new(),
            figure: None,
            hold: Hold::default(),
            controllers,
            brush: Brush { hands: BrushHands::default(), grab: BrushGrab::default(), look: None, reach: 0.0, moved: Instant::now(), commands },
            maker: PictureMaker::new(device, language),
            label,
            signs,
            menu,
            axes: std::env::var_os(SHOW_AXES).is_some(),
            pictures: Vec::new(),
        }
    }

    fn write_label(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, text: &str) {
        self.label.write(&mut self.maker, device, queue, text);
    }

    fn apply(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, update: SceneUpdate) {
        let renderer = &mut self.renderer;
        if let Some(scene) = update.mesh {
            renderer.set_mesh(device, queue, &scene.mesh, scene.id);
            self.bounds = Some(scene.mesh.bounds());
            self.surface = Some((scene.mesh, scene.bvh));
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
                    let waiting = self.waiting.entry(set).or_default();

                    // The whole texture set replaces what came before
                    if program.region().is_none() {
                        waiting.clear();
                    }
                    waiting.push_back(program);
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

    /// Put the layers of one texture set or a few regions together, so several large sets do not hold up one frame
    fn composite_next(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<(), String> {
        for _ in 0..REGIONS_PER_FRAME {
            let Some(mut entry) = self.waiting.first_entry() else { break };
            let set = *entry.key();
            let Some(program) = entry.get_mut().pop_front() else {
                entry.remove();
                continue;
            };

            match self.renderer.composite_on_gpu(device, queue, set, &program) {
                Ok(()) if program.region().is_some() => {}
                Ok(()) => break,
                Err(reason) if matches!(reason.as_str(), GPU_PIPELINES_PENDING | GPU_SURFACE_PENDING) => {
                    entry.get_mut().push_front(program);
                    break;
                }
                Err(error) => return Err(error),
            }
        }
        self.waiting.retain(|_, programs| !programs.is_empty());
        Ok(())
    }

    /// Render what the `wearer` sees of the model. It stays where it first stood in front of a `worn`
    /// headset until the hands move it.
    fn render(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, wearer: &Wearer, worn: bool) {
        if let (Some(look), Some(bounds)) = (&self.look, self.bounds) {
            let settings = self.brush.hands.settings();
            let mut hands = wearer.hands;
            if let Some(command) = self.menu.follow(&mut hands, wearer, settings, self.brush.hands.is_painting()) {
                (self.brush.commands)(vec![HandCommand::Window(command)]);
            }

            // The brush can float beside the controller
            let reaching = Wearer { hands: self.brush.hold(&hands), ..*wearer };
            let mut figure = self.figure.unwrap_or_else(|| Figure::in_front_of(&wearer.eyes, bounds));
            if worn {
                let before = figure;
                self.hold.carry(&mut figure, &wearer.hands);
                self.figure = Some(figure);
                self.brush.follow(&reaching.hands, self.surface.as_ref(), &figure, figure.growth_since(before));
            }

            for (controller, hand) in self.controllers.iter().flatten().zip(&wearer.hands) {
                controller.place(&mut self.renderer, queue, hand.as_ref(), &figure);
            }

            self.label.place(&mut self.renderer, queue, wearer, self.brush.hands.painting(&reaching.hands), &figure);
            let other = self.brush.hands.other(&hands);
            self.signs.light(&mut self.maker, device, queue, other, self.brush.grab.can_pull());
            self.signs.place(&mut self.renderer, queue, wearer, other, self.brush.hands.painting_hand(), &figure);
            self.menu.show(&mut self.maker, &mut self.renderer, device, queue, settings, &figure);

            let mut ring = self.brush.ring(&reaching, self.surface.as_ref(), &figure);
            if let Some((controller, brush)) = self.brush.hands.painting(&wearer.hands).zip(self.brush.hands.painting(&reaching.hands)) {
                ring.extend(brush_line(controller.tip, brush.tip, wearer.eyes[0].position, &figure));

                // Shows that the other hand is close enough to pull the brush
                if let Some(other) = other.filter(|_| self.brush.grab.can_pull()) {
                    ring.extend(brush_line(other.tip, brush.tip, wearer.eyes[0].position, &figure));
                }
            }

            if self.menu.is_touched() {
                ring.clear();
            }
            if self.axes {
                for (controller, hand) in wearer.hands.iter().enumerate() {
                    ring.extend(hand.iter().flat_map(|hand| thumbstick_axes(hand, Thumbstick::of(controller), wearer.eyes[0].position, &figure)));
                }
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
                    overlay: wearer
                        .hands
                        .iter()
                        .flatten()
                        .filter(|_| bars)
                        .flat_map(|hand| controller_shape(hand, eye, &figure))
                        .chain(ring.iter().copied())
                        .collect(),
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

#[cfg(test)]
mod tests {
    use std::sync::mpsc::channel;

    use serde_json::json;
    use texturecraft_engine::geom::glam::Vec2;
    use texturecraft_engine::geom::primitives;
    use texturecraft_engine::{Session, execute};
    use texturecraft_render::headless::Headless;

    use super::*;
    use crate::vr::hand_menu::Target;
    use crate::vr::menu_item::{Menu, MenuItem};
    use crate::vr::painter::Painter;
    use crate::vr::project_scene::SentScene;
    use crate::vr::window_command::WindowCommand;

    /// The front of a model that stands in front of [`RESTING`]
    const FRONT: Vec3 = Vec3::new(0.0, -0.2, -0.5);

    /// Someone whose right hand touches the front of the model
    fn touching(trigger: f32) -> Wearer {
        let hand = Hand {
            position: FRONT,
            rotation: Quat::IDENTITY,
            aim_position: FRONT,
            aim_rotation: Quat::IDENTITY,
            tip: FRONT,
            trigger,
            squeeze: 0.0,
            gripping: false,
            stick: Vec2::ZERO,
            ..Hand::default()
        };
        Wearer { hands: [None, Some(hand)], ..RESTING }
    }

    /// How many pixels of the left eye's picture are clearly red
    fn red_pixels(scene: &mut Scene, device: &wgpu::Device, queue: &wgpu::Queue) -> usize {
        let (_, _, pixels) = scene.renderer.read_view(device, queue, EYE_VIEWS[0]).unwrap();
        pixels.as_chunks::<4>().0.iter().filter(|pixel| pixel[0] > 100 && pixel[1] < 60 && pixel[2] < 60).count()
    }

    #[test]
    fn a_pull_of_the_trigger_paints_what_the_eyes_see_and_undo_takes_it_away() {
        let Ok(gpu) = Headless::for_tests() else { return };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let renderer = Renderer::new(device, queue, wgpu::TextureFormat::Rgba8UnormSrgb);
        let mut session = Session::new_project("t", primitives::sphere(1.0, 48, 24), "builtin:sphere", None, 512).unwrap();
        execute(&mut session, "tool.material", &json!({"channel": "baseColor", "color": [1.0, 0.0, 0.0]})).unwrap();

        let (sender, commands) = channel();
        let send = move |batch: Vec<HandCommand>| batch.into_iter().for_each(|command| sender.send(command).unwrap());
        let mut scene = Scene::new(renderer, None, device, "en", Box::new(send));
        let (mut painter, mut sent) = (Painter::default(), SentScene::default());

        let mut show = |wearer: &Wearer, session: &mut Session, painter: &mut Painter| {
            scene.brush.look = Some(painter.brush_look(session));
            if let Some(update) = sent.update(session) {
                scene.apply(device, queue, update);
            }
            scene.composite_next(device, queue).unwrap();
            scene.render(device, queue, wearer, true);
            for command in commands.try_iter() {
                painter.run(session, command);
            }
            red_pixels(&mut scene, device, queue)
        };

        show(&touching(0.0), &mut session, &mut painter);
        assert_eq!(show(&touching(0.0), &mut session, &mut painter), 0, "a touch alone does not paint");
        show(&touching(1.0), &mut session, &mut painter);
        assert!(show(&touching(1.0), &mut session, &mut painter) > 0, "painted while the trigger is held");
        show(&touching(0.0), &mut session, &mut painter);
        // The spheres of the brush would cover the paint
        assert!(show(&RESTING, &mut session, &mut painter) > 0, "still there after the stroke");

        painter.run(&mut session, HandCommand::Undo);
        show(&RESTING, &mut session, &mut painter);
        assert_eq!(show(&RESTING, &mut session, &mut painter), 0, "gone after one undo");
    }

    #[test]
    fn the_painting_hand_opens_a_menu_and_saves_without_painting() {
        let Ok(gpu) = Headless::for_tests() else { return };
        let (device, queue) = (&gpu.device, &gpu.queue);
        let renderer = Renderer::new(device, queue, wgpu::TextureFormat::Rgba8UnormSrgb);
        let mut session = Session::new_project("t", primitives::sphere(1.0, 48, 24), "builtin:sphere", None, 512).unwrap();
        let (sender, commands) = channel();
        let send = move |batch: Vec<HandCommand>| batch.into_iter().for_each(|command| sender.send(command).unwrap());
        let mut scene = Scene::new(renderer, None, device, "en", Box::new(send));
        scene.brush.look = Some(Painter::default().brush_look(&session));
        scene.apply(device, queue, SentScene::default().update(&mut session).unwrap());

        let left = Hand { aim_position: FRONT + Vec3::X * 0.1, ..Hand::default() };
        let mut press = |target: Option<Target>, trigger: f32| {
            let tip = target.map_or(FRONT, |target| scene.menu.place_of(target, VrSettings::default()).unwrap());
            let wearer = Wearer { hands: [Some(left), Some(Hand { tip, trigger, ..Hand::default() })], ..RESTING };
            scene.render(device, queue, &wearer, true);
            commands.try_iter().collect::<Vec<HandCommand>>()
        };
        press(None, 0.0);

        let files = Some(Target::Button(Menu::Files));
        let save = Some(Target::Row(MenuItem::Save));
        assert_eq!(press(files, 1.0), [], "opens the menu");
        assert_eq!(press(files, 0.0), []);
        assert_eq!(press(save, 0.0), [], "a touch alone does nothing");
        assert_eq!(press(save, 1.0), [HandCommand::Window(WindowCommand::Save)]);
        assert_eq!(press(None, 1.0), [], "the same pull does not paint");
        press(None, 0.0);
        assert!(matches!(press(None, 1.0)[..], [HandCommand::Paint { .. }]), "the next one does");
    }
}
