use std::sync::Arc;

use rayon::prelude::*;
use texturecraft_engine::Session;
use texturecraft_engine::compose::{DisplayKind, ImageRes, all_tiles, tile_bytes};
use texturecraft_engine::core::AoMixing;
use texturecraft_engine::geom::Mesh;
use texturecraft_render::gpu_composite::CompositeProgram;
use texturecraft_render::renderer::ViewportHeight;
use texturecraft_render::{DEFAULT_BACKGROUND, Shade};

/// The view mode that shows the materials
const MATERIAL_VIEW: u32 = 0;
/// The view mode that shows one extra map, which the headset does not get
const EXTRA_MAP_VIEW: u32 = 2;

/// Size in pixels and material index of a texture set
type SetLayout = ((u32, u32), usize);

/// What changed in the project since the update before
#[derive(Default)]
pub(super) struct SceneUpdate {
    pub(super) mesh: Option<SceneMesh>,
    pub(super) sets: Option<SceneSets>,
    pub(super) environment: Option<Environment>,
    /// New contents by texture set
    pub(super) materials: Vec<(usize, SetMaterial)>,
    pub(super) look: Option<Look>,
}

pub(super) struct SceneMesh {
    pub(super) mesh: Arc<Mesh>,
    pub(super) id: u64,
}

pub(super) struct SceneSets {
    pub(super) layouts: Vec<SetLayout>,
    pub(super) material_count: usize,
}

#[derive(Clone)]
pub(super) struct Environment {
    pub(super) name: String,
    pub(super) image: Option<Arc<ImageRes>>,
}

/// The finished maps of a texture set, or the layers the GPU makes them from
pub(super) enum SetMaterial {
    Layers(Box<CompositeProgram>),
    Tiles(Vec<Tile>),
}

pub(super) struct Tile {
    pub(super) kind: DisplayKind,
    pub(super) x: u32,
    pub(super) y: u32,
    pub(super) pixels: Vec<u8>,
}

/// How the materials are shown
#[derive(Clone, PartialEq)]
pub(super) struct Look {
    pub(super) shade: Shade,
    pub(super) heights: Vec<ViewportHeight>,
    pub(super) visible: Vec<bool>,
}

/// What the headset already has of the project
#[derive(Default)]
pub(super) struct SentScene {
    mesh: Option<u64>,
    sets: Vec<SetLayout>,
    environment: Option<Environment>,
    /// Per texture set, the revision of its contents and whether they depend on the environment
    materials: Vec<Option<(u64, bool)>>,
    look: Option<Look>,
}

impl SentScene {
    /// What `session` has that the headset does not
    pub(super) fn update(&mut self, session: &mut Session) -> Option<SceneUpdate> {
        let mut update = SceneUpdate::default();
        if self.mesh != Some(session.mesh_id) {
            self.mesh = Some(session.mesh_id);
            self.sets.clear();
            update.mesh = Some(SceneMesh { mesh: session.mesh.clone(), id: session.mesh_id });
        }

        let layouts: Vec<SetLayout> = session.doc.project.texture_sets.iter().map(|set| (set.size(), set.material)).collect();
        if layouts != self.sets {
            self.sets.clone_from(&layouts);
            self.materials = vec![None; layouts.len()];
            update.sets = Some(SceneSets { layouts, material_count: session.mesh.materials.len().max(1) });
        }

        self.update_environment(session, &mut update);
        for set in 0..self.materials.len() {
            let Some(revision) = session.caches.get(set).map(|cache| cache.material_revision) else { continue };
            if self.materials[set].is_some_and(|(sent, _)| sent == revision) {
                continue;
            }

            let (material, lit) = set_material(session, set);
            self.materials[set] = Some((revision, lit));
            update.materials.push((set, material));
        }

        let look = look(session);
        if self.look.as_ref() != Some(&look) {
            self.look = Some(look.clone());
            update.look = Some(look);
        }

        let changed = update.mesh.is_some() || update.sets.is_some() || update.environment.is_some() || !update.materials.is_empty() || update.look.is_some();
        changed.then_some(update)
    }

