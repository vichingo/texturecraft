use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use rayon::prelude::*;
use texturecraft_engine::Session;
use texturecraft_engine::compose::{DisplayKind, ImageRes, PixelStore, StackKey, all_tiles, stack_reads_neighbours, tile_bytes};
use texturecraft_engine::core::{AoMixing, Project};
use texturecraft_engine::geom::{Bvh, Mesh};
use texturecraft_engine::session::DISPLAY_PADDING;
use texturecraft_engine::texel::TILE;
use texturecraft_render::gpu_composite::{CompositeProgram, CompositeRegion};
use texturecraft_render::renderer::ViewportHeight;
use texturecraft_render::{DEFAULT_BACKGROUND, Shade};

/// The view mode that shows the materials
const MATERIAL_VIEW: u32 = 0;
/// The view mode that shows one extra map, which the headset does not get
const EXTRA_MAP_VIEW: u32 = 2;

/// Size in pixels and material index of a texture set
type SetLayout = ((u32, u32), usize);

/// Places of tiles in a texture set
type Tiles = BTreeSet<(u32, u32)>;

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
    /// Finds the surface near the brush
    pub(super) bvh: Arc<Bvh>,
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

/// The finished maps of a texture set, or the layers the GPU makes them or a region of them from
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
    /// What was sent of each texture set
    materials: Vec<Option<SentMaterial>>,
    /// The stroke under way
    stroke: Option<u64>,
    /// The tiles by texture set that show a stroke which is not part of the document yet
    live: BTreeMap<usize, Tiles>,
    look: Option<Look>,
}

struct SentMaterial {
    revision: u64,
    /// Whether the contents depend on the environment
    lit: bool,
    /// The layers, to find the tiles that change next; `None` when only a whole update will do
    key: Option<StackKey>,
}

impl SentScene {
    /// What `session` has that the headset does not
    pub(super) fn update(&mut self, session: &mut Session) -> Option<SceneUpdate> {
        let mut update = SceneUpdate::default();
        if self.mesh != Some(session.mesh_id) {
            self.mesh = Some(session.mesh_id);
            self.sets.clear();
            update.mesh = Some(SceneMesh { mesh: session.mesh.clone(), bvh: session.bvh.clone(), id: session.mesh_id });
        }

        let layouts: Vec<SetLayout> = session.doc.project.texture_sets.iter().map(|set| (set.size(), set.material)).collect();
        if layouts != self.sets {
            self.sets.clone_from(&layouts);
            self.materials = layouts.iter().map(|_| None).collect();
            self.live.clear();
            update.sets = Some(SceneSets { layouts, material_count: session.mesh.materials.len().max(1) });
        }

        self.update_environment(session, &mut update);
        let stroke = session.take_second_display_tiles();
        let stroke_id = stroke.as_ref().map(|(id, _)| *id);
        let ended = if self.stroke == stroke_id { BTreeMap::new() } else { std::mem::take(&mut self.live) };
        self.stroke = stroke_id;
        for set in 0..self.materials.len() {
            let redrawn = self.update_material(session, set, ended.get(&set), &mut update);
            if let Some((_, painted)) = &stroke {
                self.update_stroke(session, set, painted, redrawn, &mut update);
            }
        }

        let look = look(session);
        if self.look.as_ref() != Some(&look) {
            self.look = Some(look.clone());
            update.look = Some(look);
        }

        let changed = update.mesh.is_some() || update.sets.is_some() || update.environment.is_some() || !update.materials.is_empty() || update.look.is_some();
        changed.then_some(update)
    }

