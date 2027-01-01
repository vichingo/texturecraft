use std::time::{Duration, Instant};

use openxr::{
    CompositionLayerProjection, CompositionLayerProjectionView, EnvironmentBlendMode, Event, EventDataBuffer, ExtensionSet, Posef, ReferenceSpaceType,
    SessionState, Space, Time, View, ViewConfigurationType, ViewConfigurationView, ViewStateFlags,
};
use texturecraft_render::wgpu;

use crate::connection::{Connection, Inquiry};
use crate::controllers::Controllers;
use crate::eye::symmetric_size;
use crate::find_headset::running_runtime;
use crate::native::{VrGpu, VulkanSession, create_session};
use crate::swapchain::Swapchain;
use crate::{Eye, FrameTimes, Wearer};

const VIEWS: ViewConfigurationType = ViewConfigurationType::PRIMARY_STEREO;

/// Formats the pictures can have, the preferred one first, with their Vulkan numbers
const FORMATS: [(wgpu::TextureFormat, u32); 2] = [
    (wgpu::TextureFormat::Rgba8UnormSrgb, ash::vk::Format::R8G8B8A8_SRGB.as_raw() as u32),
    (wgpu::TextureFormat::Bgra8UnormSrgb, ash::vk::Format::B8G8R8A8_SRGB.as_raw() as u32),
];

/// What one [`VrSession::step`] did
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VrStep {
    /// The headset is not showing TextureCraft now
    Waiting,
    Drawn,
    /// The user or the VR software ended the session
    Ended,
}

/// A running VR session with a GPU device of its own. All its work happens on the thread that calls
/// it, and no other thread may use [`VrSession::queue`].
pub struct VrSession {
    // Fields drop in this order: everything of the runtime goes before the GPU device it uses
    eyes: Option<[Swapchain; 2]>,
    controllers: Controllers,
    room: Space,
    xr: VulkanSession,
    connection: Connection,
    gpu: VrGpu,
    format: (wgpu::TextureFormat, u32),
    blend: EnvironmentBlendMode,
    lenses: [ViewConfigurationView; 2],
    running: bool,
    last_shown: Option<Time>,
    times: FrameTimes,
}

impl VrSession {
    /// Start showing TextureCraft in the headset
    pub fn start() -> Result<VrSession, String> {
        let manifest = running_runtime().map_err(|status| format!("no VR headset is ready ({status:?})"))?;
        let mut extensions = ExtensionSet::default();
        extensions.khr_vulkan_enable = true;
        let connection = match Connection::open(&manifest, &extensions)? {
            Inquiry::Connected(connection) => connection,
            Inquiry::NoHeadset => return Err("no VR headset is connected".into()),
        };
        let gpu = VrGpu::open(&connection.instance, connection.system)?;
        let xr = create_session(&connection.instance, connection.system, &gpu)?;

        let offered = xr.session.enumerate_swapchain_formats().map_err(|error| error.to_string())?;
        let format = FORMATS.into_iter().find(|(_, number)| offered.contains(&(*number as _))).ok_or("the headset takes none of the picture formats")?;

        let blend_modes = connection.instance.enumerate_environment_blend_modes(connection.system, VIEWS).map_err(|error| error.to_string())?;
        let blend = blend_modes.first().copied().ok_or("the headset offers no way to show a picture")?;

        let lenses = connection.instance.enumerate_view_configuration_views(connection.system, VIEWS).map_err(|error| error.to_string())?;
        let lenses = <[ViewConfigurationView; 2]>::try_from(lenses).map_err(|_| "the headset does not have two eyes")?;
        let room = xr.session.create_reference_space(ReferenceSpaceType::LOCAL, Posef::IDENTITY).map_err(|error| error.to_string())?;

        let controllers = Controllers::attach(&connection.instance, connection.system, &xr.session)?;

        Ok(VrSession {
            eyes: None,
            controllers,
            room,
            xr,
            connection,
            gpu,
            format,
            blend,
            lenses,
            running: false,
            last_shown: None,
            times: FrameTimes::default(),
        })
    }

    pub fn device(&self) -> &wgpu::Device {
        &self.gpu.device
    }

    pub fn queue(&self) -> &wgpu::Queue {
        &self.gpu.queue
    }