    fn update_environment(&mut self, session: &Session, update: &mut SceneUpdate) {
        let display = &session.doc.project.display;
        let image = display.environment_resource().and_then(|name| session.images.get(name)).cloned();
        let same_image = |sent: &Option<Arc<ImageRes>>| sent.as_ref().map(Arc::as_ptr) == image.as_ref().map(Arc::as_ptr);
        let sent = self.environment.as_ref().is_some_and(|sent| sent.name == display.environment && same_image(&sent.image));

        let turned = self.look.as_ref().is_some_and(|look| look.shade.env_rotation_deg != display.env_rotation);
        if !sent || turned {
            // Baked lighting reads the environment
            for material in &mut self.materials {
                *material = material.filter(|(_, lit)| !lit);
            }
        }

        if !sent {
            let environment = Environment { name: display.environment.clone(), image };
            self.environment = Some(environment.clone());
            update.environment = Some(environment);
        }
    }
}

/// The contents of texture set `set`, and whether they depend on the environment
fn set_material(session: &mut Session, set: usize) -> (SetMaterial, bool) {
    if let Some(program) = layers(session, set) {
        let lit = program.environment().is_some();
        return (SetMaterial::Layers(Box::new(program)), lit);
    }

    // The GPU cannot make these maps, so the CPU finishes them
    session.update_for_view_where(f64::INFINITY, || 0.0, Default::default(), |index| index == set);
    let empty = Default::default();
    let baked = session.doc.baked.get(&set).unwrap_or(&empty);
    let ao_mixing = session.doc.project.texture_sets.get(set).map_or(AoMixing::Multiply, |set| set.ao_mixing);
    let tiles = session.caches.get(set).map_or_else(Vec::new, |cache| {
        all_tiles(cache.size.0, cache.size.1)
            .par_iter()
            .flat_map_iter(|&(x, y)| DisplayKind::ALL.into_iter().map(move |kind| (kind, x, y)))
            .map(|(kind, x, y)| Tile { kind, x, y, pixels: tile_bytes(&cache.composite, baked, ao_mixing, kind, x, y) })
            .collect()
    });
    (SetMaterial::Tiles(tiles), false)
}

/// The layers of texture set `set` for the GPU, or `None` when they need the CPU
fn layers(session: &Session, set: usize) -> Option<CompositeProgram> {
    let cache = session.caches.get(set)?;
    let padding = cache.dilation.mixed_coverage();
    if cache.dilation.needs_seam_padding() || (!cache.dilation.fully_covered() && padding.is_none()) {
        return None;
    }

    let project = crate::gpu::view_project(session, false);
    let mut program = CompositeProgram::try_compile_region(&project, &session.doc.pixels, set, None).ok()?;
    if let Some(padding) = padding {
        program.set_coverage(padding, texturecraft_engine::session::DISPLAY_PADDING);
    }
    program.set_surface_inputs(&session.mesh, &cache.gbuf, session.doc.baked.get(&set)).ok()?;
    program.set_tile_images(&session.images);
    Some(program)
}

fn look(session: &Session) -> Look {
    let shade = texturecraft_automation::render::shade(session);
    let sets = &session.doc.project.texture_sets;
    Look {
        shade: Shade {
            view_mode: if shade.view_mode == EXTRA_MAP_VIEW { MATERIAL_VIEW } else { shade.view_mode },

            // The head never holds still enough to collect samples, and effects made for a screen would stick to the eyes
            taa: false,
            post_effects: false,
            dof: None,
            sss_blur: None,

            // The light stays with the model, and an even color stands still when the head turns
            env_camera: false,
            env_opacity: 0.0,
            background: DEFAULT_BACKGROUND,
            ..shade
        },
        heights: sets.iter().map(ViewportHeight::from).collect(),
        visible: sets.iter().map(|set| set.visible).collect(),
    }
}