    /// Send what changed in the document for texture set `set`, and the tiles of a stroke that `ended`.
    /// Returns whether it sent something.
    fn update_material(&mut self, session: &mut Session, set: usize, ended: Option<&Tiles>, update: &mut SceneUpdate) -> bool {
        let Some(revision) = session.caches.get(set).map(|cache| cache.material_revision) else { return false };
        let sent = self.materials[set].take_if(|sent| sent.revision != revision || ended.is_some());
        if sent.is_none() && self.materials[set].is_some() {
            return false;
        }

        let key = stack_key(session, set);
        let changed = sent.as_ref().and_then(|sent| sent.key.as_ref()).zip(key.as_ref()).and_then(|(before, now)| before.changed_tiles(now));
        let tiles = changed.map(|mut tiles| {
            tiles.extend(ended.into_iter().flatten());
            tiles
        });
        if let Some(sent) = &sent
            && tiles.as_ref().is_some_and(Tiles::is_empty)
        {
            self.materials[set] = Some(SentMaterial { revision, lit: sent.lit, key });
            return false;
        }

        let project = crate::gpu::view_project(session, false);
        let (material, lit, key) = match layers(session, &project, &session.doc.pixels, set, tiles.as_ref()) {
            Some(program) => {
                let lit = program.environment().is_some();
                (SetMaterial::Layers(Box::new(program)), lit, key)
            }

            // The GPU cannot make these maps, so the CPU finishes them
            None => {
                drop(project);
                (SetMaterial::Tiles(finished_tiles(session, set)), false, None)
            }
        };
        self.materials[set] = Some(SentMaterial { revision, lit, key });
        update.materials.push((set, material));
        true
    }

    /// Send the tiles `painted` by the stroke under way, or all its tiles when the document was `redrawn`.
    /// Layers that need the CPU show the stroke when it ends.
    fn update_stroke(&mut self, session: &Session, set: usize, painted: &Tiles, redrawn: bool, update: &mut SceneUpdate) {
        let tiles = if redrawn { session.active_stroke_tiles() } else { Some(painted) };
        let Some(tiles) = tiles.filter(|tiles| !tiles.is_empty() && session.pending_display_stroke(set).is_some()) else { return };

        // Filters can read the stroke beyond the tiles that change now
        let project = crate::gpu::view_project(session, false);
        let reads_anchor = project
            .texture_sets
            .get(set)
            .is_some_and(|set| project.render_tree(&set.stack).iter().any(|layer| project.layers.get(layer).is_some_and(|layer| layer.reads_anchor())));
        let bounds = if reads_anchor || stack_reads_neighbours(&project, set) {
            None
        } else {
            CompositeRegion::from_tiles(tiles.iter().copied()).map(|region| region.expanded(TILE).bounds())
        };

        let Some(pixels) = session.display_stroke_pixels(set, bounds) else { return };
        if let Some(program) = layers(session, &project, &pixels, set, Some(tiles)) {
            self.live.entry(set).or_default().extend(tiles);
            update.materials.push((set, SetMaterial::Layers(Box::new(program))));
        }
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
                material.take_if(|sent| sent.lit);
            }
        }

        if !sent {
            let environment = Environment { name: display.environment.clone(), image };
            self.environment = Some(environment.clone());
            update.environment = Some(environment);
        }
    }
}

/// What the picture of texture set `set` is made of
fn stack_key(session: &Session, set: usize) -> Option<StackKey> {
    let project: Cow<'_, Project> = crate::gpu::view_project(session, false);
    let stack = &project.texture_sets.get(set)?.stack;
    let none = Default::default();
    StackKey::new(&project, &session.doc.pixels, session.doc.baked.get(&set).unwrap_or(&none), &session.images, set, stack)
}

/// All maps of texture set `set`, finished by the CPU
fn finished_tiles(session: &mut Session, set: usize) -> Vec<Tile> {
    session.update_for_view_where(f64::INFINITY, || 0.0, Default::default(), |index| index == set);
    let none = Default::default();
    let baked = session.doc.baked.get(&set).unwrap_or(&none);
    let ao_mixing = session.doc.project.texture_sets.get(set).map_or(AoMixing::Multiply, |set| set.ao_mixing);
    session.caches.get(set).map_or_else(Vec::new, |cache| {
        all_tiles(cache.size.0, cache.size.1)
            .par_iter()
            .flat_map_iter(|&(x, y)| DisplayKind::ALL.into_iter().map(move |kind| (kind, x, y)))
            .map(|(kind, x, y)| Tile { kind, x, y, pixels: tile_bytes(&cache.composite, baked, ao_mixing, kind, x, y) })
            .collect()
    })
}

