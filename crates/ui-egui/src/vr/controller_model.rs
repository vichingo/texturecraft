use std::path::{Path, PathBuf};

use serde_json::Value;
use texturecraft_engine::formats::mesh_import::import_mesh_bytes;
use texturecraft_engine::geom::glam::Mat4;
use texturecraft_render::{Renderer, prop_image, wgpu};
use texturecraft_xr::Hand;

use super::figure::Figure;
use super::part_motion::PartMotion;
use super::thumbstick::Thumbstick;

/// The folders in PICO's SteamVR driver with the PICO 4 Ultra controllers, the left one first
const MODELS: [&str; 2] = ["pico_4s_leftcontroller", "pico_4s_rightcontroller"];

/// The picture on the controllers, next to the parts
const IMAGE: &str = "PICO4S_Controller_Albedo.png";

/// The real controller of one hand, loaded from the driver on this PC
pub(super) struct ControllerModel {
    parts: Vec<Part>,
}

struct Part {
    /// Its number in the renderer
    prop: usize,
    motion: Option<PartMotion>,
}

impl ControllerModel {
    /// Load the left and the right PICO controller
    pub(super) fn load_both(renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<[ControllerModel; 2], String> {
        let models = driver_folders()?
            .into_iter()
            .map(|driver| driver.join("resources/rendermodels"))
            .find(|models| MODELS.iter().all(|model| models.join(model).is_dir()))
            .ok_or("no SteamVR driver here has the PICO 4 Ultra controllers")?;

        let mut load = |controller| ControllerModel::load(&models, controller, renderer, device, queue);
        Ok([load(0)?, load(1)?])
    }

    /// Load the controller with this number in [`MODELS`] from the folder with all `models`
    fn load(models: &Path, controller: usize, renderer: &mut Renderer, device: &wgpu::Device, queue: &wgpu::Queue) -> Result<ControllerModel, String> {
        let name = MODELS[controller];
        let folder = models.join(name);
        let thumbstick = Thumbstick::of(controller);
        let image = image::load_from_memory(&read(&folder.join(IMAGE))?).map_err(|error| error.to_string())?.to_rgba8();
        let image = prop_image(device, queue, image.dimensions(), &image);

        let description = read_json(&folder.join(format!("{name}.json")))?;
        let components = description["components"].as_object().ok_or("the controller's description has no parts")?;
        let mut parts = Vec::new();
        for component in components.values() {
            let Some(file) = component["filename"].as_str() else { continue };
            let mesh = import_mesh_bytes(file, &read(&folder.join(file))?).map_err(|error| format!("{file}: {error}"))?.mesh;
            parts.push(Part { prop: renderer.add_prop(device, &mesh, &image), motion: PartMotion::read(component, thumbstick) });
        }
        Ok(ControllerModel { parts })
    }

    /// Show the controller where `hand` holds it, seen from the model `figure`, or hide it
    pub(super) fn place(&self, renderer: &mut Renderer, queue: &wgpu::Queue, hand: Option<&Hand>, figure: &Figure) {
        for part in &self.parts {
            let placement = hand.map(|hand| {
                let controller = Mat4::from_rotation_translation(hand.aim_rotation, hand.aim_position);
                let pressed = part.motion.map_or(Mat4::IDENTITY, |motion| motion.placement(hand));
                figure.model_from_room() * controller * pressed
            });
            renderer.place_prop(queue, part.prop, placement);
        }
    }
}

/// The drivers that other programs added to SteamVR
fn driver_folders() -> Result<Vec<PathBuf>, String> {
    let settings = std::env::var_os("LOCALAPPDATA").ok_or("Windows names no folder for app settings")?;
    let paths = read_json(&Path::new(&settings).join("openvr/openvrpaths.vrpath"))?;
    Ok(paths["external_drivers"].as_array().into_iter().flatten().filter_map(Value::as_str).map(PathBuf::from).collect())
}

fn read(path: &Path) -> Result<Vec<u8>, String> {
    std::fs::read(path).map_err(|error| format!("{}: {error}", path.display()))
}

fn read_json(path: &Path) -> Result<Value, String> {
    serde_json::from_slice(&read(path)?).map_err(|error| format!("{}: {error}", path.display()))
}