    /// The format of the pictures [`VrSession::step`] asks for
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format.0
    }

    /// Whether the user holds PICO controllers
    pub fn has_pico_controllers(&self) -> bool {
        self.controllers.is_pico()
    }

    pub fn times(&self) -> FrameTimes {
        self.times
    }

    /// Wait for the headset's next frame and let `draw` submit a picture for each eye. Nothing is
    /// drawn while the headset's position is unknown.
    pub fn step(&mut self, draw: impl FnOnce(&wgpu::Device, &wgpu::Queue, &Wearer, &[wgpu::TextureView; 2])) -> Result<VrStep, String> {
        if !self.follow_state()? {
            return Ok(VrStep::Ended);
        }
        if !self.running {
            return Ok(VrStep::Waiting);
        }

        let frame = self.xr.waiter.wait().map_err(|error| error.to_string())?;
        self.xr.stream.begin().map_err(|error| error.to_string())?;
        let started = Instant::now();
        let shown_at = frame.predicted_display_time;

        let located = if frame.should_render { self.locate(shown_at)? } else { None };
        let Some(views) = located else {
            self.last_shown = None;
            self.xr.stream.end(shown_at, self.blend, &[]).map_err(|error| error.to_string())?;
            return Ok(VrStep::Waiting);
        };

        let eyes = self.draw_eyes(&views, shown_at, draw)?;
        let Some([left, right]) = &self.eyes else { return Ok(VrStep::Waiting) };
        let layer_view = |eye: &Eye, swapchain| CompositionLayerProjectionView::new().pose(eye.pose()).fov(eye.field_of_view()).sub_image(swapchain);
        let layer_views = [layer_view(&eyes[0], left.sub_image()), layer_view(&eyes[1], right.sub_image())];
        let layer = CompositionLayerProjection::new().space(&self.room).views(&layer_views);
        self.xr.stream.end(shown_at, self.blend, &[&layer]).map_err(|error| error.to_string())?;

        let since_last = self.last_shown.map(|last| nanoseconds(shown_at.as_nanos() - last.as_nanos()));
        self.times.add(since_last, nanoseconds(frame.predicted_display_period.as_nanos()), started.elapsed());
        self.last_shown = Some(shown_at);
        Ok(VrStep::Drawn)
    }

    /// Handle what the VR software reported; false once the session is over
    fn follow_state(&mut self) -> Result<bool, String> {
        let mut storage = EventDataBuffer::new();
        while let Some(event) = self.connection.instance.poll_event(&mut storage).map_err(|error| error.to_string())? {
            match event {
                Event::SessionStateChanged(change) => match change.state() {
                    SessionState::READY => {
                        self.xr.session.begin(VIEWS).map_err(|error| error.to_string())?;
                        self.running = true;
                    }
                    SessionState::STOPPING => {
                        self.running = false;
                        self.last_shown = None;
                        self.xr.session.end().map_err(|error| error.to_string())?;
                    }
                    SessionState::EXITING | SessionState::LOSS_PENDING => return Ok(false),
                    _ => {}
                },
                Event::InstanceLossPending(_) => return Ok(false),
                _ => {}
            }
        }
        Ok(true)
    }

    /// Where the eyes are at `time`, or `None` while the headset does not know
    fn locate(&self, time: Time) -> Result<Option<[View; 2]>, String> {
        let (known, views) = self.xr.session.locate_views(VIEWS, time, &self.room).map_err(|error| error.to_string())?;
        if !known.contains(ViewStateFlags::ORIENTATION_VALID | ViewStateFlags::POSITION_VALID) {
            return Ok(None);
        }

        <[View; 2]>::try_from(views).map(Some).map_err(|_| "the headset does not have two eyes".to_string())
    }

    fn draw_eyes(
        &mut self,
        views: &[View; 2],
        shown_at: Time,
        draw: impl FnOnce(&wgpu::Device, &wgpu::Queue, &Wearer, &[wgpu::TextureView; 2]),
    ) -> Result<[Eye; 2], String> {
        // The lenses are only known once the headset runs
        let swapchains = match &mut self.eyes {
            Some(swapchains) => swapchains,
            empty => {
                let create = |index: usize| {
                    let lens = &self.lenses[index];
                    let size = symmetric_size(
                        views[index].fov,
                        [lens.recommended_image_rect_width, lens.recommended_image_rect_height],
                        [lens.max_image_rect_width, lens.max_image_rect_height],
                    );
                    Swapchain::new(&self.xr.session, &self.gpu.device, size, self.format)
                };
                empty.insert([create(0)?, create(1)?])
            }
        };

        let eyes = [0, 1].map(|index| Eye::new(views[index].pose, views[index].fov, swapchains[index].size()));
        let [left, right] = swapchains;
        let pictures = [left.acquire()?, right.acquire()?];

        // As late as possible, so the hands are where the user feels them
        let hands = self.controllers.locate(&self.xr.session, &self.room, shown_at)?;
        draw(&self.gpu.device, &self.gpu.queue, &Wearer { eyes, hands }, &pictures);

        left.release()?;
        right.release()?;
        Ok(eyes)
    }
}

impl Drop for VrSession {
    fn drop(&mut self) {
        // The GPU must be done with the pictures before the runtime takes them away
        if let Err(error) = self.gpu.device.poll(wgpu::PollType::wait_indefinitely()) {
            log::warn!("could not wait for the VR device: {error}");
        }
    }
}

fn nanoseconds(time: i64) -> Duration {
    Duration::from_nanos(time.max(0) as u64)
}