/// The layers of texture set `set` with the paint in `pixels` for the GPU, only for `tiles` if given, or
/// `None` when they need the CPU
fn layers(session: &Session, project: &Project, pixels: &PixelStore, set: usize, tiles: Option<&Tiles>) -> Option<CompositeProgram> {
    let cache = session.caches.get(set)?;
    let padding = cache.dilation.mixed_coverage();
    if cache.dilation.needs_seam_padding() || (!cache.dilation.fully_covered() && padding.is_none()) {
        return None;
    }

    let margin = if padding.is_some() { DISPLAY_PADDING } else { 0 };
    let region = tiles.and_then(|tiles| CompositeRegion::from_tiles(tiles.iter().copied())).map(|region| region.expanded(margin));
    let mut program = CompositeProgram::try_compile_region(project, pixels, set, region).ok()?;
    if let Some(tiles) = tiles {
        program.separate_dirty_tiles(tiles, cache.size, 0, margin);
    }
    if let Some(padding) = padding {
        program.set_coverage(padding, DISPLAY_PADDING);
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

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use texturecraft_engine::execute;
    use texturecraft_engine::geom::glam::Vec3;
    use texturecraft_engine::geom::primitives;

    use super::*;

    const REACH: f32 = 0.2;
    const NOTHING: [bool; 0] = [];

    /// For each material that the headset still lacks, whether it is only a region of the texture set
    fn sent_regions(sent: &mut SentScene, session: &mut Session) -> Vec<bool> {
        let update = sent.update(session).unwrap_or_default();
        update.materials.iter().map(|(_, material)| matches!(material, SetMaterial::Layers(program) if program.region().is_some())).collect()
    }

    fn dab(session: &mut Session) {
        assert!(session.begin_surface_stroke(Vec3::Z, REACH, 1.0).unwrap());
    }

    #[test]
    fn a_stroke_and_its_undo_send_only_the_painted_region() {
        let mut session = Session::new_project("t", primitives::sphere(1.0, 48, 24), "builtin:sphere", None, 1024).unwrap();
        execute(&mut session, "tool.brush", &json!({"size": 6})).unwrap();

        // The first stroke can add its layer
        dab(&mut session);
        session.end_stroke().unwrap();

        let mut sent = SentScene::default();
        assert_eq!(sent_regions(&mut sent, &mut session), [false], "the whole project first");
        assert_eq!(sent_regions(&mut sent, &mut session), NOTHING, "nothing changed");

        dab(&mut session);
        assert_eq!(sent_regions(&mut sent, &mut session), [true], "while painting");
        assert_eq!(sent_regions(&mut sent, &mut session), NOTHING, "a hand that holds still");
        assert!(session.continue_surface_stroke(Vec3::new(0.3, 0.0, 0.95), REACH, 1.0));
        assert_eq!(sent_regions(&mut sent, &mut session), [true], "further along");
        session.end_stroke().unwrap();
        assert_eq!(sent_regions(&mut sent, &mut session), [true], "finished");

        for command in ["edit.undo", "edit.redo"] {
            execute(&mut session, command, &Value::Null).unwrap();
            assert_eq!(sent_regions(&mut sent, &mut session), [true], "{command}");
        }

        dab(&mut session);
        assert_eq!(sent_regions(&mut sent, &mut session), [true]);
        session.cancel_stroke();
        assert_eq!(sent_regions(&mut sent, &mut session), [true], "cancelled paint goes away");
        assert_eq!(sent_regions(&mut sent, &mut session), NOTHING);
    }
}
