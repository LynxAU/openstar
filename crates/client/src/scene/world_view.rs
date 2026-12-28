//! The world the player is in, as [`Scene`] draws it: the terrain tiles and
//! props [`crate::world::Streamer`] delivers, and the skies over them
//! (`scene/skies.rs`). While a world is shown the PreGame backdrops are not drawn.
//!
//! Terrain blends each cell's four `WorldLayer` textures by the cell's blend
//! map and tints them by its colour map (`scene.wgsl` terrain path,
//! docs/WORLD_LOADING.md).

use std::borrow::Cow;
use std::collections::HashSet;
use std::hash::{BuildHasherDefault, Hasher};

use glam::Vec4Swizzles;

use super::*;
use openstar_lua::openstar_rules::spell_visual::BonePriorities;
use openstar_vfs::sky::blend::blend;
use openstar_vfs::sky::clouds::{CloudLight, RAMP_COLOURS};
use openstar_vfs::sky::fog::{Gradient, SkyFog};
use crate::costume::Piece;
use crate::lights::{ModelLights, PosedLights};
use crate::rooms::{Numbers, Rooms, SectorFile};
use openstar_lua::openstar_rules::cinematic::pass;
use crate::shadow::{ShadowFit, ShadowSettings};
use super::skies::{CloudBlock, Skies};
use crate::structure::{self, Building, BuildingRef};
use crate::world::{DecodedTextures, LoadedBuilding, LoadedModel, LoadedTile, TileId, WorldDef};
use super::builder::{Job, Made, MadeModel, Order};

#[path = "evict.rs"]
pub(super) mod evict;

/// Near plane in the world. **PROVISIONAL**: not traced.
pub(crate) const WORLD_NEAR: f32 = 0.25;
// The far plane in the world is past the far land's end (`lod.farFogDistance`, `WorldView::far`). **PROVISIONAL**:
// the client's own is not traced.

/// Item matrices set 3 holds in the world (terrain tiles, props, sky models).
/// Items past it are drawn with an identity matrix's lighting.
const WORLD_ITEM_CAPACITY: usize = 16384;
/// The size of the pool of set 3 alone, which has more samplers than the other sets the pools are laid out for.
const LIGHTING_POOL_SETS: u32 = 4;

/// Terrain's vertex colour: neutral (the shader doubles RGB, so 128 is 1.0).
const TERRAIN_COLOUR: [u8; 4] = [128, 128, 128, 255];

/// Where a unit at `position` that faces `yaw` is, turned about its own side by the first of `lean`, its head back for a
/// positive one, round the point the second is above its feet (`FUN_1405b5070`, `0x1405b7612` on).
pub fn leaning(position: Vec3, yaw: f32, (by, about): (f32, f32)) -> Mat4 {
    let turn = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(by);
    Mat4::from_rotation_translation(turn, position + Vec3::Y * about) * Mat4::from_translation(Vec3::NEG_Y * about)
}

/// A terrain mesh's vertices as its vertex buffer holds them, built on the streamer's thread ([`terrain_vertices`]).
pub struct TerrainVertices(pub(super) Vec<GpuVertex>);

/// Lay out `terrain`'s vertices for the scene's vertex buffer.
pub fn terrain_vertices(terrain: &world::TerrainMesh) -> TerrainVertices {
    TerrainVertices(
        terrain
            .vertices
            .iter()
            .map(|v| GpuVertex {
                position: v.position,
                normal: v.normal,
                uv: v.uv,
                bone_indices: [0; 4],
                bone_weights: [1.0, 0.0, 0.0, 0.0],
                colour: TERRAIN_COLOUR,
                blend_weights: [255; 4],
                // World X/Z: the layers tile by world distance.
                uv1: [v.position[0], v.position[2]],
                tangent: [0.0; 3],
                bitangent: [0.0; 3],
            })
            .collect(),
    )
}

/// The world's GPU state.
pub(super) struct WorldView {
    pub(super) def: WorldDef,
    /// The pool of the sky's lighting set. The meshes have their own.
    pool: vk::DescriptorPool,
    /// `lod.viewDistance`: nothing further from the point the camera looks at is drawn but the far land.
    pub(super) view_distance: f32,
    /// `world.propScreenHeightPercentMin` ([`crate::graphics::prop_opacity`]).
    pub(super) prop_height_min: f32,
    /// `lod.farFogDistance`: where that ends.
    pub(super) far_distance: f32,
    /// Where the camera looks at.
    pub(super) focus: Vec3,
    /// The land past the view distance, by tile (`scene/fog.rs`).
    pub(super) far_land: HashMap<TileId, super::fog::FarLand>,
    /// The skies' fog at the time of day ([`WorldView::relight`]).
    fog: SkyFog,
    /// The bands of the skies' dome then.
    gradient: Gradient,
    /// The skies' colour correction, `None` if none of them has one, and the skies it was made of with their shares.
    color_lut: Option<Arc<ColorLut>>,
    lut_parts: Vec<(u32, f32)>,
    /// `OPENSTAR_NO_FOG`: drawn without it, nor the far land, to compare captures.
    no_fog: bool,
    /// The air's fog does not reach the eye then (`scene/water_pass.rs`).
    pub(super) eye_under_water: bool,
    pub(super) shadows: ShadowSettings,
    terrain: HashMap<TileId, Mesh>,
    /// Each terrain tile's world-space bounding sphere, for culling.
    terrain_bounds: HashMap<TileId, (Vec3, f32)>,
    /// The loaded land a cell at a time, for the horizon (`horizon.rs`), by tile.
    land_cells: HashMap<TileId, Vec<LandCell>>,
    /// Ground layer textures by `WorldLayer` id, kept for the world's life.
    ground: HashMap<u32, GroundTexture>,
    /// Uploaded prop models by `.area` path (`None`: missing or failed).
    models: HashMap<Arc<str>, Option<usize>>,
    /// Each uploaded model's triangles, by the same key, for picking units.
    model_shapes: HashMap<String, std::sync::Arc<PickShape>>,
    meshes: Vec<PropMesh>,
    /// The textures of `meshes`, each uploaded once and kept, like them, for the world's life.
    /// The builder's thread fills it too.
    textures: Arc<Locked<TextureCache>>,
    /// What is being made, to be taken once it is ([`Scene::world_take_made`]).
    making: HashSet<(Ordered, Arc<str>)>,
    /// Placed props by their map-wide unique id.
    props: HashMap<u32, WorldProp>,
    /// The paths of `props`, for as long as the world is there: a tile places thousands of props with some hundred models.
    paths: HashSet<Arc<str>>,
    /// The ids of the props and buildings that are near enough to be there, all of them while `None`.
    near: Option<Arc<HashSet<u32>>>,
    /// What the near ones are drawn with, until either changes ([`evict`]).
    near_uses: Option<evict::NearUses>,
    /// Placed buildings, likewise, and what each kind of them is made of, by [`BuildingRef::key`].
    placed_buildings: HashMap<u32, WorldBuilding>,
    buildings: HashMap<String, Arc<Building>>,
    /// The placement each skinned mesh's billboard bones face from (see
    /// [`WorldView::update`]); `None` after props or models change.
    placements: Option<HashMap<usize, Mat4>>,
    /// What is placed: made with `placements`, so that a frame does not look each prop's model up by its path.
    places: Places,
    /// There is more to be placed, and since when, once a frame has seen it ([`MORE_PLACES_MS`]).
    more_places: Option<Option<f32>>,
    /// The models that carry lights, and each one's place there by its key in `models`. A model that is nothing but
    /// lights has no mesh.
    lamps: Vec<Lamp>,
    lamp_of: HashMap<Arc<str>, usize>,
    /// The sectors read, by the key of their models.
    sectors: HashMap<String, SectorFile>,
    /// The light of the rooms' skies at a time of day, by sky ([`WorldView::room_light`]).
    room_lights: Locked<HashMap<u32, (u32, ModelLighting)>>,
    /// The lights of the spell effects playing.
    effect_lights: Vec<LightBlock>,
    pub(super) skies: Skies,
    /// The time of day the skies were last sampled at, in seconds from midnight ([`Scene::world_set_time_of_day`]).
    pub(super) sky_time: u32,
    /// How the clouds are lit then.
    pub(super) cloud_light: CloudLight,
    pub(super) light: ModelLighting,
    lighting: Mutex<SceneLighting>,
    pub(super) camera: CameraPose,
    /// Where the player's character stands: its model-to-world transform.
    player: Option<Mat4>,
    /// Left out of the picture: the camera is at its eyes.
    player_hidden: bool,
    /// The passes a cinematic has turned off ([`pass`]).
    pub(super) passes_off: u32,
    /// The unit it hangs from and the `ModelAttachment` it hangs at ([`Scene::hang_world_player`]).
    player_hangs: Option<(u32, u16)>,
    /// The colour added to the player's figure ([`crate::highlight`]).
    player_added: Vec3,
    /// The unit the player's own figure stands for, as of the last [`Scene::set_unit_glows`].
    player_unit: Option<u32>,
    /// The colour it is multiplied by ([`UnitDraw::tint`]).
    player_tint: Vec3,
    /// How see-through it is, 1 for not ([`crate::stealth`]).
    player_opacity: f32,
    /// The other units drawn ([`crate::entities`]), replaced every tick.
    units: Vec<UnitDraw>,
    /// The guids of the map's props that units stand for and are drawn as, which the map itself then does not draw.
    bound: HashSet<u64>,
    /// The humanoid units' costumed figures by appearance key: every unit with
    /// the same appearance shares one figure's meshes.
    characters: HashMap<Arc<str>, Character>,
    /// The figures asked for again with other atlases, how high the picture is, in pixels, and whether the device's memory
    /// is short enough for far figures to have small ones.
    remaking: HashSet<Arc<str>>,
    height: f32,
    tight: bool,
    /// What animates the creature models, by the same key as `models`: each unit plays its own sequences.
    creatures: HashMap<Arc<str>, Animator>,
    /// The render states and glow colours of the creature models that have any, by the same key: each unit's are at the
    /// time of its own sequences.
    creature_states: HashMap<Arc<str>, crate::particles::MeshStates>,
    /// The props' models' render states, by their index in `meshes`, with the sequence they play, and what the states make of the submeshes this frame, nothing where that is what the materials say.
    prop_states: HashMap<usize, PropStates>,
    /// The cameras inside the creature models that have any, by the same key.
    cameras: HashMap<Arc<str>, Vec<openstar_vfs::m3::Camera>>,
    /// The item models the creature units hold, by held key ([`crate::entities::held_key`]): every unit of a
    /// display holding the same items shares one set's meshes.
    held: HashMap<Arc<str>, HeldSet>,
    /// Each unit's own pose of its figure or creature model, by unit id.
    poses: HashMap<u32, UnitPose>,
    /// The scene time of the last update, and the (unit, model event)s the units' sequences came to since.
    updated_ms: f32,
    /// The last frame's aspect ratio, for [`update`](Self::update) to tell which units are in view.
    aspect: SharedF32,
    /// The models (by index in `meshes`) the last frame drew, and how many times each was posed, up to
    /// [`FIRST_POSES`]: a model no frame draws is not animated.
    model_seen: Locked<Vec<bool>>,
    /// The lamps whose lights the last frame gathered: one no frame lights is not played, once it has been.
    lamp_seen: Locked<Vec<bool>>,
    /// How often each lamp has been played, up to [`FIRST_POSES`].
    lamp_played: Vec<u8>,
    model_posed: Vec<u8>,
    events: Vec<(u32, ModelCue)>,
    /// Poses of units gone, freed once no frame in flight can still read them: frames left, pose.
    retired: Vec<(usize, UnitPose)>,
    /// The spell effect models' own meshes, by model path: their index in `meshes` (`None`: failed).
    effect_models: HashMap<Arc<str>, Option<usize>>,
    /// The effects' glows on the units they hang on ([`Scene::set_unit_glows`]).
    unit_glows: Vec<UnitGlow>,
    /// Each playing effect's pose of its model's mesh, by play id ([`EffectMeshDraw::id`]).
    effect_poses: HashMap<u64, EffectPose>,
    /// Poses of effects gone, freed once no frame in flight can still read them: frames left, pose.
    retired_effects: Vec<(usize, EffectPose)>,
    /// Terrain and sky meshes replaced or gone, freed once no frame in flight can still draw them: frames left,
    /// mesh. Counted down by [`WorldView::free_retired_meshes`] each frame, so dropping a tile or changing the sky
    /// never waits for the GPU.
    pub(super) retired_meshes: Vec<(usize, Mesh)>,
    /// Ground textures gone, likewise.
    retired_images: Vec<(usize, GpuImage)>,
    /// The ground layers each loaded tile is drawn with.
    tile_layers: HashMap<TileId, Vec<u32>>,
    /// When what the world keeps was last in use, and what it is still to say it let go of (`scene/evict.rs`).
    keeping: evict::Keeping,
    /// The models, figures and held sets made without some of what they need for want of memory, or not at all.
    missed: Vec<Arc<str>>,
    /// `ModelSequenceTransition.tbl`, for the units' moves between sequences.
    transitions: HashMap<(u16, u16), u16>,
    /// `ModelBonePriority.tbl`, once read.
    bones: Option<BonePriorities>,
}

/// A model's triangles in bind pose, for the cursor's ray (`play::WorldSession::unit_under_cursor`).
pub struct PickShape {
    pub min: Vec3,
    pub max: Vec3,
    positions: Vec<Vec3>,
    indices: Vec<u32>,
    /// The box round each [`PICK_GROUP`] triangles in turn: a ray that misses it misses them. Without them the cursor's
    /// ray was tried on every triangle of every model whose box it went through, 2 ms a frame in a town.
    groups: Vec<(Vec3, Vec3)>,
}

/// How many triangles of a [`PickShape`] share a box.
const PICK_GROUP: usize = 32;

/// Where `o + d·t` (t in 0..=1) enters the box from `min` to `max`, `None` if it does not (slab test).
pub fn box_entry(min: Vec3, max: Vec3, o: Vec3, d: Vec3) -> Option<f32> {
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for k in 0..3 {
        if d[k].abs() < 1e-9 {
            if o[k] < min[k] || o[k] > max[k] {
                return None;
            }
            continue;
        }
        let (a, b) = ((min[k] - o[k]) / d[k], (max[k] - o[k]) / d[k]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

impl PickShape {
    pub(super) fn new(model: &Model) -> PickShape {
        let positions: Vec<Vec3> = model.vertices.iter().map(|v| Vec3::from_array(v.position)).collect();
        PickShape::of(positions, model.indices.clone())
    }

    fn of(positions: Vec<Vec3>, indices: Vec<u32>) -> PickShape {
        let min = positions.iter().copied().reduce(Vec3::min).unwrap_or(Vec3::ZERO);
        let max = positions.iter().copied().reduce(Vec3::max).unwrap_or(Vec3::ZERO);
        let round = |group: &[u32]| {
            let corners = group.iter().filter_map(|&i| positions.get(i as usize));
            corners.fold((Vec3::MAX, Vec3::MIN), |(low, high), &p| (low.min(p), high.max(p)))
        };
        let groups = indices.chunks(PICK_GROUP * 3).map(round).collect();
        PickShape { min, max, positions, indices, groups }
    }

    /// Where `o + d·t` (t in 0..=1) enters the shape's box: no triangle is crossed before it.
    pub fn entry(&self, o: Vec3, d: Vec3) -> Option<f32> {
        box_entry(self.min, self.max, o, d)
    }

    /// The nearest `t` at which `o + d·t` (t in 0..=1) crosses a triangle.
    pub fn hit(&self, o: Vec3, d: Vec3) -> Option<f32> {
        self.entry(o, d)?;
        let mut best: Option<f32> = None;
        for (group, &(min, max)) in self.indices.chunks(PICK_GROUP * 3).zip(&self.groups) {
            // Nothing in a box the ray enters past the nearest crossing so far is nearer.
            if box_entry(min, max, o, d).is_some_and(|t| best.is_none_or(|b| t < b)) {
                let t = triangle_hit(&self.positions, group, o, d);
                best = t.filter(|&t| best.is_none_or(|b| t < b)).or(best);
            }
        }
        best
    }
}

/// The nearest `t` at which `o + d·t` (t in 0..=1) crosses one of the triangles of `positions` that `indices` name.
pub(super) fn triangle_hit(positions: &[Vec3], indices: &[u32], o: Vec3, d: Vec3) -> Option<f32> {
    let mut best: Option<f32> = None;
    for tri in indices.as_chunks::<3>().0 {
        let p = |i: u32| positions.get(i as usize).copied();
        let (Some(a), Some(b), Some(c)) = (p(tri[0]), p(tri[1]), p(tri[2])) else { continue };
        // Möller–Trumbore, both faces.
        let (e1, e2) = (b - a, c - a);
        let h = d.cross(e2);
        let det = e1.dot(h);
        if det.abs() < 1e-12 {
            continue;
        }
        let s = o - a;
        let u = s.dot(h) / det;
        if !(0.0..=1.0).contains(&u) {
            continue;
        }
        let q = s.cross(e1);
        let v = d.dot(q) / det;
        if v < 0.0 || u + v > 1.0 {
            continue;
        }
        let t = e2.dot(q) / det;
        if (0.0..=1.0).contains(&t) && best.is_none_or(|bt| t < bt) {
            best = Some(t);
        }
    }
    best
}

/// A unit to draw: its model or figure key (in `models` or `characters`),
/// model-to-world transform, and the sequences its figure plays, the first it
/// carries (each followed by its `FallBackID`s).
#[derive(Debug, Clone, PartialEq)]
pub struct UnitDraw {
    pub unit: u32,
    pub key: Arc<str>,
    pub world: Mat4,
    pub sequences: Vec<u16>,
    /// The bone priority class of `sequences` (`locomotion_class` of the motion's own).
    pub legs_class: u32,
    /// How fast (m/s) it goes ahead of its body, for its size: its legs keep step with it.
    pub going: f32,
    /// A one-shot to play before them, the first the model carries (empty: none), and whether it plays again
    /// over the loop already playing (a double jump's start).
    pub one_shot: Vec<u16>,
    pub replay: bool,
    /// The blend (ms) the target fades in over, instead of its own.
    pub blend_ms: Option<f32>,
    /// A dead unit's death, the first the model carries: it plays instead and its last frame stays. Empty: alive.
    pub death: Vec<u16>,
    /// The key of the item models a creature holds ([`crate::entities::held_key`]), `None` for none.
    pub held: Option<Arc<str>>,
    /// What decides whether its weapon is drawn.
    pub weapon: WeaponUse,
    /// How it shows the turn of its body, which `world` has.
    pub turn: TurnPose,
    /// The colour added to its model and what it holds ([`crate::highlight`]).
    pub added: Vec3,
    /// The colour its model and what it holds are multiplied by: what the effects on it do to it
    /// ([`crate::spell_fx::SpellEffects::overlay`]).
    pub tint: Vec3,
    /// The opacity its model and what it holds are drawn with ([`crate::stealth`]).
    pub opacity: f32,
    /// The colour of the outline a drop's model carries: a shell around it that shows its far side alone. Such a model is
    /// culled; `None` for any other.
    pub outline: Option<[f32; 3]>,
    /// Whether it is in the picture. One that is not plays on all the same.
    pub shown: bool,
    /// A cinematic's actor: its sequences can take it far from where it stands, so it is always posed and never culled.
    pub acts: bool,
    /// The unit it hangs on and the attachment point it hangs from, which places it instead of `world`.
    pub attached: Option<(u32, u16)>,
    /// It rides that unit: it keeps the size it has in `world`, whatever that one's.
    pub rides: bool,
    /// The guid of the map's prop it stands for ([`crate::entities::Entities::bind_props`]).
    pub prop: Option<u64>,
}

/// The glow a playing effect gives the unit it hangs on (`spec/rules/spell-animation.md` §5.2).
#[derive(Debug, Clone)]
pub struct UnitGlow {
    pub unit: u32,
    /// The effect's [`EffectMeshDraw::id`]; it is drawn this frame too.
    pub effect: u64,
    /// Its model's skins as they show on the unit ([`crate::particles::FxModel::holder_skin_values`]).
    pub skins: Vec<crate::particles::SkinValue>,
}

/// A spell effect model's own mesh to draw this frame ([`crate::spell_fx`]), posed by its play.
pub struct EffectMeshDraw {
    /// Which play it is, the same each frame it lasts; with [`EffectMeshDraw::ON_SCREEN`] it is drawn over the world.
    pub id: u64,
    /// The model's path, the key its mesh is uploaded under once.
    pub path: Arc<str>,
    pub fx: Arc<crate::particles::FxModel>,
    /// Where the model stands.
    pub world: Mat4,
    /// Its bones' skinning matrices, blended across its playing sequences as its particles' bones are.
    pub skin: Vec<Mat4>,
    /// What each submesh is drawn with from its render state, `None` for one not drawn
    /// ([`crate::particles::FxModel::submesh_states`]).
    pub states: Vec<Option<crate::particles::EffectSubmesh>>,
    /// Its model's skins ([`crate::particles::FxModel::skin_values`]).
    pub skins: Vec<crate::particles::SkinValue>,
    /// Its lights, in the world ([`crate::particles::FxModel::lights`]).
    pub lights: Vec<LightBlock>,
    /// The colour of the outline its model carries, as [`UnitDraw::outline`].
    pub outline: Option<[f32; 3]>,
}

impl EffectMeshDraw {
    /// The bit of the `id` of a model that lies on the screen, before everything in the world.
    pub const ON_SCREEN: u64 = 1 << 60;
}

/// One playing effect's pose of its model's mesh: a skin buffer of its own, and where it stands.
struct EffectPose {
    /// The mesh's index in `WorldView::meshes`.
    mesh: usize,
    pool: vk::DescriptorPool,
    skin: SkinCopy,
    world: Mat4,
    matrices: Vec<Mat4>,
    states: Vec<Option<crate::particles::EffectSubmesh>>,
    skins: Vec<crate::particles::SkinValue>,
    outline: Option<[f32; 3]>,
}

impl EffectPose {
    fn destroy(mut self, device: &ash::Device, allocator: &Arc<Mutex<Allocator>>) {
        free_buffer(device, allocator, &mut self.skin.buffer);
        unsafe { device.destroy_descriptor_pool(self.pool, None) };
    }
}

/// The item models a creature model holds (`crate::costume::held_pieces`), shared by every unit of its display that
/// holds the same items: each unit poses them from its own body.
pub(super) struct HeldSet {
    /// The pieces, each held at a point of the creature's model.
    pub(super) attachments: Vec<Attachment>,
    /// Their attachment points by `ItemSlot`, side and `ModelAttachment` id: the creature's bone that holds the item
    /// and the point's offset from it ([`held_points`]).
    pub(super) points: HashMap<(u16, u8, u16), Hold>,
    /// Their points' render states, keyed as [`HeldSet::points`] are ([`HeldState`]).
    pub(super) states: HashMap<(u16, u8, u16), HeldState>,
    /// The models' own paths and geoset keys.
    pub(super) objects: ItemObjects,
    /// The pool their sets come from, freed with them.
    pub(super) pool: vk::DescriptorPool,
}

/// A kind of thing the builder makes for the world (`scene/builder.rs`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Ordered {
    Model,
    Figure,
    Held,
}

/// A skin buffer of a unit's own, and its set 1.
pub(super) struct SkinCopy {
    pub buffer: GpuBuffer,
    pub set: vk::DescriptorSet,
    pub stride: u32,
}

impl SkinCopy {
    pub fn binding(&self) -> SkinBinding {
        (self.set, self.stride)
    }
}

/// One unit's pose of a shared figure or creature model: what the animator plays for it, and the skin buffers the
/// body and its pieces are drawn with for it.
struct UnitPose {
    key: Arc<str>,
    /// When its animation was last stepped (ms), from where the next step hears its events.
    stepped_ms: Option<f32>,
    /// How many of the frames in flight have its pose in their copy of the skin, up to all of them.
    written: u8,
    /// Where the unit stands, for a creature's billboard bones.
    world: Mat4,
    /// [`UnitDraw::acts`].
    acts: bool,
    pool: vk::DescriptorPool,
    body: Option<SkinCopy>,
    pieces: Vec<Option<SkinCopy>>,
    state: AnimState,
    sequences: Vec<u16>,
    blend_ms: Option<f32>,
    /// A one-shot asked for and not played yet, and whether it replays.
    one_shot: Option<(Vec<u16>, bool)>,
    death: Vec<u16>,
    /// Whether it was dead when last posed; `None` before the first time (`unit + 0x134c`).
    was_dead: Option<bool>,
    /// The body's skinning matrices last posed, for its attachment points.
    skin: Vec<Mat4>,
    /// The held set ([`HeldSet`]) a creature's `pieces` pose, `None` for none.
    held: Option<Arc<str>>,
    /// The scene time, ms, the unit took the item models it holds (its held set, or its figure's items), from which
    /// they play their sequence ([`HeldState::state`]): each unit's own, though the models are shared.
    held_since_ms: f32,
    /// What decides whether its weapon is drawn, as last told.
    weapon: WeaponUse,
    /// How it shows the turn of its body, as last told.
    turn: TurnPose,
}

/// When `e`'s event falls in its unit's animation, ms (see [`Scene::event_delay_ms`]).
fn event_ms(w: &WorldView, character: Option<&Character>, e: &EventDelay, seed: u16, player: Option<u32>) -> Option<f32> {
    let anim = if Some(e.unit) == player {
        character?.animator.as_ref()?
    } else {
        let key = &w.poses.get(&e.unit)?.key;
        w.characters.get(key).and_then(|c| c.animator.as_ref()).or_else(|| w.creatures.get(key))?
    };
    anim.event_time(&e.sequences, e.event, seed)
}

/// `Default_Stand`, the idle the world's costumed figures loop.
const SEQ_STAND: u16 = 150;
/// A costumed figure's culling sphere: centred this far above its feet, with
/// this radius, both in model units. **PROVISIONAL**: a fixed bound, not the
/// model's own.
const FIGURE_CENTRE_Y: f32 = 1.0;
const FIGURE_RADIUS: f32 = 2.0;
/// How much wider than its culling sphere a unit is still posed, so that what hangs on it (effect models, held
/// items) and its first frame back in view are right.
const POSE_MARGIN: f32 = 2.0;
/// How far off, in its own radii, a unit gets a new pose every frame, and how far one at [`POSE_MID_MS`]; past that
/// one at [`POSE_FAR_MS`] ([`pose_every`]).
const POSE_NEAR: f32 = 15.0;
const POSE_MID: f32 = 40.0;
/// How long a unit at a middling distance, a far one and one out of view go on one pose or one step of their
/// animation (ms): 30, 15 and 10 times a second.
const POSE_MID_MS: f32 = 33.0;
const POSE_FAR_MS: f32 = 66.0;
const STEP_UNSEEN_MS: f32 = 100.0;

/// How long a unit of `radius` (m, its culling sphere's) goes on one pose at `distance` (m) from the eye, ms; 0 for
/// a new one every frame.
///
/// A deviation, for the frame rate: in a town the poses of the units in view were the main thread's largest single
/// piece of work, 55 µs a figure, and most of those units are a few pixels high. One that is far keeps the pose it
/// has for a thirtieth or a fifteenth of a second, whatever the frame rate; its animation is stepped with its pose,
/// and anything that acts (a cast, an emote, a death) is posed every frame wherever it is.
/// `OPENSTAR_POSE_EVERY_FRAME=1` poses all of them every frame, to compare.
fn pose_every(radius: f32, distance: f32) -> f32 {
    static ALWAYS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if *ALWAYS.get_or_init(|| std::env::var_os("OPENSTAR_POSE_EVERY_FRAME").is_some()) {
        return 0.0;
    }
    match distance / radius.max(1e-3) {
        d if d <= POSE_NEAR => 0.0,
        d if d <= POSE_MID => POSE_MID_MS,
        _ => POSE_FAR_MS,
    }
}

/// How many frames a newly loaded model is posed whether or not it is drawn, so that each frame in flight's copy
/// of its skin buffer holds a pose before it first shows.
const FIRST_POSES: u8 = 4;

/// A pose of figure `key` for one unit, played by `anim`, with skin buffers of `body` bones and of each of `pieces`'
/// (`None`: not skinned).
fn new_pose(
    device: &ash::Device,
    allocator: &Arc<Mutex<Allocator>>,
    layout: vk::DescriptorSetLayout,
    key: &Arc<str>,
    anim: &Animator,
    body: Option<usize>,
    pieces: &[Option<usize>],
) -> Result<UnitPose> {
    let pool = create_descriptor_pool(device, 1 + pieces.len() as u32)?;
    let mut pose = UnitPose {
        key: key.clone(),
        world: Mat4::IDENTITY,
        acts: false,
        pool,
        body: None,
        pieces: Vec::new(),
        state: anim.state(),
        sequences: Vec::new(),
        blend_ms: None,
        one_shot: None,
        death: Vec::new(),
        was_dead: None,
        skin: Vec::new(),
        stepped_ms: None,
        written: 0,
        held: None,
        held_since_ms: 0.0,
        weapon: WeaponUse::default(),
        turn: TurnPose::default(),
    };
    let copy = |count: usize| -> Result<SkinCopy> {
        let (buffer, set, stride) = make_skin_set(device, allocator, pool, layout, &vec![Mat4::IDENTITY; count])?;
        Ok(SkinCopy { buffer, set, stride })
    };
    let made = (|| -> Result<()> {
        pose.body = body.map(&copy).transpose()?;
        for piece in pieces {
            pose.pieces.push(piece.map(&copy).transpose()?);
        }
        Ok(())
    })();
    match made {
        Ok(()) => Ok(pose),
        Err(e) => {
            destroy_pose(device, allocator, pose);
            Err(e)
        }
    }
}

/// Free a unit's pose: its skin buffers and their pool.
fn destroy_pose(device: &ash::Device, allocator: &Arc<Mutex<Allocator>>, mut pose: UnitPose) {
    for copy in pose.body.iter_mut().chain(pose.pieces.iter_mut().flatten()) {
        free_buffer(device, allocator, &mut copy.buffer);
    }
    unsafe { device.destroy_descriptor_pool(pose.pool, None) };
}

/// A ground layer's colour and normal map on the GPU (`None`: missing, drawn white or level) and
/// how they lie.
struct GroundTexture {
    maps: [Option<GpuImage>; 2],
    surface: world::LayerSurface,
}

/// A prop placed by one or more loaded tiles (a prop spanning tiles is
/// listed in each, under the same unique id).
struct WorldProp {
    /// [`openstar_vfs::area::Prop::guid`].
    guid: u32,
    /// Its model's path, one string for all that have it ([`WorldView::paths`]).
    path: Arc<str>,
    world: Mat4,
    /// How much of the sun the map's baked shadows leave it, and whether it casts a shadow of its own.
    sunlight: f32,
    casts: bool,
    /// [`openstar_vfs::area::Prop::colour`].
    colour: Vec4,
    tiles: Vec<TileId>,
}

/// A building placed by one or more loaded tiles ([`crate::structure`]), with a [`WorldProp`]'s fields.
struct WorldBuilding {
    /// [`openstar_vfs::area::Prop::guid`].
    guid: u32,
    /// [`BuildingRef::key`].
    key: String,
    world: Mat4,
    sunlight: f32,
    casts: bool,
    /// [`openstar_vfs::area::Prop::colour`].
    colour: Vec4,
    tiles: Vec<TileId>,
}

/// A prop or a building's part whose model is loaded: the model's index and the [`WorldProp`]'s fields.
#[derive(Clone, Copy)]
struct ListedProp {
    mesh: usize,
    world: Mat4,
    /// How much of the sun reaches it past the baked shadows, then its tint.
    light: Vec4,
    casts: bool,
    /// The sphere around it.
    centre: Vec3,
    radius: f32,
    /// What of it is culled: the back of its faces, which shows nothing unless the material is two-sided (flag `0x4`,
    /// `m3::Material::is_two_sided`). The city's large models are open shells with a smaller hull inside for the
    /// camera (`spec/rules/camera.md` §7), so the camera gets behind their walls, and must see through them from there.
    cull: vk::CullModeFlags,
    /// The room it is in ([`Places::rooms`]).
    room: Option<usize>,
    /// It is a structure's sector, not a prop.
    sector: bool,
}

/// A model that carries lights.
struct Lamp {
    lights: ModelLights,
    player: PropAnimator,
    /// Its lights as they shine now on its placements, and how far from the model's origin they reach.
    posed: PosedLights,
    reach: f32,
}

impl Lamp {
    fn of(model: &Model, mask: impl Fn(&str) -> Option<MaskPlace>) -> Option<Lamp> {
        let lights = ModelLights::of(model, mask)?;
        let play = PropPlay::of(model).unwrap_or_default();
        Some(Lamp { lights, player: PropAnimator::playing(model, play), posed: Default::default(), reach: 0.0 })
    }

    /// Its lights at scene time `elapsed_ms`, at second `hour` of the day.
    fn play(&mut self, elapsed_ms: f32, hour: u32) {
        self.player.play.advance(elapsed_ms, hour);
        self.posed = self.lights.pose_layers(&self.player.play.layers(elapsed_ms), &self.player.pose(elapsed_ms));
        let spheres = self.posed.at(Mat4::IDENTITY, Vec4::ONE).filter_map(|l| l.bounds());
        self.reach = spheres.map(|(centre, radius)| centre.length() + radius).fold(0.0, f32::max);
    }
}

type PropStates = (crate::particles::MeshStates, PropPlay, Vec<Option<crate::particles::EffectSubmesh>>);

/// What the loaded tiles place, by what of it is loaded.
#[derive(Default)]
struct Places {
    /// Every prop whose model is, the buildings' parts among them.
    props: Vec<ListedProp>,
    /// Those that carry lights: the model ([`WorldView::lamps`]), its transform, its colour and opacity, and the room it is
    /// in.
    lamps: Vec<(usize, Mat4, Vec4, Option<usize>)>,
    /// The props left to the units that stand for them ([`WorldView::bound`]), by guid: how they are lit, as a
    /// [`ListedProp`]'s `light`, and whether they cast a shadow.
    bound: HashMap<u64, (Vec4, bool)>,
    rooms: Rooms,
    /// Each placed building's rooms among `rooms`, by its sectors.
    rooms_of: HashMap<u32, Vec<Option<usize>>>,
}

/// Some of what is placed, listed: to be added to [`Places`].
#[derive(Default)]
struct Listed {
    props: Vec<ListedProp>,
    lamps: Vec<(usize, Mat4, Vec4, Option<usize>)>,
    bound: Vec<(u64, (Vec4, bool))>,
}

impl Places {
    fn add(&mut self, listed: Listed) {
        self.props.extend(listed.props);
        self.lamps.extend(listed.lamps);
        self.bound.extend(listed.bound);
    }
}

impl WorldView {
    /// List the map's prop `p`, whose model is the mesh and the lamp `found`, among `rooms`.
    fn list_prop(&self, rooms: &Rooms, p: &WorldProp, (mesh, lamp): (Option<usize>, Option<usize>), out: &mut Listed) {
        if p.guid != 0 && self.bound.contains(&u64::from(p.guid)) {
            out.bound.push((p.guid.into(), (p.colour.truncate().extend(p.sunlight).wxyz(), p.casts)));
            return;
        }
        let mut room = None;
        if let Some(i) = mesh {
            let light = p.colour.truncate().extend(p.sunlight).wxyz();
            let mut listed = ListedProp::new(i, &self.meshes[i], p.world, light, p.casts, vk::CullModeFlags::BACK);
            room = rooms.at(listed.centre);
            listed.room = room;
            out.props.push(listed);
        }
        if let Some(lamp) = lamp {
            out.lamps.push((lamp, p.world, p.colour, room.or_else(|| rooms.at(p.world.w_axis.truncate()))));
        }
    }

    /// List the `part` of the placed building `b`, whose rooms are `of`, likewise.
    fn list_part(
        &self,
        rooms: &Rooms,
        of: Option<&Vec<Option<usize>>>,
        b: &WorldBuilding,
        part: &crate::structure::Part,
        (mesh, lamp): (Option<usize>, Option<usize>),
        out: &mut Listed,
    ) {
        // The building's colour is its parts' as well (`FUN_140378cc0`).
        let (world, tint) = (b.world * part.place, part.tint.extend(1.0) * b.colour);
        // A prop goes by its own flags, not the building's, and by how much sun reaches the building
        // (`FUN_140376790`).
        let casts = if part.sector { b.casts } else { part.casts && b.sunlight > 0.0 };
        let light = tint.truncate().extend(b.sunlight).wxyz();
        let guid = u64::from(part.id) << 32 | u64::from(b.guid);
        if part.id != 0 && b.guid != 0 && self.bound.contains(&guid) {
            out.bound.push((guid, (light, casts)));
            return;
        }
        let room = match part.room {
            Some(sector) => of.and_then(|r| r.get(sector).copied().flatten()),
            None => rooms.at(world.w_axis.truncate()),
        };
        if let Some(i) = mesh {
            let listed = ListedProp::new(i, &self.meshes[i], world, light, casts, vk::CullModeFlags::BACK);
            out.props.push(ListedProp { room, sector: part.sector, ..listed });
        }
        if let Some(lamp) = lamp {
            out.lamps.push((lamp, world, tint, room));
        }
    }

    /// The model under `key` came, which is no sector's: list what is placed with it. The rooms stay as they are, so
    /// the rest of the list does too, and it need not be made again, which takes some 6 ms in a town.
    fn placed_model(&mut self, key: &Arc<str>) {
        // The whole list is due: it will have these.
        if self.placements.is_none() {
            return;
        }
        let found = (self.models.get(key).copied().flatten(), self.lamp_of.get(key).copied());
        if found == (None, None) {
            return;
        }
        let mut out = Listed::default();
        let rooms = &self.places.rooms;
        // The props have their paths from one place, so those of this one are known by where its string is.
        if let Some(path) = self.paths.get(&**key).map(|path| path.as_ptr()) {
            for p in self.props.values().filter(|p| p.path.as_ptr() == path) {
                self.list_prop(rooms, p, found, &mut out);
            }
        }
        let kinds: HashSet<&str> = self
            .buildings
            .iter()
            .filter(|(_, building)| building.parts.iter().any(|part| *part.model == **key))
            .map(|(kind, _)| kind.as_str())
            .collect();
        for (id, b) in self.placed_buildings.iter().filter(|(_, b)| kinds.contains(b.key.as_str())) {
            let Some(building) = self.buildings.get(&b.key) else { continue };
            for part in building.parts.iter().filter(|part| *part.model == **key) {
                self.list_part(rooms, self.places.rooms_of.get(id), b, part, found, &mut out);
            }
        }
        if let (Some(mesh), Some(first), Some(placement)) = (found.0, out.props.first(), self.placements.as_mut()) {
            placement.entry(mesh).or_insert(first.world);
        }
        self.places.add(out);
        self.near_uses = None;
    }
}

impl ListedProp {
    fn new(mesh: usize, of: &PropMesh, world: Mat4, light: Vec4, casts: bool, cull: vk::CullModeFlags) -> ListedProp {
        // The largest of its scales: a structure's own props have one for each axis.
        let scale = [world.x_axis, world.y_axis, world.z_axis].map(|a| a.truncate().length()).into_iter().fold(0.0, f32::max);
        let centre = world.transform_point3(of.center);
        ListedProp { mesh, world, light, casts, cull, centre, radius: of.radius * scale, room: None, sector: false }
    }

    /// The [`pass`] that draws it.
    fn pass(&self) -> u32 {
        if self.sector { pass::STRUCTURES } else { pass::PROPS }
    }
}

/// How long the list of what is placed waits for more to come, in milliseconds. In a town it takes some 10 ms to make, and
/// while the player walks or the world loads a model comes nearly every frame.
const MORE_PLACES_MS: f32 = 100.0;

/// For the addresses of strings, which are as good as random but for their low bits.
#[derive(Default)]
struct AddressHasher(u64);

impl Hasher for AddressHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("addresses only")
    }
    fn write_usize(&mut self, address: usize) {
        self.0 = (address as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15).rotate_left(32);
    }
}

/// Every placed prop and part of a building whose model is loaded, every light among them, and every room. `props` is a list to be filled anew.
fn list_places(w: &WorldView, mut props: Vec<ListedProp>) -> Places {
    props.clear();
    let mut places = Places { props, ..Places::default() };
    let part = crate::frame_profile::span("places: rooms");
    // Each building's rooms first, so that a map's own prop standing in one is found there.
    let rooms: HashMap<u32, Vec<Option<usize>>> = w
        .placed_buildings
        .iter()
        .filter_map(|(&id, b)| Some((id, places.rooms.add(w.buildings.get(&b.key)?, b.world, b.colour, &w.sectors))))
        .collect();
    drop(part);
    let _part = crate::frame_profile::span("places: props");
    // The map's props and the buildings' parts a share at a time on several threads: there are tens of thousands, the
    // list is made again as models arrive, and on one thread that held a frame up for 10 to 20 ms in a town.
    enum Placed<'a> {
        Prop(&'a WorldProp),
        Part(u32, &'a WorldBuilding, &'a crate::structure::Part),
    }
    let mut all: Vec<Placed> = w.props.values().map(Placed::Prop).collect();
    for (&id, b) in &w.placed_buildings {
        let Some(building) = w.buildings.get(&b.key) else { continue };
        all.extend(building.parts.iter().map(|part| Placed::Part(id, b, part)));
    }
    let (rooms_of, all_rooms) = (&rooms, &places.rooms);
    let list = |placed: &[Placed], out: &mut Listed| {
        // Each path is looked up once, the next ones by where its string is.
        let mut known: HashMap<usize, (Option<usize>, Option<usize>), BuildHasherDefault<AddressHasher>> = HashMap::default();
        let mut look_up = |path: &Arc<str>| {
            let find = || (w.models.get(path).copied().flatten(), w.lamp_of.get(path).copied());
            *known.entry(path.as_ptr() as usize).or_insert_with(find)
        };
        for placed in placed {
            match *placed {
                Placed::Prop(p) => w.list_prop(all_rooms, p, look_up(&p.path), out),
                Placed::Part(id, b, part) => w.list_part(all_rooms, rooms_of.get(&id), b, part, look_up(&part.model), out),
            }
        }
    };
    let threads = crate::workers::available();
    let size = all.len().div_ceil(threads.max(1)).max(512);
    let mut shares: Vec<(&[Placed], Listed)> = all.chunks(size).map(|c| (c, Listed::default())).collect();
    crate::workers::for_each(&mut shares, threads, |(placed, out)| list(placed, out));
    let listed: Vec<Listed> = shares.into_iter().map(|(_, listed)| listed).collect();
    listed.into_iter().for_each(|listed| places.add(listed));
    places.rooms_of = rooms;
    places
}

/// What the world holds, for the log and the loading screen.
#[derive(Debug, Clone, Copy, Default)]
pub struct WorldStats {
    pub tiles: usize,
    pub props: usize,
    /// Buildings placed.
    pub buildings: usize,
    /// Distinct models uploaded.
    pub models: usize,
}

impl Scene {
    /// Switch from the PreGame backdrops to world `def`, the camera at
    /// `camera`. Replaces any world already shown. The GPU must be idle (see
    /// `GfxContext::world`).
    pub fn enter_world(&mut self, def: WorldDef, camera: CameraPose, fs: &FileSystem) -> Result<()> {
        self.clear_stage();
        self.leave_world();
        let pool = create_descriptor_pool(&self.device, LIGHTING_POOL_SETS)?;
        let tables = LightingTables::load(fs);
        let lighting = SceneLighting::new(
            &self.device, &self.allocator, pool, self.lighting_set_layout, WORLD_ITEM_CAPACITY,
            tables.as_ref(), &self.env_map, &self.shadow_pass, &self.light_masks,
            self.texture_samplers,
        );
        let lighting = match lighting {
            Ok(l) => l,
            Err(e) => {
                unsafe { self.device.destroy_descriptor_pool(pool, None) };
                return Err(e);
            }
        };
        log::info!("scene: entering world {} ({})", def.id, def.asset_path);
        self.world = Some(WorldView {
            def,
            pool,
            view_distance: self.view_distance,
            prop_height_min: self.prop_height_min,
            far_distance: self.far_distance,
            focus: camera.eye,
            far_land: HashMap::new(),
            fog: SkyFog::default(),
            gradient: Gradient::default(),
            no_fog: std::env::var_os("OPENSTAR_NO_FOG").is_some(),
            eye_under_water: false,
            shadows: self.shadow_pass.settings,
            terrain: HashMap::new(),
            terrain_bounds: HashMap::new(),
            land_cells: HashMap::new(),
            ground: HashMap::new(),
            models: HashMap::new(),
            model_shapes: HashMap::new(),
            meshes: Vec::new(),
            textures: Arc::new(Locked::new(TextureCache::new())),
            making: HashSet::new(),
            props: HashMap::new(),
            paths: HashSet::new(),
            near_uses: None,
            near: None,
            placed_buildings: HashMap::new(),
            buildings: HashMap::new(),
            placements: None,
            more_places: None,
            places: Places::default(),
            lamps: Vec::new(),
            lamp_of: HashMap::new(),
            sectors: HashMap::new(),
            room_lights: Locked::new(HashMap::new()),
            effect_lights: Vec::new(),
            color_lut: None,
            lut_parts: Vec::new(),
            skies: Skies::default(),
            cloud_light: CloudLight { sh: [[0.0; 3]; SH_COEFFICIENTS], ramp: [[0.0; 4]; RAMP_COLOURS], opacity: 1.0 },
            sky_time: crate::backdrop::SCENE_TIME_OF_DAY,
            light: ModelLighting {
                sh: [[0.3; 3]; SH_COEFFICIENTS],
                dome_sh: [[0.0; 3]; SH_COEFFICIENTS],
                light_dir: [0.0, 1.0, 0.0],
                light_colour: [0.0; 3],
                sun_colour: [0.0; 3],
                post: PostProcess::NEUTRAL,
            },
            lighting: Mutex::new(lighting),
            camera,
            player: None,
            player_hidden: false,
            passes_off: 0,
            player_hangs: None,
            player_added: Vec3::ZERO,
            player_unit: None,
            player_tint: Vec3::ONE,
            player_opacity: 1.0,
            units: Vec::new(),
            bound: HashSet::new(),
            characters: HashMap::new(),
            remaking: HashSet::new(),
            height: 1080.0,
            tight: false,
            creatures: HashMap::new(),
            creature_states: HashMap::new(),
            prop_states: HashMap::new(),
            cameras: HashMap::new(),
            held: HashMap::new(),
            poses: HashMap::new(),
            updated_ms: 0.0,
            aspect: SharedF32::new(16.0 / 9.0),
            model_seen: Locked::new(Vec::new()),
            lamp_seen: Locked::new(Vec::new()),
            lamp_played: Vec::new(),
            model_posed: Vec::new(),
            events: Vec::new(),
            retired: Vec::new(),
            effect_models: HashMap::new(),
            unit_glows: Vec::new(),
            effect_poses: HashMap::new(),
            retired_effects: Vec::new(),
            retired_meshes: Vec::new(),
            retired_images: Vec::new(),
            tile_layers: HashMap::new(),
            keeping: Default::default(),
            missed: Vec::new(),
            transitions: HashMap::new(),
            bones: None,
        });
        Ok(())
    }

    /// Back to the PreGame backdrops, freeing the world. The GPU must be idle.
    pub fn leave_world(&mut self) {
        let Some(mut w) = self.world.take() else { return };
        // What is being made for it goes too, once the thread is through and what it uploaded has run.
        let left = self.builder.leave();
        if !left.is_empty() {
            let mut made = Vec::new();
            for done in left {
                done.batch.into_iter().for_each(|batch| upload::hand_over(&self.device, batch));
                made.push(done.made);
            }
            upload::wait_idle(&self.device, self.queue);
            made.into_iter().for_each(|made| self.drop_made(made));
        }
        // The shown character is another unit in the next world.
        if let Some(anim) = self.character.as_mut().and_then(|c| c.animator.as_mut()) {
            anim.actions = Default::default();
        }
        self.telegraphs = None;
        self.outline = None;
        self.clutter_pass.leave_world(&self.device, &self.allocator);
        if let Some(pass) = &mut self.water_pass {
            pass.clear();
        }
        let (device, allocator) = (&self.device, &self.allocator);
        let retired = w.retired_meshes.iter_mut().map(|(_, m)| m);
        let far = w.far_land.values_mut().map(|f| &mut f.mesh);
        for mesh in w.terrain.values_mut().chain(retired).chain(far) {
            mesh.destroy(device, allocator);
        }
        w.skies.destroy(device, allocator);
        for pm in &mut w.meshes {
            pm.mesh.destroy(device, allocator);
        }
        for (_, (image, _)) in w.textures.borrow_mut().by_path.drain() {
            destroy_image(device, allocator, Some(image));
        }
        for image in w.ground.drain().flat_map(|(_, g)| g.maps).flatten().chain(w.retired_images.drain(..).map(|(_, i)| i)) {
            destroy_image(device, allocator, Some(image));
        }
        for (_, mut c) in w.characters.drain() {
            destroy_character(device, allocator, &mut c);
        }
        for (_, mut h) in w.held.drain() {
            for att in &mut h.attachments {
                att.mesh.destroy(device, allocator);
            }
            unsafe { device.destroy_descriptor_pool(h.pool, None) };
        }
        for pose in w.poses.into_values().chain(w.retired.into_iter().map(|(_, p)| p)) {
            destroy_pose(device, allocator, pose);
        }
        for pose in w.effect_poses.into_values().chain(w.retired_effects.into_iter().map(|(_, p)| p)) {
            pose.destroy(device, allocator);
        }
        let lighting = w.lighting.get_mut().unwrap();
        for buf in [&mut lighting.buffer, &mut lighting.tables] {
            unsafe { device.destroy_buffer(buf.buffer, None) };
            if let Some(a) = buf.allocation.take() {
                let _ = allocator.lock().unwrap().free(a);
            }
        }
        unsafe { device.destroy_descriptor_pool(w.pool, None) };
        log::info!("scene: left world {}", w.def.id);
    }

    pub fn world_stats(&self) -> WorldStats {
        self.world.as_ref().map_or_else(WorldStats::default, |w| WorldStats {
            tiles: w.terrain.len(),
            props: w.props.len(),
            buildings: w.placed_buildings.len(),
            models: w.meshes.len(),
        })
    }

    /// How much the world keeps of each thing, for the log of the GPU's memory.
    pub fn holdings(&self) -> String {
        let Some(w) = &self.world else { return "no world".into() };
        format!(
            "{} tiles, {} models, {} model textures, {} ground layers, {} figures, {} held sets, {} units ({} posed), {} effects \
             playing",
            w.terrain.len(), w.meshes.len(), w.textures.borrow().by_path.len(), w.ground.len(), w.characters.len(),
            w.held.len(), w.units.len(), w.poses.len(), w.effect_poses.len(),
        )
    }

    /// What the world's sky multiplies the minimap's tiles by ([`minimap_tint`]); white without a world.
    pub fn world_map_tint(&self) -> [f32; 3] {
        self.world.as_ref().map_or([1.0; 3], |w| minimap_tint(&w.light))
    }

    pub fn set_world_camera(&mut self, camera: CameraPose) {
        if let Some(w) = &mut self.world {
            w.camera = camera;
        }
    }

    /// Stand the shown character (see [`Scene::set_character`]) at `position`
    /// facing `yaw` (the game's: 0 faces −z). The model faces +z in its own
    /// space, so it turns by `yaw + π`: checked on screen (offline Everstar
    /// capture), where the camera behind the player sees the character's
    /// back. Not traced in the client.
    ///
    /// `lean` turns it about its own side, its head back for a positive one, round a point that high above its feet: how a
    /// swimmer lies in the water.
    pub fn set_world_player(&mut self, position: Vec3, yaw: f32, lean: (f32, f32)) {
        if let Some(w) = &mut self.world {
            w.player = Some(leaning(position, yaw, lean) * Mat4::from_rotation_y(std::f32::consts::PI));
        }
    }

    /// Hang the shown character from an attachment point (`ModelAttachment`) of a unit, or from nothing. Where that unit is
    /// not drawn or lacks the point, it stands as [`Scene::set_world_player`] says.
    pub fn hang_world_player(&mut self, from: Option<(u32, u16)>) {
        if let Some(w) = &mut self.world {
            w.player_hangs = from;
        }
    }

    /// Move what hangs on a unit to where that now stands, its points as they were last posed: for what is asked of their
    /// own points before the next pose.
    pub fn carry_attached(&mut self) {
        if let Some(w) = &mut self.world {
            w.place_attached();
        }
    }

    /// Whether `unit`'s model has attachment point `id`.
    pub fn unit_has_point(&self, unit: u32, id: u16) -> bool {
        self.unit_attachment(unit, None, id, (0, 0)).is_some()
    }

    /// What decides whether the shown character's weapon is drawn, as it is this frame.
    pub fn set_world_player_weapon(&mut self, weapon: &WeaponUse) {
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        let Some(bones) = self.world.as_ref().and_then(|w| w.bones.as_ref()) else { return };
        if let Some(anim) = self.character.as_mut().and_then(|c| c.animator.as_mut()) {
            anim.tell_weapon(weapon, now_ms, bones);
        }
    }

    /// How the player's figure shows the turn of its body, which its placement has ([`Scene::set_world_player`]).
    pub fn set_world_player_turn(&mut self, turn: &TurnPose) {
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        let bones = self.world.as_ref().and_then(|w| w.bones.as_ref());
        if let Some(anim) = self.character.as_mut().and_then(|c| c.animator.as_mut()) {
            anim.turn(turn, now_ms, bones);
        }
    }

    /// The colour added to the player's figure this frame ([`crate::highlight`]) and the one it is multiplied by
    /// ([`UnitDraw::tint`]).
    pub fn set_world_player_colours(&mut self, added: Vec3, tint: Vec3) {
        if let Some(w) = &mut self.world {
            (w.player_added, w.player_tint) = (added, tint);
        }
    }

    /// The opacity the player's figure is drawn with this frame ([`crate::stealth`]).
    pub fn set_world_player_opacity(&mut self, opacity: f32) {
        if let Some(w) = &mut self.world {
            w.player_opacity = opacity;
        }
    }

    /// Leave the shown character out of the picture, for a camera at its eyes.
    pub fn hide_world_player(&mut self, hidden: bool) {
        if let Some(w) = &mut self.world {
            w.player_hidden = hidden;
        }
    }

    /// Leave out what the passes ([`pass`]) of these bits draw.
    pub fn set_world_passes_off(&mut self, off: u32) {
        if let Some(w) = &mut self.world {
            w.passes_off = off;
        }
    }

    /// The other units to draw this frame (see [`UnitDraw`]). A unit whose
    /// model has not arrived yet is skipped. Each unit gets its own pose of its
    /// figure or creature model, so it plays its own sequences.
    /// `transitions` is `ModelSequenceTransition.tbl` (from, to → transition), read once per world.
    pub fn set_world_units(&mut self, units: Vec<UnitDraw>, transitions: &HashMap<(u16, u16), u16>) {
        let (device, allocator, layout) = (&self.device, &self.allocator, self.skin_set_layout);
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        let Some(w) = &mut self.world else { return };
        if w.transitions.is_empty() && !transitions.is_empty() {
            w.transitions = transitions.clone();
        }
        // Free the poses no frame in flight reads any more.
        for (left, pose) in std::mem::take(&mut w.retired) {
            if left <= 1 {
                destroy_pose(device, allocator, pose);
            } else {
                w.retired.push((left - 1, pose));
            }
        }
        let mut seen = HashSet::new();
        for u in &units {
            seen.insert(u.unit);
            // A creature's pose holds the pieces of its held set once that is uploaded; a new set keeps what the unit
            // was playing.
            let held = u.held.clone().filter(|k| w.held.contains_key(k));
            let (mut carried, mut refigured) = (None, None);
            let changed = |p: &UnitPose| p.key != u.key || (p.held != held && w.creatures.contains_key(&u.key));
            if w.poses.get(&u.unit).is_some_and(changed) {
                let old = w.poses.remove(&u.unit).expect("checked");
                if old.key == u.key {
                    carried = Some((old.state.clone(), old.was_dead, old.skin.clone()));
                } else {
                    // In other gear, its weapon stays drawn or sheathed and it goes on with what it is doing.
                    let body = |key: &Arc<str>| w.characters.get(key)?.animator.as_ref().map(Animator::signature);
                    let same_body = body(&old.key).is_some_and(|b| Some(b) == body(&u.key));
                    let actions = old.state.actions.refigured(same_body, now_ms);
                    refigured = Some((actions, same_body.then(|| (old.state.clone(), old.was_dead))));
                }
                w.retired.push((FRAMES_IN_FLIGHT + 1, old));
            }
            if !w.poses.contains_key(&u.unit) {
                // A figure with no animator stands at bind, as every unit wearing it does.
                let pose = if let Some(c) = w.characters.get(&u.key) {
                    let Some(anim) = &c.animator else { continue };
                    let body = c.mesh.skin_buffer.is_some().then_some(c.body_bones.len());
                    let pieces: Vec<Option<usize>> = c
                        .attachments
                        .iter()
                        .map(|att| att.mesh.skin_buffer.is_some().then_some(att.driver.len()))
                        .collect();
                    new_pose(device, allocator, layout, &u.key, anim, body, &pieces)
                } else if let Some(anim) = w.creatures.get(&u.key) {
                    let attachments = held.as_ref().and_then(|k| w.held.get(k)).map_or(&[][..], |h| &h.attachments);
                    let pieces: Vec<Option<usize>> = attachments
                        .iter()
                        .map(|att| att.mesh.skin_buffer.is_some().then_some(att.driver.len()))
                        .collect();
                    new_pose(device, allocator, layout, &u.key, anim, Some(anim.bones.len()), &pieces).map(|mut p| {
                        p.held = held;
                        if let Some((state, was_dead, skin)) = carried {
                            (p.state, p.was_dead, p.skin) = (state, was_dead, skin);
                        }
                        p
                    })
                } else {
                    continue;
                };
                match pose {
                    Ok(mut pose) => {
                        // A new pose takes its items now: a new unit, a new figure or a new held set.
                        pose.held_since_ms = now_ms;
                        if let Some((actions, going_on)) = refigured {
                            if let Some((state, was_dead)) = going_on {
                                (pose.state, pose.was_dead) = (state, was_dead);
                            }
                            pose.state.actions = actions;
                        }
                        w.poses.insert(u.unit, pose);
                    }
                    Err(e) => {
                        crate::gpu_memory::log_failure("world: pose of unit", &u.unit.to_string(), &e);
                        continue;
                    }
                }
            }
            if let Some(pose) = w.poses.get_mut(&u.unit) {
                // One that hangs on another is placed once that is posed; an actor stays where it was until then.
                if u.attached.is_none() || !u.acts {
                    pose.world = u.world;
                }
                pose.acts = u.acts;
                pose.sequences.clone_from(&u.sequences);
                (pose.state.legs_class, pose.state.going) = (Some(u.legs_class), u.going);
                pose.blend_ms = u.blend_ms;
                pose.weapon = u.weapon;
                pose.turn = u.turn;
                pose.death.clone_from(&u.death);
                if !u.one_shot.is_empty() {
                    pose.one_shot = Some((u.one_shot.clone(), u.replay));
                }
            }
        }
        let gone: Vec<u32> = w.poses.keys().copied().filter(|u| !seen.contains(u)).collect();
        for unit in gone {
            let pose = w.poses.remove(&unit).expect("listed");
            w.retired.push((FRAMES_IN_FLIGHT + 1, pose));
        }
        // A prop goes over from the map to its unit once the unit can be drawn, and back when the unit is gone.
        let ready = |u: &&UnitDraw| matches!(w.models.get(&u.key), Some(Some(_)));
        let bound: HashSet<u64> = units.iter().filter(|u| u.prop.is_some()).filter(ready).filter_map(|u| u.prop).collect();
        if bound != w.bound {
            log::debug!("world: units stand for {} props of the map", bound.len());
            w.bound = bound;
            w.placements = None;
        }
        w.units = units;
    }

    /// Whether `unit` has its model or figure to play sequences on. It is posed from the next frame drawn.
    pub fn unit_there(&self, unit: u32) -> bool {
        self.world.as_ref().is_some_and(|w| w.poses.contains_key(&unit))
    }

    /// Where `unit` is drawn, on what it hangs on too.
    pub fn unit_place(&self, unit: u32) -> Option<Vec3> {
        Some(self.world.as_ref()?.poses.get(&unit)?.world.w_axis.truncate())
    }

    /// When `e`'s event falls in its unit's animation, ms, `player` being the shown character; `None` for a unit not
    /// drawn or an animation without it.
    pub fn event_delay_ms(&self, e: &EventDelay, seed: u16, player: Option<u32>) -> Option<f32> {
        event_ms(self.world.as_ref()?, self.character.as_ref(), e, seed, player)
    }

    /// Whether an action holds `unit` ready to fight, or did until just now (its sheath bits, `FUN_140482370`);
    /// `player` is the shown character.
    pub fn unit_ready(&self, unit: u32, player: Option<u32>) -> bool {
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        if Some(unit) == player {
            return self.character.as_ref().and_then(|c| c.animator.as_ref()).is_some_and(|a| a.actions.ready(now_ms));
        }
        self.world.as_ref().and_then(|w| w.poses.get(&unit)).is_some_and(|p| p.state.actions.ready(now_ms))
    }

    /// What the player's own key that draws and sheathes would ask for (`Weapon::toggled`).
    pub fn weapon_toggle(&self) -> Option<bool> {
        self.character.as_ref()?.animator.as_ref()?.actions.weapon.toggled()
    }

    /// What `unit`'s figure or model says of the turn it holds standing; `player` is the shown character. Whether the
    /// unit is ready or casts is not the scene's to say. A unit not drawn holds none.
    pub fn unit_stance(&self, unit: u32, player: Option<u32>) -> Stance {
        let found = if Some(unit) == player {
            self.character.as_ref().and_then(|c| c.animator.as_ref()).map(|anim| (anim, &anim.actions))
        } else {
            self.world.as_ref().and_then(|w| {
                let pose = w.poses.get(&unit)?;
                let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
                Some((figure.or_else(|| w.creatures.get(&pose.key))?, &pose.state.actions))
            })
        };
        found.map_or(Stance::default(), |(anim, actions)| Stance {
            plays: actions.own_plays,
            shuffles: anim.shuffles,
            strafe_poses: anim.strafe_poses(),
            ..Stance::default()
        })
    }

    /// The middle and the draught of `unit`'s figure or model at size 1 ([`openstar_vfs::m3::Model::middle`]), and whether the
    /// sequence its legs play is one made upright that is laid down to swim (M3 sequence flag 0x10, unit `+0x1384`).
    /// `player` is the shown character. `None` for a unit not drawn.
    pub fn unit_afloat(&self, unit: u32, player: Option<u32>) -> Option<([f32; 2], bool)> {
        let lies = |layers: &[Layer]| layers.last().is_some_and(|l| l.clip.flags & 0x10 != 0);
        if Some(unit) == player {
            let anim = self.character.as_ref()?.animator.as_ref()?;
            return Some((anim.extent, lies(&anim.layers)));
        }
        let w = self.world.as_ref()?;
        let pose = w.poses.get(&unit)?;
        let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
        Some((figure.or_else(|| w.creatures.get(&pose.key))?.extent, lies(&pose.state.layers)))
    }

    /// How high above its feet the camera looks at the shown character at size 1, near then far, in the sequence it
    /// plays now ([`openstar_vfs::m3::FocusHeights`]). `None` each where the model does not say.
    ///
    /// **PROVISIONAL**: the client reads the tracks with the rest of the model's animated values (`FUN_140300dd0` with
    /// flag 4); which of several sequences blended it reads them at was not traced. This takes the one that plays.
    pub fn player_focus(&self) -> [Option<f32>; 2] {
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        let anim = self.character.as_ref().and_then(|c| c.animator.as_ref());
        anim.and_then(|a| Some(a.focus.at(a.layers.last()?.clip.track_time(now_ms)))).unwrap_or_default()
    }

    /// Attachment point `id` (`ModelAttachment`) of `unit`'s figure or model in world space, as last posed; `player`
    /// is the shown character. With an `item` slot (`ItemSlot`) and side, the point of the item model the figure
    /// holds there ([`Animator::point`]). `None` for a unit not drawn or a model without that point.
    pub fn unit_attachment(&self, unit: u32, player: Option<u32>, id: u16, item: (u16, u8)) -> Option<Mat4> {
        let w = self.world.as_ref()?;
        if Some(unit) == player {
            let anim = self.character.as_ref()?.animator.as_ref()?;
            return Some(w.player? * anim.point(&self.character_skin, id, item, anim.actions.weapon.sheathed())?);
        }
        let pose = w.poses.get(&unit)?;
        let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
        if figure.is_none() && item.0 != 0 {
            // A creature's held item.
            let (bone, offset) = w.held.get(pose.held.as_ref()?)?.points.get(&(item.0, item.1, id))?.at([false; 2])?;
            return Some(pose.world * *pose.skin.get(bone)? * offset);
        }
        let anim = figure.or_else(|| w.creatures.get(&pose.key))?;
        Some(pose.world * anim.point(&pose.skin, id, item, pose.state.actions.weapon.sheathed())?)
    }

    /// Camera `id` of `unit`'s model in world space, as last posed, and its field of view, `None` for the game's
    /// (`FUN_1402fc550`): it is placed by its bone's skinning matrix and looks along that one's −Z. `None` for a unit not
    /// drawn or a model without it.
    pub fn unit_camera(&self, unit: u32, id: u16) -> Option<(Mat4, Option<f32>)> {
        let w = self.world.as_ref()?;
        let pose = w.poses.get(&unit)?;
        let camera = w.cameras.get(&pose.key)?.iter().find(|c| c.id == id)?;
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        // The sequence an action plays is over the unit's own.
        let action = pose.state.actions.plays().map(|(clip, ..)| clip).last();
        let clip = action.or_else(|| pose.state.layers.last().map(|l| l.clip))?;
        let fov = camera.fov_at(clip.track_time(now_ms) as u32).filter(|&f| f != 0.0);
        Some((pose.world * *pose.skin.get(camera.bone)?, fov))
    }

    /// The path of the item model `unit`'s figure or model holds in `item` slot and side, and the geoset keys turned on
    /// in it; `player` is the shown character. `None` for a unit not drawn or one that holds none there.
    pub fn unit_item_model(
        &self, unit: u32, player: Option<u32>, item: (u16, u8),
    ) -> Option<(Arc<str>, Arc<[u16]>)> {
        if Some(unit) == player {
            return self.character.as_ref()?.animator.as_ref()?.objects.get(&item).cloned();
        }
        let w = self.world.as_ref()?;
        let pose = w.poses.get(&unit)?;
        let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
        figure.map_or_else(|| w.held.get(pose.held.as_ref()?).map(|h| &h.objects), |a| Some(&a.objects))?.get(&item).cloned()
    }

    /// Where attachment point `id` of `unit` is, as [`unit_attachment`](Self::unit_attachment) says, but turned with
    /// the billboard bone it hangs from for a camera at `eye` with screen-up `up` ([`Billboard`]).
    pub fn unit_attachment_facing(&self, unit: u32, player: Option<u32>, id: u16, eye: Vec3, up: Vec3) -> Option<Vec3> {
        let w = self.world.as_ref()?;
        let (anim, skin, world) = if Some(unit) == player {
            (self.character.as_ref()?.animator.as_ref()?, &self.character_skin, w.player?)
        } else {
            let pose = w.poses.get(&unit)?;
            let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
            (figure.or_else(|| w.creatures.get(&pose.key))?, &pose.skin, pose.world)
        };
        match anim.billboards.get(&id) {
            Some(b) => b.point(skin, world, eye, up),
            None => Some((world * anim.point(skin, id, (0, 0), [true; 2])?).w_axis.truncate()),
        }
    }

    /// The render state of attachment point `id`'s bone on `unit`'s figure or model as it plays now
    /// ([`Animator::point_state`]); `player` is the shown character. With an `item` slot and side, of the item model
    /// held there ([`HeldState`]). `None` for a unit not drawn or a point it lacks.
    pub fn unit_point_state(
        &self,
        unit: u32,
        player: Option<u32>,
        id: u16,
        item: (u16, u8),
    ) -> Option<crate::particles::StateValue> {
        let mut state = self.unit_point_state_of(unit, player, id, item)?;
        // The unit's own opacity (its model's `+0xc8`) is in every state under it: what a spell holds on it fades with it.
        let w = self.world.as_ref()?;
        state.opacity *= match Some(unit) == player {
            true => w.player_opacity,
            false => w.units.iter().find(|u| u.unit == unit).map_or(1.0, |u| u.opacity),
        };
        Some(state)
    }

    fn unit_point_state_of(
        &self,
        unit: u32,
        player: Option<u32>,
        id: u16,
        item: (u16, u8),
    ) -> Option<crate::particles::StateValue> {
        let w = self.world.as_ref()?;
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        let (anim, layers, since_ms, sheathed) = if Some(unit) == player {
            let anim = self.character.as_ref()?.animator.as_ref()?;
            (anim, &anim.layers, None, anim.actions.weapon.sheathed())
        } else {
            let pose = w.poses.get(&unit)?;
            let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
            if figure.is_none() && item.0 != 0 {
                // A creature's held item.
                let anim = w.creatures.get(&pose.key)?;
                let held = w.held.get(pose.held.as_ref()?)?.states.get(&(item.0, item.1, id))?;
                let root = anim.point_state(&pose.state.layers, held.points.drawn, now_ms);
                let root = root.unwrap_or(crate::particles::StateValue::DEFAULT);
                return held.state(root, now_ms, Some(pose.held_since_ms));
            }
            let anim = figure.or_else(|| w.creatures.get(&pose.key))?;
            (anim, &pose.state.layers, Some(pose.held_since_ms), pose.state.actions.weapon.sheathed())
        };
        match item.0 {
            0 => anim.point_state(layers, id, now_ms),
            _ => anim.held_point_state(layers, item, id, now_ms, since_ms, sheathed),
        }
    }

    /// `unit`'s figure's or model's mesh as last posed, for the particle emitters that spawn on it; `player` is the
    /// shown character. A character's is its body's. `None` for a unit not drawn.
    pub fn unit_mesh(&self, unit: u32, player: Option<u32>) -> Option<crate::spell_fx::UnitMesh> {
        let w = self.world.as_ref()?;
        if Some(unit) == player {
            let anim = self.character.as_ref()?.animator.as_ref()?;
            return anim.spawn_mesh(&self.character_skin, w.player?);
        }
        let pose = w.poses.get(&unit)?;
        let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
        let anim = figure.or_else(|| w.creatures.get(&pose.key))?;
        anim.spawn_mesh(&pose.skin, pose.world)
    }

    /// Hand over `ModelBonePriority.tbl` once it is read; until then no unit lies dead.
    pub fn set_world_bones(&mut self, table: &BonePriorities) {
        if let Some(w) = self.world.as_mut().filter(|w| w.bones.is_none()) {
            w.bones = Some(table.clone());
        }
    }

    /// How long after its caster's sequence starts the model event `delay` waits for comes, in ms, 0 when it never does.
    pub fn event_time(&self, delay: &EventDelay, player: Option<u32>, seed: u16) -> f32 {
        self.world.as_ref().map_or(0.0, |w| w.event_time(self.character.as_ref(), player, delay, seed))
    }

    /// The model events and sounds the sequences of the world's units and of `player`, the shown character, came to since
    /// the last call, with the units.
    pub fn take_model_events(&mut self, player: Option<u32>) -> Vec<(u32, ModelCue)> {
        let mut events = self.world.as_mut().map(|w| std::mem::take(&mut w.events)).unwrap_or_default();
        let own = std::mem::take(&mut self.character_events);
        events.extend(player.into_iter().flat_map(|unit| own.iter().map(move |&event| (unit, event))));
        events
    }

    /// Play or end what spells do to the units' poses, `player` being the shown character. A unit not drawn plays
    /// nothing. `table` is `ModelBonePriority.tbl`.
    pub fn play_actions(&mut self, commands: &[ActionCommand], player: Option<u32>, table: &BonePriorities) {
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        let Some(w) = &mut self.world else { return };
        let character = &mut self.character;
        for command in commands {
            let play = match command {
                ActionCommand::Stop { cast } => {
                    for pose in w.poses.values_mut() {
                        pose.state.actions.stop(*cast);
                    }
                    if let Some(anim) = character.as_mut().and_then(|c| c.animator.as_mut()) {
                        anim.actions.stop(*cast);
                    }
                    continue;
                }
                ActionCommand::End { cast } => {
                    for pose in w.poses.values_mut() {
                        pose.state.actions.end_all(*cast);
                    }
                    if let Some(anim) = character.as_mut().and_then(|c| c.animator.as_mut()) {
                        anim.actions.end_all(*cast);
                    }
                    continue;
                }
                ActionCommand::Cut { cast } => {
                    for pose in w.poses.values_mut() {
                        pose.state.actions.cut(*cast, now_ms);
                    }
                    if let Some(anim) = character.as_mut().and_then(|c| c.animator.as_mut()) {
                        anim.actions.cut(*cast, now_ms);
                    }
                    continue;
                }
                ActionCommand::Play(play) => play,
            };
            let event_ms = play.event.as_ref().and_then(|e| event_ms(w, character.as_ref(), e, play.seed, player));
            let event_ms = event_ms.unwrap_or(0.0);
            if Some(play.unit) == player {
                if let Some(anim) = character.as_mut().and_then(|c| c.animator.as_mut()) {
                    anim.start_action(play, event_ms, now_ms, table);
                }
                continue;
            }
            let Some(pose) = w.poses.get_mut(&play.unit) else { continue };
            let figure = w.characters.get_mut(&pose.key).and_then(|c| c.animator.as_mut());
            let Some(anim) = figure.or_else(|| w.creatures.get_mut(&pose.key)) else { continue };
            anim.swap_state(&mut pose.state);
            anim.start_action(play, event_ms, now_ms, table);
            anim.swap_state(&mut pose.state);
        }
    }

    /// Add a streamed tile: its terrain mesh and its props (drawn once their
    /// model arrives, see [`Scene::world_add_model`]).
    pub fn world_add_tile(&mut self, tile: &LoadedTile) {
        self.upload_ground(tile);
        if let Some(w) = &mut self.world {
            w.tile_layers.insert(tile.id, tile.layers.iter().map(|l| l.id).collect());
        }
        self.add_water(tile.id, &tile.area, &tile.water, &tile.water_tables);
        let terrain = if tile.terrain.indices.is_empty() {
            None
        } else {
            match self.build_terrain(tile) {
                Ok(mesh) => Some(mesh),
                Err(e) => {
                    let id = format!("{:02x}{:02x}", tile.id.1, tile.id.0);
                    crate::gpu_memory::log_failure("world: terrain of tile", &id, &e);
                    None
                }
            }
        };
        let Some(w) = &mut self.world else {
            if let Some(mut m) = terrain {
                m.destroy(&self.device, &self.allocator);
            }
            return;
        };
        if let Some(mesh) = terrain {
            w.land_cells.insert(tile.id, land_cells(tile));
            w.terrain_bounds.insert(tile.id, terrain_bounds(tile));
            if let Some(old) = w.terrain.insert(tile.id, mesh) {
                w.retired_meshes.push((FRAMES_IN_FLIGHT + 1, old));
            }
        }
        w.placed_more();
        for prop in tile.area.props.iter().filter(|p| world::is_drawn_prop(p)) {
            let key = world::placed_key(prop);
            let path = match w.paths.get(key.as_str()) {
                Some(path) => path.clone(),
                None => {
                    let path: Arc<str> = key.into();
                    w.paths.insert(path.clone());
                    path
                }
            };
            let placed = w.props.entry(prop.unique_id).or_insert_with(|| WorldProp {
                guid: prop.guid,
                path,
                world: backdrop::prop_transform(prop),
                sunlight: prop.sunlight,
                colour: Vec4::from_array(prop.colour),
                casts: prop.casts_shadow(),
                tiles: Vec::new(),
            });
            if !placed.tiles.contains(&tile.id) {
                placed.tiles.push(tile.id);
            }
        }
        for (prop, building) in tile.area.props.iter().filter_map(|p| Some((p, BuildingRef::of(p)?))) {
            log::debug!("world: {} at {:?}, flags {:#x}", building.key(), prop.position, prop.flags);
            let placed = w.placed_buildings.entry(prop.unique_id).or_insert_with(|| WorldBuilding {
                guid: prop.guid,
                key: building.key(),
                world: structure::place(prop),
                sunlight: prop.sunlight,
                colour: Vec4::from_array(prop.colour),
                casts: prop.casts_shadow(),
                tiles: Vec::new(),
            });
            if !placed.tiles.contains(&tile.id) {
                placed.tiles.push(tile.id);
            }
        }
    }

    /// Which props and buildings are near enough to keep their models for ([`crate::near`]).
    pub fn world_set_near(&mut self, ids: Arc<HashSet<u32>>) {
        if let Some(w) = &mut self.world {
            w.near = Some(ids);
            w.near_uses = None;
        }
    }

    /// Take what a kind of building is made of; its placements are drawn as its models arrive.
    pub fn world_add_building(&mut self, loaded: LoadedBuilding) {
        if let Some(w) = &mut self.world {
            w.buildings.insert(loaded.key, loaded.building);
            w.placed_more();
        }
    }

    /// Drop a tile that went out of range: its terrain, and the props and buildings no
    /// other loaded tile places. Models stay for a while (`scene/evict.rs`).
    pub fn world_remove_tile(&mut self, id: TileId) {
        self.remove_water(id);
        let Some(w) = &mut self.world else { return };
        if let Some(mesh) = w.terrain.remove(&id) {
            w.retired_meshes.push((FRAMES_IN_FLIGHT + 1, mesh));
        }
        w.terrain_bounds.remove(&id);
        w.land_cells.remove(&id);
        w.tile_layers.remove(&id);
        w.placements = None;
        let still_placed = |tiles: &mut Vec<TileId>| {
            tiles.retain(|&t| t != id);
            !tiles.is_empty()
        };
        w.props.retain(|_, p| still_placed(&mut p.tiles));
        w.placed_buildings.retain(|_, b| still_placed(&mut b.tiles));
    }

    /// A unit model's triangles in model space by its key, for picking;
    /// `None` for a figure or a model not uploaded.
    pub fn world_unit_shape(&self, key: &str) -> Option<std::sync::Arc<PickShape>> {
        self.world.as_ref()?.model_shapes.get(key).cloned()
    }

    /// Whether the world holds the texture under `key` ([`world::texture_key`]) uploaded; it keeps it until it leaves.
    pub fn world_has_texture(&self, key: &str) -> bool {
        self.world.as_ref().is_some_and(|w| w.textures.borrow().by_path.contains_key(key))
    }

    /// Have a streamed prop model made into a mesh (its textures were decoded on the streamer's thread): it is drawn
    /// once [`Scene::world_take_made`] has taken it. Gives the model back when the world has it or is having it made.
    pub fn world_add_model(&mut self, loaded: LoadedModel) -> Option<LoadedModel> {
        let Some(w) = &mut self.world else { return Some(loaded) };
        let path: Arc<str> = loaded.path.as_str().into();
        if w.models.contains_key(&path) || !w.making.insert((Ordered::Model, path)) {
            return Some(loaded);
        }
        match loaded.model {
            Some(_) => self.order(Job::Model(Box::new(loaded))),
            // Nothing to make: taken in its turn.
            None => self.builder.push(Made::Model(Box::new(loaded), Box::default())),
        }
        None
    }

    /// Have `job` made with the world's textures.
    fn order(&mut self, job: Job) {
        let Some(w) = &self.world else { return };
        let order = Order { job, sets: self.shared_sets(), cache: w.textures.clone() };
        self.builder.order(order);
    }

    /// Take what has been made since of the models, figures and held items added, for `budget` at most: from the
    /// next frame they are drawn. Returns the models taken, each of which [`Scene::world_add_model`] kept.
    pub fn world_take_made(&mut self, budget: std::time::Duration) -> Vec<LoadedModel> {
        let start = std::time::Instant::now();
        let mut models = Vec::new();
        while let Some(done) = self.builder.next() {
            if let Some(batch) = done.batch {
                upload::hand_over(&self.device, batch);
            }
            let Some(w) = &self.world else {
                // No world is left without what it ordered ([`Scene::leave_world`]).
                upload::wait_idle(&self.device, self.queue);
                self.drop_made(done.made);
                continue;
            };
            w.textures.borrow_mut().sent(&done.sent);
            match done.made {
                Made::Model(loaded, made) => {
                    self.take_made_model(&loaded, *made);
                    models.push(*loaded);
                }
                Made::Figure { key, figure } => self.take_made_figure(key, figure),
                Made::Held { key, set, missed } => self.take_made_held(key, set, missed),
                Made::Left => {}
            }
            if start.elapsed() >= budget {
                break;
            }
        }
        models
    }

    /// Free what was made and is not wanted. The GPU must be idle, with the uploads that fill it run.
    fn drop_made(&mut self, made: Made) {
        let (device, allocator) = (&self.device, &self.allocator);
        match made {
            Made::Model(_, made) => {
                if let Some(mut mesh) = made.mesh {
                    mesh.destroy(device, allocator);
                }
            }
            Made::Figure { figure, .. } => {
                if let Ok(mut c) = figure {
                    destroy_character(device, allocator, &mut c);
                }
            }
            Made::Held { mut set, .. } => {
                for att in &mut set.attachments {
                    att.mesh.destroy(device, allocator);
                }
                unsafe { device.destroy_descriptor_pool(set.pool, None) };
            }
            Made::Left => {}
        }
    }

    /// Take a streamed model with the mesh made of it.
    fn take_made_model(&mut self, loaded: &LoadedModel, made: MadeModel) {
        let Some(w) = &mut self.world else { return };
        let key: Arc<str> = loaded.path.as_str().into();
        w.making.remove(&(Ordered::Model, key.clone()));
        if loaded.sector {
            w.sectors.insert(loaded.path.clone(), SectorFile { walls: loaded.solid.clone(), sky: loaded.sky, zone: loaded.zone });
            w.placed_more();
        }
        self.light_masks.add(&loaded.masks);
        let mask = |path: &str| self.light_masks.places.get(path).copied();
        if let Some(lamp) = loaded.model.as_ref().and_then(|m| Lamp::of(m, mask)) {
            w.lamp_of.insert(key.clone(), w.lamps.len());
            w.lamps.push(lamp);
        }
        let Some(model) = &loaded.model else {
            w.models.insert(key, None);
            return;
        };
        if made.no_pool {
            w.models.insert(key.clone(), None);
            w.missed.push(key);
            return;
        }
        if made.missed {
            w.missed.push(key.clone());
        }
        if let Some(anim) = made.camera {
            w.creatures.insert(key.clone(), anim);
            w.cameras.insert(key.clone(), model.cameras.clone());
        }
        let index = match made.mesh {
            Some(mesh) => {
                let min = Vec3::from_array(model.aabb_min);
                let max = Vec3::from_array(model.aabb_max);
                let animator = made.animator;
                w.meshes.push(PropMesh { mesh, animator, center: (min + max) * 0.5, radius: (max - min).length() * 0.5 });
                if let Some((states, play)) = made.states {
                    w.prop_states.insert(w.meshes.len() - 1, (states, play, Vec::new()));
                }
                if let Some(shape) = made.shape {
                    w.model_shapes.insert(loaded.path.clone(), shape);
                }
                if let Some((anim, states)) = made.creature {
                    w.creatures.insert(key.clone(), anim);
                    if let Some(states) = states {
                        w.creature_states.insert(key.clone(), states);
                    }
                    if !model.cameras.is_empty() {
                        w.cameras.insert(key.clone(), model.cameras.clone());
                    }
                }
                Some(w.meshes.len() - 1)
            }
            None => None,
        };
        w.models.insert(key.clone(), index);
        // A sector makes rooms, which all that stands in them is listed by; a creature's model is placed by no map.
        if loaded.sector {
            w.placed_more();
        } else if !loaded.path.starts_with(crate::entities::MODEL_KEY_PREFIX) {
            w.placed_model(&key);
        }
    }

    /// Have a humanoid unit's costume made into the figure every unit placed under
    /// `key` (see [`Scene::set_world_units`]) is drawn with, its atlases as large as it is seen when memory is short. A no-op outside a
    /// world, or when `key` already has one and none was asked for in its place ([`Gone::figures`]).
    pub fn world_add_character(&mut self, key: String, costume: Box<Costume>, textures: DecodedTextures, animator: FigureAnimator) {
        let Some(w) = &mut self.world else { return };
        // It counts as asked for until the new one is there.
        let remade = w.remaking.contains(key.as_str());
        if !remade && w.characters.contains_key(key.as_str()) {
            return;
        }
        if !w.making.insert((Ordered::Figure, key.as_str().into())) {
            return;
        }
        let densities = costume.atlas_densities();
        // One made again is as large as it was asked for, though there be memory again by now: made whole it filled it once
        // more, and a crowd's figures were made again and again.
        let seen = w.atlas_levels_seen(&key, densities).filter(|_| w.tight || remade);
        let first_levels = seen.unwrap_or(densities.map(|d| evict::atlas_level(d, 0.0, textures::skip())));
        self.order(Job::Figure { key, costume, textures, animator: Box::new(animator), first_levels });
    }

    /// Take the figure made for `key`, or note that it could not be.
    fn take_made_figure(&mut self, key: String, figure: Result<Box<Character>>) {
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        let Some(w) = &mut self.world else { return };
        let key: Arc<str> = key.into();
        w.making.remove(&(Ordered::Figure, key.clone()));
        w.remaking.remove(&key);
        let mut c = match figure {
            Ok(c) => *c,
            Err(e) => {
                crate::gpu_memory::log_failure("world: figure", &key, &e);
                if crate::gpu_memory::is_shortage(&e) {
                    w.missed.push(key);
                }
                return;
            }
        };
        if let Some(anim) = &mut c.animator {
            anim.play(&[SEQ_STAND], now_ms, &HashMap::new(), None, Some(0.0));
        }
        log::debug!("world: figure {key} uploaded ({} pieces, atlases from mips {:?})", c.attachments.len(), c.atlas_levels);
        if c.mesh.lacks || c.attachments.iter().any(|a| a.mesh.lacks) {
            w.missed.push(key.clone());
        }
        if let Some(old) = w.characters.get_mut(&key) {
            // It goes on as it was, with other atlases.
            std::mem::swap(&mut old.animator, &mut c.animator);
        }
        if let Some(old) = w.characters.insert(key, c) {
            w.retired_meshes.extend(character_meshes(old).into_iter().map(|m| (FRAMES_IN_FLIGHT + 1, m)));
        }
    }

    /// Draw these effects' glows over the units they hang on this frame, after [`Scene::set_effect_meshes`]. `player` is
    /// the unit the player's own figure stands for.
    pub fn set_unit_glows(&mut self, glows: Vec<UnitGlow>, player: Option<u32>) {
        if let Some(w) = &mut self.world {
            (w.unit_glows, w.player_unit) = (glows, player);
        }
    }

    /// Draw the spell effect models' own meshes `draws` this frame: each model's mesh is uploaded the first time one
    /// plays (its textures were decoded on the effects' loader thread), and each play poses it with a skin buffer of
    /// its own, freed once the play is gone and no frame in flight reads it.
    pub fn set_effect_meshes(&mut self, draws: Vec<EffectMeshDraw>) {
        for d in &draws {
            if self.world.as_ref().is_none_or(|w| w.effect_models.contains_key(&d.path)) {
                continue;
            }
            let index = self.upload_effect_model(d);
            if let Some(w) = &mut self.world {
                w.effect_models.insert(d.path.clone(), index);
            }
        }
        let (device, allocator, layout) = (&self.device, &self.allocator, self.skin_set_layout);
        let Some(w) = &mut self.world else { return };
        for (left, pose) in std::mem::take(&mut w.retired_effects) {
            if left <= 1 {
                pose.destroy(device, allocator);
            } else {
                w.retired_effects.push((left - 1, pose));
            }
        }
        w.effect_lights = draws.iter().flat_map(|d| &d.lights).copied().collect();
        let mut seen = HashSet::new();
        for d in draws {
            let Some(&Some(mesh)) = w.effect_models.get(&d.path) else { continue };
            seen.insert(d.id);
            let pose = match w.effect_poses.entry(d.id) {
                std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                std::collections::hash_map::Entry::Vacant(e) => {
                    let made = create_descriptor_pool(device, 1).and_then(|pool| {
                        match make_skin_set(device, allocator, pool, layout, &d.skin) {
                            Ok((buffer, set, stride)) => Ok((pool, SkinCopy { buffer, set, stride })),
                            Err(e) => {
                                unsafe { device.destroy_descriptor_pool(pool, None) };
                                Err(e)
                            }
                        }
                    });
                    match made {
                        Ok((pool, skin)) => {
                            let (world, matrices, states, skins) = (d.world, Vec::new(), Vec::new(), Vec::new());
                            e.insert(EffectPose { mesh, pool, skin, world, matrices, states, skins, outline: None })
                        }
                        Err(e) => {
                            crate::gpu_memory::log_failure("world: effect", &d.path, &e);
                            continue;
                        }
                    }
                }
            };
            pose.world = d.world;
            pose.outline = d.outline;
            pose.matrices = d.skin;
            pose.states = d.states;
            pose.skins = d.skins;
        }
        let gone: Vec<u64> = w.effect_poses.keys().copied().filter(|id| !seen.contains(id)).collect();
        for id in gone {
            let pose = w.effect_poses.remove(&id).expect("listed");
            w.retired_effects.push((FRAMES_IN_FLIGHT + 1, pose));
        }
    }

    /// Upload an effect model's own mesh, skinned, with its textures as decoded on the loader thread; its index in
    /// the world's meshes, `None` when it fails.
    fn upload_effect_model(&mut self, d: &EffectMeshDraw) -> Option<usize> {
        let model = &*effect_mesh(d.fx.model());
        let textures = d.fx.mesh_textures()?;
        let skins: usize = model.submeshes.iter().map(|sm| model.submesh_skins(sm).count()).sum();
        let pool = self.model_pool(sets_needed(model) + skins as u32)?;
        let shared = self.shared_sets();
        let mesh = build_mesh(
            &self.device, &self.allocator, self.queue, self.command_pool, pool, &shared, model,
            Some(textures as &dyn TextureSource), false, Mat4::IDENTITY, Vec4::ONE, Some(&d.skin), None,
            LayeredMaterials::Effect, self.world.as_ref().map(|w| w.textures()),
        );
        let mesh = self.with_pool(mesh, pool, "world: effect model", &d.path)?;
        let w = self.world.as_mut()?;
        let (min, max) = (Vec3::from_array(model.aabb_min), Vec3::from_array(model.aabb_max));
        let (center, radius) = ((min + max) * 0.5, (max - min).length() * 0.5);
        w.meshes.push(PropMesh { mesh, animator: None, center, radius });
        log::debug!("world: effect model {} uploaded", d.path);
        Some(w.meshes.len() - 1)
    }

    /// Whether the items a creature of model key `model` holds can be added: `false` while the creature's model is not
    /// there yet to hold them (try again later).
    pub fn world_can_hold(&self, model: &str) -> bool {
        self.world.as_ref().is_none_or(|w| w.creatures.contains_key(model) || w.models.contains_key(model))
    }

    /// Have the item models `pieces` made that a creature of model key `model` holds, as the set every unit placed with
    /// held key `key` poses (see [`Scene::set_world_units`]). Each is held at its attachment point of the creature's
    /// model; one the model lacks is left out, as a figure's is. A no-op outside a world, for a model with no skeleton
    /// and for one that is not there ([`Scene::world_can_hold`]).
    pub fn world_add_held(&mut self, key: String, model: String, pieces: Vec<Piece>, textures: DecodedTextures) {
        let Some(w) = &mut self.world else { return };
        if w.held.contains_key(key.as_str()) {
            return;
        }
        let Some(anim) = w.creatures.get(model.as_str()) else {
            if w.models.contains_key(model.as_str()) {
                log::debug!("world: held items {key}: model {model} has no skeleton to hold them");
            }
            return;
        };
        let (points, bones) = (anim.points.clone(), anim.bones.len());
        if w.making.insert((Ordered::Held, key.as_str().into())) {
            self.order(Job::Held { key, model, pieces, textures, points, bones });
        }
    }

    /// Take the held items made for `key`.
    fn take_made_held(&mut self, key: String, set: HeldSet, missed: bool) {
        let Some(w) = &mut self.world else { return };
        let key: Arc<str> = key.into();
        w.making.remove(&(Ordered::Held, key.clone()));
        if missed {
            w.missed.push(key.clone());
        }
        if let Some(old) = w.held.insert(key, set) {
            // The pool goes with the first of them (a set of none has no pool).
            let mut pool = Some(old.pool);
            let meshes = old.attachments.into_iter().map(|a| (FRAMES_IN_FLIGHT + 1, Mesh { pool: pool.take(), ..a.mesh }));
            w.retired_meshes.extend(meshes);
        }
    }

    /// The sky of the building's room the camera is in, by `WorldSky.tbl` id; `None` in the open air.
    pub fn world_eye_sky(&self) -> Option<u32> {
        let w = self.world.as_ref()?;
        w.places.rooms.sky(w.places.rooms.at(w.camera.eye)?)
    }

    /// The zone of the building's room `at` is in, by `WorldZone.tbl` id; `None` in the open air and where the room has
    /// none.
    pub fn world_room_zone(&self, at: Vec3) -> Option<u32> {
        let rooms = &self.world.as_ref()?.places.rooms;
        rooms.zone(rooms.at(at)?)
    }

    /// The skies that light the rooms near the camera, the nearest first.
    pub fn world_room_skies(&self) -> Vec<u32> {
        self.world.as_ref().map_or_else(Vec::new, |w| w.places.rooms.skies(w.camera.eye, w.view_distance))
    }

    /// The world's time of day in whole seconds from midnight, as the client's world frame gives it to its scene
    /// each frame (`FUN_1403e85d0`: the clock of 0x0845 truncated, to the scene's vtable `+0x70`). The sky's light
    /// and each sky model's place and tint are sampled again when it changes.
    pub fn world_set_time_of_day(&mut self, seconds: u32) {
        let Some(w) = &mut self.world else { return };
        if w.sky_time == seconds {
            return;
        }
        w.sky_time = seconds;
        w.relight();
    }


    /// A descriptor pool of `sets` sets for one model of the world, freed with its mesh ([`Scene::with_pool`]).
    pub(super) fn model_pool(&self, sets: u32) -> Option<vk::DescriptorPool> {
        self.world.as_ref()?;
        create_descriptor_pool(&self.device, sets).map_err(|e| crate::gpu_memory::log_failure("world:", "descriptor pool", &e)).ok()
    }

    /// `mesh` as the owner of the `pool` its sets are from, which goes at once when it could not be made (logged, as
    /// `what` of the kind `kind`).
    pub(super) fn with_pool(&self, mesh: Result<Mesh>, pool: vk::DescriptorPool, kind: &'static str, what: &str) -> Option<Mesh> {
        builder::own_pool(&self.device, mesh, pool, kind, what)
    }

    /// The scene-wide layouts and fallbacks a mesh build draws on.
    pub(super) fn shared_sets(&self) -> SharedSets {
        SharedSets {
            set_layout: self.set_layout,
            skin_set_layout: self.skin_set_layout,
            material_set_layout: self.material_set_layout,
            sampler: self.sampler,
            white_set: self.white_set,
            white_view: self.white.view,
            identity_skin_set: self.identity_skin_set,
            legacy_material_set: self.legacy_material_set,
        }
    }
}

/// An upper bound on the descriptor sets [`build_mesh`] allocates for
/// `model`: a texture set and a material set per submesh, and a skin set.
pub(super) fn sets_needed(model: &Model) -> u32 {
    model.submeshes.len() as u32 * 2 + 1
}

/// The same of a figure: its body, its pieces and its two atlases.
pub(super) fn figure_sets(costume: &Costume) -> u32 {
    let pieces: u32 = costume.pieces.iter().map(|p| sets_needed(&p.model)).sum();
    sets_needed(&costume.body) + pieces + 2
}

/// How long a frame frees retired meshes and images for. **PROVISIONAL**: ours; the client's is not read.
const FREE_BUDGET: std::time::Duration = std::time::Duration::from_millis(3);

impl WorldView {
    /// Free the retired meshes no frame in flight draws any more, for [`FREE_BUDGET`] a frame: a place left behind has a
    /// thousand and more with their textures, which took a second and more to free in one frame. Call once per frame,
    /// after the renderer has waited on the frame's slot.
    pub(super) fn free_retired_meshes(&mut self, device: &ash::Device, allocator: &Arc<Mutex<Allocator>>) {
        let start = std::time::Instant::now();
        for (left, mut mesh) in std::mem::take(&mut self.retired_meshes) {
            if left <= 1 && start.elapsed() < FREE_BUDGET {
                mesh.destroy(device, allocator);
                let mut textures = self.textures.borrow_mut();
                for key in mesh.shared.drain(..) {
                    if let Some(image) = textures.release(&key) {
                        destroy_image(device, allocator, Some(image));
                        self.keeping.gone.textures.push(key);
                    }
                }
            } else {
                self.retired_meshes.push((left.saturating_sub(1), mesh));
            }
        }
        for (left, image) in std::mem::take(&mut self.retired_images) {
            if left <= 1 && start.elapsed() < FREE_BUDGET {
                destroy_image(device, allocator, Some(image));
            } else {
                self.retired_images.push((left.saturating_sub(1), image));
            }
        }
        self.skies.free_retired(device, allocator);
    }

    /// The textures its models share.
    pub(super) fn textures(&self) -> &Locked<TextureCache> {
        &self.textures
    }

    /// Set 3, for rewriting its texture sampler.
    pub(super) fn lighting_set(&self) -> vk::DescriptorSet {
        self.lighting.lock().unwrap().set
    }

    pub(super) fn eye(&self) -> Vec3 {
        self.camera.eye
    }

    /// The skies' fog at the time of day.
    pub(super) fn sky_fog(&self) -> &SkyFog {
        &self.fog
    }

    /// The far plane, which leaves room for the camera behind the point the distances are from.
    fn far(&self) -> f32 {
        self.view_distance.max(self.far_distance) + (self.camera.eye - self.focus).length()
    }

    /// How far from the eye models are drawn: the view distance of the point the camera looks at.
    fn models_end(&self) -> f32 {
        self.view_distance + (self.camera.eye - self.focus).length()
    }

    /// This frame's camera, the items in range and the sky, with set 3
    /// written for them (see [`Scene::frame`]).
    ///
    /// `marked` are the units outlined, and the unit the player's figure stands for ([`Scene::set_outline`]).
    pub(super) fn frame<'a>(
        &'a self,
        character: Option<&'a Character>,
        marked: (&[u32], Option<u32>),
        aspect: f32,
        slot: usize,
    ) -> Frame<'a> {
        let camera = self.camera;
        let (far_plane, far) = (self.far(), self.models_end());
        let fog = super::fog::FogBlock::new(&self.fog, camera.eye, self.focus, self.view_distance, self.far_distance);
        let fog = fog.with_sky(&self.gradient);
        let off = |passes: u32| self.passes_off & passes != 0;
        let fog = if self.no_fog || self.eye_under_water || off(pass::FOG) { fog.clear() } else { fog };
        self.aspect.set(aspect);
        // Terrain and props wholly outside the view are not drawn.
        let frustum = Frustum::new(view_projection(&camera, aspect, WORLD_NEAR, far_plane));
        let mut items: Vec<(&Mesh, Mat4, vk::CullModeFlags, Option<SkinBinding>)> = Vec::new();
        // The items with a colour added to them, by index.
        let mut added: Vec<(usize, Vec4)> = Vec::new();
        let tint = |added: &mut Vec<(usize, Vec4)>, items: std::ops::Range<usize>, colour: Vec3, outline| {
            let colour = colour.extend(super::packed_outline(outline));
            if colour != Vec4::ZERO {
                added.extend(items.map(|i| (i, colour)));
            }
        };
        // The items drawn see-through, with their opacity.
        let mut faded: Vec<(usize, f32)> = Vec::new();
        let fade = |faded: &mut Vec<(usize, f32)>, items: std::ops::Range<usize>, opacity: f32| {
            if opacity < SEE_THROUGH {
                faded.extend(items.map(|i| (i, opacity)));
            }
        };
        // The props and the coloured units: how much of the sun each has, and its tint.
        let mut prop_light: Vec<(usize, Vec4)> = Vec::new();
        let coloured = |light: &mut Vec<(usize, Vec4)>, items: std::ops::Range<usize>, colour: Vec3| {
            if colour != Vec3::ONE {
                light.extend(items.map(|i| (i, Vec4::new(1.0, colour.x, colour.y, colour.z))));
            }
        };
        // The effects' glows, over the items of the units they hang on, with their skins' values.
        let mut glowing: Vec<(std::ops::Range<usize>, vk::DescriptorSet, crate::particles::SkinValue)> = Vec::new();
        let glow = |to: &mut Vec<_>, items: std::ops::Range<usize>, unit: u32| {
            for g in self.unit_glows.iter().filter(|g| g.unit == unit) {
                let Some(mesh) = self.effect_poses.get(&g.effect).map(|p| &self.meshes[p.mesh].mesh) else { continue };
                let skins = g.skins.iter().enumerate().filter(|(_, s)| s.value != 0.0);
                to.extend(skins.filter_map(|(i, &s)| Some((items.clone(), mesh.glow_set(i)?, s))));
            }
        };
        let mut outlined = Vec::new();
        let is_marked = |unit: u32| marked.0.contains(&unit);
        // The player's character, culled as on the stage (`Scene::frame`).
        if let (Some(c), Some(at), false) = (character, self.player, self.player_hidden) {
            items.push((&c.mesh, at, vk::CullModeFlags::BACK, None));
            let sheathed = c.sheathed();
            for att in c.attachments.iter().filter(|a| a.shown(sheathed)) {
                let cull = if att.slot == FACE_SLOT { vk::CullModeFlags::NONE } else { vk::CullModeFlags::BACK };
                items.push((&att.mesh, at, cull, None));
            }
            // **PROVISIONAL**: the colour goes to the attached models too, as the outline switch does (§3.1).
            tint(&mut added, 0..items.len(), self.player_added, None);
            coloured(&mut prop_light, 0..items.len(), self.player_tint);
            fade(&mut faded, 0..items.len(), self.player_opacity);
            if let Some(unit) = self.player_unit {
                glow(&mut glowing, 0..items.len(), unit);
            }
            if marked.1.is_some_and(is_marked) {
                outlined.extend(0..items.len());
            }
        }
        let mut seen = self.model_seen.borrow_mut();
        seen.resize(self.meshes.len(), false);
        let ground_start = items.len();
        let part = crate::frame_profile::span("    frame: land");
        // The land in view, the nearest first, and the far land after it: what is drawn in front first spares the
        // shading of what it hides. It goes after the props for the same reason: in a town they stand before most of
        // it. `OPENSTAR_LAND_FIRST=1` draws it before them, in no order, and the props by their model alone, to compare.
        static LAND_FIRST: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let land_first = *LAND_FIRST.get_or_init(|| std::env::var_os("OPENSTAR_LAND_FIRST").is_some());
        let mut land: Vec<(f32, &Mesh)> = Vec::new();
        for (id, mesh) in self.terrain.iter().filter(|_| !off(pass::LAND)) {
            let mut near = 0.0;
            if let Some(&(center, radius)) = self.terrain_bounds.get(id) {
                if !frustum.intersects_sphere(center, radius) {
                    continue;
                }
                near = (center - camera.eye).length() - radius;
            }
            land.push((near, mesh));
        }
        if !land_first {
            land.sort_by(|a, b| a.0.total_cmp(&b.0));
        }
        for (&id, far_land) in self.far_land.iter().filter(|_| !off(pass::FAR_LAND)) {
            if far_land.shows(id, self.focus, self.view_distance, &frustum) {
                land.push((f32::MAX, &far_land.mesh));
            }
        }
        if land_first {
            items.extend(land.drain(..).map(|(_, mesh)| (mesh, Mat4::IDENTITY, vk::CullModeFlags::NONE, None)));
        }
        // The list `update` made; before the first update after a change, a new one.
        let fresh;
        let places = if self.placements.is_some() {
            &self.places
        } else {
            fresh = list_places(self, Vec::new());
            &fresh
        };
        let numbers = places.rooms.number(camera.eye, far);
        // The rooms of the items in one, by item.
        let mut item_rooms: Vec<(usize, (u8, u8))> = Vec::new();
        let mut in_room = |items: std::ops::Range<usize>, room: Option<usize>| {
            if room.is_some() {
                item_rooms.extend(items.map(|i| (i, numbers.of(room))));
            }
        };
        if let Some(at) = self.player.filter(|_| !items.is_empty()) {
            in_room(0..items.len(), places.rooms.at(over_feet(at)));
        }
        // The props' and the units' models drawn with render states, by item.
        let mut stated: Vec<(usize, Cow<[Option<crate::particles::EffectSubmesh>]>)> = Vec::new();
        // Those in view, the placements of one model side by side: what a draw binds (the mesh's buffers, its
        // materials, the pipeline) is then bound once for the lot, where placement order had it bound anew for
        // nearly every prop. Nine in ten of a town's props share their model with another.
        drop(part);
        let part = crate::frame_profile::span("    frame: props");
        let cot = 1.0 / (camera.fov_for_aspect(aspect) * 0.5).tan();
        // What the land hides (`horizon.rs`), from the land within the view distance. `OPENSTAR_NO_HORIZON=1` draws
        // it all, to compare.
        static NO_HORIZON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        let no_horizon = off(pass::LAND) || *NO_HORIZON.get_or_init(|| std::env::var_os("OPENSTAR_NO_HORIZON").is_some());
        let build_horizon = || {
            if no_horizon {
                return None;
            }
            let _part = crate::frame_profile::span("      props: horizon");
            // The land in view: what is out of it stands before nothing that shows. The eye's own cell is always
            // taken, for the test that the eye is over the ground.
            let reach = far + crate::horizon::CELL;
            let home = crate::horizon::cell_at(camera.eye.x, camera.eye.z);
            let home_tile = (home.0.div_euclid(16), home.1.div_euclid(16));
            // A tile at a time: one out of view has no cell in it.
            let tiles = self.land_cells.iter().filter(|(id, _)| {
                (i32::from(id.0), i32::from(id.1)) == home_tile
                    || self.terrain_bounds.get(id).is_none_or(|&(centre, radius)| {
                        (centre - camera.eye).length() - radius <= reach && frustum.intersects_sphere(centre, radius)
                    })
            });
            let in_view = |c: &&LandCell| {
                c.at == home || ((c.middle - camera.eye).length_squared() <= reach * reach && frustum.intersects_sphere(c.middle, c.radius))
            };
            let cells = tiles.flat_map(|(_, cells)| cells.iter().filter(in_view)).map(|c| (c.at, &c.cell));
            crate::horizon::Horizon::new(camera.eye, cells)
        };
        // It is made on one thread while others gather the lights and the shadow's casters; the props wait for it.
        let made: std::sync::OnceLock<Option<crate::horizon::Horizon>> = std::sync::OnceLock::new();
        let horizon = || {
            // It is the first piece taken, so it is on its way; should it never come, nothing is taken for hidden.
            let asked = std::time::Instant::now();
            loop {
                if let Some(horizon) = made.get() {
                    return horizon.as_ref();
                }
                if asked.elapsed() > std::time::Duration::from_millis(50) {
                    return None;
                }
                std::hint::spin_loop();
            }
        };
        // Every placed prop is tested, some thirteen thousand in a town, so on several threads, a share each.
        let shows = |p: &&ListedProp, horizon: Option<&crate::horizon::Horizon>| {
            let distance = (p.centre - camera.eye).length();
            !off(p.pass())
                && distance - p.radius <= far
                && frustum.intersects_sphere(p.centre, p.radius)
                // One that shows too small is left out (`FUN_1403640d0`). **PROVISIONAL**: the client fades those
                // just over the limit in; here they are whole.
                && crate::graphics::prop_opacity(p.radius, distance, cot, self.prop_height_min) > 0.0
                // Nor one behind the land (the same, before its other tests).
                && !horizon.is_some_and(|h| h.hides_ball(p.centre, p.radius))
        };
        // With them, on threads of their own, what else of the frame asks nothing of the items: what casts into the
        // shadow map, and the lights. The largest pieces first.
        enum Piece<'a, 'p> {
            Horizon,
            Casters(Vec<super::shadow_pass::Caster<'a>>, Vec<bool>),
            Lights(Vec<LightBlock>),
            Props(&'p [ListedProp], Vec<&'p ListedProp>),
        }
        let fit = self.shadow_fit(aspect);
        let threads = crate::workers::available().min(8);
        let share = places.props.len().div_ceil(threads.max(1)).max(1024);
        let mut pieces = vec![Piece::Horizon, Piece::Lights(Vec::new()), Piece::Casters(Vec::new(), vec![false; seen.len()])];
        pieces.extend(places.props.chunks(share).map(|c| Piece::Props(c, Vec::new())));
        crate::workers::for_each(&mut pieces, threads, |piece| match piece {
            Piece::Horizon => {
                let _ = made.set(build_horizon());
            }
            Piece::Casters(casters, seen) => {
                if let Some(fit) = &fit {
                    let _part = crate::frame_profile::span("    frame: casters");
                    *casters = self.casters(character, fit, seen);
                }
            }
            Piece::Lights(lights) => self.gather_lights(places, &numbers, &frustum, far, lights),
            Piece::Props(props, found) => {
                let horizon = horizon();
                *found = props.iter().filter(|p| shows(p, horizon)).collect();
            }
        });
        let (mut in_view, mut casters, mut lights): (Vec<&ListedProp>, _, _) = (Vec::new(), Vec::new(), Vec::new());
        for piece in pieces {
            match piece {
                Piece::Casters(found, cast) => {
                    casters = found;
                    seen.iter_mut().zip(cast).for_each(|(seen, cast)| *seen |= cast);
                }
                Piece::Lights(found) => lights = found,
                Piece::Props(_, found) => in_view.extend(found),
                Piece::Horizon => {}
            }
        }
        // `OPENSTAR_PROPS_AS_PLACED=1` leaves them in the order they were placed, to compare.
        static AS_PLACED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if land_first {
            in_view.sort_by_key(|p| p.mesh);
        } else if !*AS_PLACED.get_or_init(|| std::env::var_os("OPENSTAR_PROPS_AS_PLACED").is_some()) {
            // The models by their nearest placement: a distance is no less than 0, so its bits sort as it does.
            let near = |p: &ListedProp| ((p.centre - camera.eye).length() - p.radius).max(0.0);
            let mut nearest = vec![f32::MAX; self.meshes.len()];
            for p in &in_view {
                nearest[p.mesh] = nearest[p.mesh].min(near(p));
            }
            in_view.sort_unstable_by_key(|p| (u64::from(nearest[p.mesh].to_bits()) << 32) | p.mesh as u64);
        }
        for p in in_view {
            seen[p.mesh] = true;
            prop_light.push((items.len(), p.light));
            let states = self.prop_states.get(&p.mesh).filter(|s| !s.2.is_empty());
            stated.extend(states.map(|s| (items.len(), Cow::Borrowed(s.2.as_slice()))));
            in_room(items.len()..items.len() + 1, p.room);
            items.push((&self.meshes[p.mesh].mesh, p.world, p.cull, None));
        }
        items.extend(land.drain(..).map(|(_, mesh)| (mesh, Mat4::IDENTITY, vk::CullModeFlags::NONE, None)));
        drop(part);
        let part = crate::frame_profile::span("    frame: units");
        let ground = ground_start..items.len();
        // The other units, culled like props. **PROVISIONAL**: no back-face culling, as for props; the creature
        // models' winding has not been checked.
        for u in self.units.iter().filter(|u| u.shown) {
            let Some(&Some(i)) = self.models.get(&u.key) else { continue };
            let pm = &self.meshes[i];
            let center = u.world.transform_point3(pm.center);
            let radius = pm.radius * u.world.x_axis.truncate().length();
            if !u.acts && ((center - camera.eye).length() - radius > far || !frustum.intersects_sphere(center, radius)) {
                continue;
            }
            seen[i] = true;
            let pose = self.poses.get(&u.unit).filter(|p| p.key == u.key);
            let skin = pose.and_then(|p| p.body.as_ref()).map(SkinCopy::binding);
            let first = items.len();
            if let Some((states, pose)) = self.creature_states.get(&u.key).zip(pose) {
                let states = states.at_layers(&shares(&pose.state.layers, self.updated_ms));
                stated.extend((!states.is_empty()).then_some((first, Cow::Owned(states))));
            }
            // One that stands for a prop is lit, tinted and culled as the prop is.
            let prop = u.prop.and_then(|guid| places.bound.get(&guid));
            prop_light.extend(prop.map(|&(light, _)| (first, light)));
            let cull = if u.outline.is_some() || prop.is_some() { vk::CullModeFlags::BACK } else { vk::CullModeFlags::NONE };
            items.push((&pm.mesh, u.world, cull, skin));
            // The items it holds, culled with it, from its own pose only.
            let held = pose.and_then(|p| Some((p, self.held.get(p.held.as_ref()?)?)));
            if let Some((pose, held)) = held {
                for (att, piece) in held.attachments.iter().zip(&pose.pieces) {
                    let Some(piece) = piece else { continue };
                    items.push((&att.mesh, u.world, vk::CullModeFlags::BACK, Some(piece.binding())));
                }
            }
            if is_marked(u.unit) {
                outlined.extend(first..items.len());
            }
            tint(&mut added, first..items.len(), u.added, u.outline);
            if prop.is_none() {
                coloured(&mut prop_light, first..items.len(), u.tint);
            }
            fade(&mut faded, first..items.len(), u.opacity);
            glow(&mut glowing, first..items.len(), u.unit);
            in_room(first..items.len(), places.rooms.at(over_feet(u.world)));
        }
        drop(part);
        let part = crate::frame_profile::span("    frame: figures");
        // The humanoid units' figures, drawn like the player's.
        for u in self.units.iter().filter(|u| u.shown) {
            let Some(c) = self.characters.get(&u.key) else { continue };
            let world = u.world;
            let center = world.transform_point3(Vec3::Y * FIGURE_CENTRE_Y);
            let radius = FIGURE_RADIUS * world.x_axis.truncate().length();
            if !u.acts && ((center - camera.eye).length() - radius > far || !frustum.intersects_sphere(center, radius)) {
                continue;
            }
            // The unit's own pose, else the figure's shared one.
            let pose = self.poses.get(&u.unit).filter(|p| p.key == u.key);
            let body = pose.and_then(|p| p.body.as_ref()).map(SkinCopy::binding);
            let first = items.len();
            items.push((&c.mesh, world, vk::CullModeFlags::BACK, body));
            let sheathed = pose.map_or([true; 2], |p| p.state.actions.weapon.sheathed());
            for (i, att) in c.attachments.iter().enumerate().filter(|(_, a)| a.shown(sheathed)) {
                let cull = if att.slot == FACE_SLOT { vk::CullModeFlags::NONE } else { vk::CullModeFlags::BACK };
                let skin = pose.and_then(|p| p.pieces.get(i)?.as_ref()).map(SkinCopy::binding);
                items.push((&att.mesh, world, cull, skin));
            }
            tint(&mut added, first..items.len(), u.added, u.outline);
            coloured(&mut prop_light, first..items.len(), u.tint);
            fade(&mut faded, first..items.len(), u.opacity);
            glow(&mut glowing, first..items.len(), u.unit);
            in_room(first..items.len(), places.rooms.at(over_feet(u.world)));
            if is_marked(u.unit) {
                outlined.extend(first..items.len());
            }
        }
        drop(part);
        let _part = crate::frame_profile::span("    frame: effects, lights");
        let shadow = fit.map(|fit| super::shadow_pass::ShadowFrame { casters, fit });
        // The spell effect models' own meshes, each from its play's pose, each submesh drawn with its render state,
        // whose block goes into set 3 after the skies' matrices. **PROVISIONAL**: not culled, and with no back-face
        // culling, as for props; nor outlined with the unit that holds them, although the client marks every model
        // attached to a marked one (`FUN_1402f63f0`): their draws do not name the unit.
        let mut effect_items = Vec::new();
        let on_screen = |id: u64| id & EffectMeshDraw::ON_SCREEN != 0;
        let mut overlay = items.len()..items.len();
        for last in [false, true] {
            overlay.start = items.len();
            for (_, pose) in self.effect_poses.iter().filter(|(&id, _)| on_screen(id) == last) {
                effect_items.push((items.len(), &pose.states, &pose.skins));
                in_room(items.len()..items.len() + 1, places.rooms.at(over_feet(pose.world)));
                let cull = if pose.outline.is_some() { vk::CullModeFlags::BACK } else { vk::CullModeFlags::NONE };
                tint(&mut added, items.len()..items.len() + 1, Vec3::ZERO, pose.outline);
                items.push((&self.meshes[pose.mesh].mesh, pose.world, cull, Some(pose.skin.binding())));
            }
        }
        overlay.end = items.len();
        let (skies, clouds, sky_fog) = (self.skies.meshes(), self.skies.cloud_draws(), self.skies.fog_mesh());
        let (lighting_set, submeshes, glows) = {
            let mut lighting = self.lighting.lock().unwrap();
            let mut worlds: Vec<Mat4> = items
                .iter()
                .map(|&(_, world, _, _)| world)
                .chain(skies.iter().map(|m| m.rotation))
                .chain(clouds.iter().map(|c| c.world))
                .collect();
            let capacity = lighting.capacity;
            let submeshes = effect_items
                .into_iter()
                .map(|(item, states, skins)| (item, states.as_slice(), skins.as_slice()))
                .chain(stated.iter().map(|(item, states)| (*item, &**states, [].as_slice())))
                .map(|(item, states, skins)| item_draw(item, states, skins, &mut worlds, capacity))
                .collect();
            let glows = glowing.into_iter().map(|(items, set, skin)| {
                let room = worlds.len() < capacity;
                worlds.extend(room.then(|| skin_block(&skin)));
                GlowDraw { items, set, block: if room { worlds.len() as u32 } else { 0 } }
            });
            let glows = glows.collect();
            lighting.fog = fog;
            lighting.clouds = if clouds.is_empty() {
                CloudBlock::NONE
            } else {
                CloudBlock::new(&self.cloud_light, self.fog.cloud_fog, self.focus)
            };
            lighting.lights.clear();
            lighting.lights.append(&mut lights);
            lighting.grid = LightGrid::new(&lighting.lights, &camera, aspect, far);
            lighting.room_skies = numbers.skies.iter().map(|&sky| self.room_light(sky)).collect();
            self.tell_lights(places, &numbers, &lighting);
            let looks = ItemLooks { added: &added, props: &prop_light, rooms: &item_rooms, opacity: &faded };
            let offset = lighting.write(&self.light, shadow.as_ref().map(|s| &s.fit), &worlds, &looks, slot);
            ((lighting.set, offset), submeshes, glows)
        };
        Frame {
            camera, items, ground, overlay, marked: outlined, faded: faded.into_iter().map(|(i, _)| i).collect(), submeshes, glows, skies, clouds, sky_fog, shadow, lighting_set,
            near: WORLD_NEAR, far: far_plane, fog, horizon: made.into_inner().flatten(),
        }
    }

    /// The lights that may show in `frustum` no further than `far` from the eye: of the placed props, the structures,
    /// the units and the spell effects, each with the rooms it shines in, the nearest first. The client draws every light of each model it has
    /// in view (`FUN_140310f70`).
    fn gather_lights(&self, places: &Places, numbers: &Numbers, frustum: &Frustum, far: f32, lights: &mut Vec<LightBlock>) {
        let _s = crate::frame_profile::span("  lights: gather");
        let eye = self.camera.eye;
        let mut found: Vec<(f32, LightBlock)> = Vec::new();
        let in_view = |centre: Vec3, radius: f32| {
            (centre - eye).length() - radius <= far && frustum.intersects_sphere(centre, radius)
        };
        let mut shine = |mut light: LightBlock, room: Option<usize>| {
            let Some(extent) = light.extent() else { return };
            let (centre, radius) = extent.bounds();
            if in_view(centre, radius) {
                light.set_rooms(places.rooms.lit_by(&extent, room, numbers));
                found.push(((centre - eye).length() - radius, light));
            }
        };
        // What is not drawn lights nothing.
        let mut lit = self.lamp_seen.borrow_mut();
        lit.resize(self.lamps.len(), false);
        for &(lamp_index, world, tint, room) in places.lamps.iter().filter(|_| self.passes_off & pass::PROPS == 0) {
            let lamp = &self.lamps[lamp_index];
            let scale = [world.x_axis, world.y_axis, world.z_axis].map(|a| a.truncate().length()).into_iter().fold(0.0, f32::max);
            if in_view(world.w_axis.truncate(), lamp.reach * scale) {
                lit[lamp_index] = true;
                lamp.posed.at(world, tint).for_each(|l| shine(l, room));
            }
        }
        for &(light, room) in places.rooms.lights() {
            shine(light, room);
        }
        for u in self.units.iter().filter(|u| u.shown) {
            let Some(&lamp_index) = self.lamp_of.get(&u.key) else { continue };
            lit[lamp_index] = true;
            let lamp = &self.lamps[lamp_index];
            let room = places.rooms.at(over_feet(u.world));
            // One that stands for a prop has its colours.
            let tint = u.prop.and_then(|guid| places.bound.get(&guid)).map_or(Vec4::ONE, |(l, _)| l.yzw().extend(1.0));
            // On the unit's own pose, at the time of the sequence it plays. **PROVISIONAL**: one that is nothing but
            // lights is not posed by itself, and plays what a prop does whatever its unit's state.
            match self.poses.get(&u.unit).filter(|p| p.key == u.key && !p.skin.is_empty()) {
                Some(pose) => {
                    let time = pose.state.layers.last().map_or(0.0, |l| l.clip.track_time(self.updated_ms));
                    lamp.lights.pose(time, &pose.skin).at(u.world, tint).for_each(|l| shine(l, room));
                }
                None => lamp.posed.at(u.world, tint).for_each(|l| shine(l, room)),
            }
        }
        for &light in &self.effect_lights {
            shine(light, places.rooms.at(light.position.truncate()));
        }
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        lights.extend(found.into_iter().map(|l| l.1));
    }

    /// How sky `id` lights a room of a building at the time of day; as the open air is lit until it is there.
    fn room_light(&self, id: u32) -> ModelLighting {
        let Some(sky) = self.skies.shown.iter().find(|s| s.id == id) else { return self.light };
        let mut lights = self.room_lights.borrow_mut();
        match lights.get(&id) {
            Some(&(time, light)) if time == self.sky_time => light,
            _ => {
                let light = sky.sky.model_lighting(self.sky_time);
                lights.insert(id, (self.sky_time, light));
                light
            }
        }
    }

    /// Every five seconds, log how many lights there are and how full the lists of the view's cells (with the frame
    /// profile), and what lights the point the camera looks at (`RUST_LOG=lights=debug`).
    fn tell_lights(&self, places: &Places, numbers: &Numbers, lighting: &SceneLighting) {
        static LAST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let now = self.updated_ms as u32 / 5000;
        if LAST.swap(now, std::sync::atomic::Ordering::Relaxed) == now {
            return;
        }
        if crate::frame_profile::enabled() {
            let (longest, entries) = lighting.grid.load();
            log::info!(target: "perf", "lights: {} in view of {} placed with {} rooms; a cell has {longest} at most, all {entries}",
                lighting.lights.len(), places.lamps.len() + places.rooms.lights().len(), places.rooms.len());
        }
        if !log::log_enabled!(target: "lights", log::Level::Debug) {
            return;
        }
        let room = places.rooms.at(self.focus + Vec3::Y);
        log::debug!(target: "lights", "{:.1} is in room {room:?} (number and sky {:?}) of sky {:?}; the eye's is {:?}",
            self.focus, numbers.of(room), room.and_then(|r| places.rooms.sky(r)), places.rooms.at(self.camera.eye));
        for l in lighting.lights.iter().filter(|l| l.at(self.focus) > 0.0) {
            log::debug!(target: "lights", "kind {} at {:.1}, colour {:.2}, reaches it with {:.2}{}",
                l.x.w, l.position.truncate(), l.colour.truncate(), l.at(self.focus), if l.colour.w > 0.0 { ", masked" } else { "" });
        }
    }

    /// Where the shadow map lies for this camera, with `draw.shadows` on.
    fn shadow_fit(&self, aspect: f32) -> Option<ShadowFit> {
        let s = self.shadows;
        s.on.then(|| ShadowFit::new(&self.camera, aspect, WORLD_NEAR, self.view_distance, s.map_size))
    }

    /// What is drawn into the shadow map: everything the light's reach holds, in view or not, posed as it is drawn.
    /// The player's figure does not cast while it is hidden, nor do the spell effects' models. **PROVISIONAL** for
    /// those: the client lists every model, but few of theirs are solid.
    fn casters<'a>(
        &'a self,
        character: Option<&'a Character>,
        fit: &ShadowFit,
        seen: &mut [bool],
    ) -> Vec<super::shadow_pass::Caster<'a>> {
        let mut casters: Vec<super::shadow_pass::Caster> = Vec::new();
        let (none, back) = (vk::CullModeFlags::NONE, vk::CullModeFlags::BACK);
        let piece_cull = |att: &Attachment| if att.slot == FACE_SLOT { none } else { back };
        // What is see-through casts none (`FUN_140310f70`).
        let shown = character.filter(|_| self.player_opacity >= SEE_THROUGH);
        if let (Some(c), Some(at), false) = (shown, self.player, self.player_hidden) {
            casters.push((&c.mesh, at, back, None));
            let sheathed = c.sheathed();
            casters.extend(c.attachments.iter().filter(|a| a.shown(sheathed)).map(|a| (&a.mesh, at, piece_cull(a), None)));
        }
        for (id, mesh) in self.terrain.iter().filter(|_| self.passes_off & pass::LAND == 0) {
            if self.terrain_bounds.get(id).is_none_or(|&(centre, radius)| fit.casts(centre, radius)) {
                casters.push((mesh, Mat4::IDENTITY, none, None));
            }
        }
        // As in `frame`, the props are listed from the first update on.
        let drawn = |p: &&ListedProp| p.casts && self.placements.is_some() && self.passes_off & p.pass() == 0;
        for p in self.places.props.iter().filter(drawn) {
            let mesh = &self.meshes[p.mesh].mesh;
            if !mesh.shadow_draws.is_empty() && fit.casts(p.centre, p.radius) {
                seen[p.mesh] = true;
                casters.push((mesh, p.world, p.cull, None));
            }
        }
        for u in self.units.iter().filter(|u| u.shown && u.opacity >= SEE_THROUGH) {
            let (centre, radius) = self.unit_sphere(&u.key, u.world);
            if !u.acts && !fit.casts(centre, radius) {
                continue;
            }
            let pose = self.poses.get(&u.unit).filter(|p| p.key == u.key);
            let body = pose.and_then(|p| p.body.as_ref()).map(SkinCopy::binding);
            if u.prop.and_then(|guid| self.places.bound.get(&guid)).is_some_and(|&(_, casts)| !casts) {
                continue;
            }
            if let Some(&Some(i)) = self.models.get(&u.key) {
                seen[i] = true;
                casters.push((&self.meshes[i].mesh, u.world, none, body));
                let held = pose.and_then(|p| Some((p, self.held.get(p.held.as_ref()?)?)));
                if let Some((pose, held)) = held {
                    let pieces = held.attachments.iter().zip(&pose.pieces);
                    casters.extend(pieces.filter_map(|(a, p)| Some((&a.mesh, u.world, back, Some(p.as_ref()?.binding())))));
                }
            }
            if let Some(c) = self.characters.get(&u.key) {
                casters.push((&c.mesh, u.world, back, body));
                let sheathed = pose.map_or([true; 2], |p| p.state.actions.weapon.sheathed());
                for (i, a) in c.attachments.iter().enumerate().filter(|(_, a)| a.shown(sheathed)) {
                    let skin = pose.and_then(|p| p.pieces.get(i)?.as_ref()).map(SkinCopy::binding);
                    casters.push((&a.mesh, u.world, piece_cull(a), skin));
                }
            }
        }
        casters
    }

    /// The sphere around what a unit drawn with `key` at `world` shows: its model's, or a figure's.
    fn unit_sphere(&self, key: &str, world: Mat4) -> (Vec3, f32) {
        let scale = world.x_axis.truncate().length();
        match self.models.get(key) {
            Some(&Some(i)) => (world.transform_point3(self.meshes[i].center), self.meshes[i].radius * scale),
            _ => (world.transform_point3(Vec3::Y * FIGURE_CENTRE_Y), FIGURE_RADIUS * scale),
        }
    }

    /// [`Scene::event_time`], `character` being the player's.
    fn event_time(&self, character: Option<&Character>, player: Option<u32>, delay: &EventDelay, seed: u16) -> f32 {
        let animator = if Some(delay.unit) == player {
            character.and_then(|c| c.animator.as_ref())
        } else {
            self.poses.get(&delay.unit).and_then(|pose| {
                let figure = self.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
                figure.or_else(|| self.creatures.get(&pose.key))
            })
        };
        animator.and_then(|a| a.event_time(&delay.sequences, delay.event, seed)).unwrap_or(0.0)
    }

    /// Something came that is to be placed: a tile, or the model or make-up of what one places. What is listed already stays
    /// right, so the list is made again a little later, for all that came by then.
    fn placed_more(&mut self) {
        self.more_places.get_or_insert(None);
        self.near_uses = None;
    }

    /// Advance animated props and sky models (see [`Scene::update`]).
    pub(super) fn update(&mut self, elapsed_ms: f32, slot: usize) {
        let (eye, view) = (self.camera.eye, self.camera.view());
        let up = Vec3::new(view.x_axis.y, view.y_axis.y, view.z_axis.y);
        let begin = crate::frame_profile::span("    update: begin");
        // A skinned model's skin buffer is shared by its placements: its
        // billboard bones face the camera from the first one found.
        let more = self.more_places.as_mut().is_some_and(|since| elapsed_ms - *since.get_or_insert(elapsed_ms) >= MORE_PLACES_MS);
        if self.placements.is_none() || more {
            let _s = crate::frame_profile::span("update: places");
            let props = std::mem::take(&mut self.places.props);
            self.places = list_places(self, props);
            (self.near_uses, self.more_places) = (None, None);
            let mut placement = HashMap::new();
            for p in &self.places.props {
                placement.entry(p.mesh).or_insert(p.world);
            }
            self.placements = Some(placement);
        }
        let (placement, models) = (self.placements.as_ref().expect("made above"), &self.models);
        // A unit's model faces the camera from the first unit wearing it.
        let mut unit_placement: HashMap<usize, Mat4> = HashMap::new();
        for u in &self.units {
            if let Some(&Some(i)) = models.get(&u.key) {
                unit_placement.entry(i).or_insert(u.world);
            }
        }
        drop(begin);
        let span = crate::frame_profile::span("    update: models");
        // What of the props' models is to be posed, which is done below with the units.
        // A model the last frame did not draw is left as it was, once it has been posed: animating every loaded
        // model took about 4 ms a frame with 700 of them.
        let seen = self.model_seen.get_mut();
        seen.resize(self.meshes.len(), false);
        // What the last frame drew, for the props' states below.
        let was_seen = seen.clone();
        self.model_posed.resize(self.meshes.len(), 0);
        let mut animated: Vec<(usize, Mat4)> = Vec::new();
        for (i, pm) in self.meshes.iter_mut().enumerate() {
            // In view or not, so that a model's bones, lights and textures all play the same.
            pm.mesh.advance_play(elapsed_ms, self.sky_time);
            if let Some(animator) = &mut pm.animator {
                animator.play.advance(elapsed_ms, self.sky_time);
            }
            if !std::mem::take(&mut seen[i]) && self.model_posed[i] >= FIRST_POSES {
                continue;
            }
            self.model_posed[i] = self.model_posed[i].saturating_add(1).min(FIRST_POSES);
            if pm.animator.is_some() && pm.mesh.skin_buffer.is_some() || !pm.mesh.texture_animators.is_empty() {
                let world = placement.get(&i).or(unit_placement.get(&i)).copied().unwrap_or(Mat4::IDENTITY);
                animated.push((i, world));
            }
        }
        drop(span);
        let span = crate::frame_profile::span("    update: lamps");
        // A lamp no frame lights is left as it was, as a model no frame draws is: playing every lamp of a town and
        // every prop's states took half a millisecond a frame, most of them out of view.
        let lit = self.lamp_seen.get_mut();
        lit.resize(self.lamps.len(), false);
        self.lamp_played.resize(self.lamps.len(), 0);
        // Those to play, which is done below with the units.
        let mut lamps_due = vec![false; self.lamps.len()];
        for (i, due) in lamps_due.iter_mut().enumerate() {
            if !std::mem::take(&mut lit[i]) && self.lamp_played[i] >= FIRST_POSES {
                continue;
            }
            self.lamp_played[i] = self.lamp_played[i].saturating_add(1).min(FIRST_POSES);
            *due = true;
        }
        drop(span);
        let span = crate::frame_profile::span("    update: prop states");
        for (&mesh, (states, play, now)) in &mut self.prop_states {
            play.advance(elapsed_ms, self.sky_time);
            if was_seen.get(mesh).copied().unwrap_or(true) || now.is_empty() {
                *now = states.at_layers(&play.layers(elapsed_ms));
            }
        }
        drop(span);
        let span = crate::frame_profile::span("    update: figures");
        // A figure's shared pose is drawn only by a unit that has no pose of its own yet; with none, it is not made.
        let shared: std::collections::HashSet<&str> = self
            .units
            .iter()
            .filter(|u| !self.poses.get(&u.unit).is_some_and(|p| p.key == u.key && p.body.is_some()))
            .map(|u| &*u.key)
            .collect();
        for (key, c) in &mut self.characters {
            if !shared.contains(&**key) {
                continue;
            }
            let Some(anim) = &mut c.animator else { continue };
            anim.advance(elapsed_ms);
            let body_skin = anim.pose(elapsed_ms);
            write_character_pose(c, &body_skin, slot);
        }
        // Each unit's own pose: its play state swapped into its figure's animator for the play, advance and pose.
        // A one-shot plays first (its transition row, if any, before it), or again over the loop for a replay.
        drop(span);
        let span = crate::frame_profile::span("    update: units");
        if crate::frame_profile::enabled() && (elapsed_ms as u64 / 5000) != (self.updated_ms as u64 / 5000) {
            log::info!(target: "perf", "scene update: {} models, {} figures, {} creatures, {} unit poses, {} effect poses",
                self.meshes.len(), self.characters.len(), self.creatures.len(), self.poses.len(), self.effect_poses.len());
        }
        let from_ms = std::mem::replace(&mut self.updated_ms, elapsed_ms);
        // A unit out of view keeps its animation going (its state, and the events its sounds come from) but is not
        // posed: posing every unit the server told of cost about 20 ms a frame in a starting zone.
        let far = self.models_end();
        let frustum = Frustum::new(view_projection(&self.camera, self.aspect.get(), WORLD_NEAR, far));
        // One whose shadow may fall into view is posed too.
        let shadow = self.shadow_fit(self.aspect.get());
        // The units by the animator that plays them (a figure's or a creature model's): a unit swaps its own state
        // into that animator to be posed, so the units of one animator are posed in turn, and the animators'
        // groups side by side.
        let mut groups: Vec<PoseGroup> = Vec::new();
        let mut group_of: HashMap<&str, Option<usize>> = HashMap::new();
        let mut fresh_poses = 0usize;
        for (key, c) in &mut self.characters {
            // A figure with no animator poses nothing, whatever creature model has its key.
            let index = c.animator.as_mut().map(|anim| {
                groups.push(PoseGroup { anim, figure: Some(c.attachments.as_slice()), jobs: Vec::new(), in_view: 0 });
                groups.len() - 1
            });
            group_of.insert(&**key, index);
        }
        for (key, anim) in &mut self.creatures {
            group_of.entry(&**key).or_insert_with(|| {
                groups.push(PoseGroup { anim, figure: None, jobs: Vec::new(), in_view: 0 });
                Some(groups.len() - 1)
            });
        }
        for (&unit, pose) in &mut self.poses {
            let Some(&Some(group)) = group_of.get(&*pose.key) else { continue };
            let scale = pose.world.x_axis.truncate().length();
            let (centre, radius) = match self.models.get(&pose.key) {
                Some(&Some(i)) => (pose.world.transform_point3(self.meshes[i].center), self.meshes[i].radius * scale),
                _ => (pose.world.transform_point3(Vec3::Y * FIGURE_CENTRE_Y), FIGURE_RADIUS * scale),
            };
            // Since its last step; a unit's first falls where its number puts it, so that those that came together
            // do not all fall due together.
            let every = pose_every(radius, (centre - eye).length());
            let since = pose.stepped_ms.map_or(f32::INFINITY, |at| elapsed_ms - at);
            let fresh = since >= every;
            let radius = radius * POSE_MARGIN;
            let in_view = (centre - eye).length() - radius <= far && frustum.intersects_sphere(centre, radius)
                || shadow.is_some_and(|fit| fit.casts(centre, radius));
            // The first pose is always made: the unit's attachment points are read from it.
            let posed = in_view || pose.acts || pose.skin.is_empty();
            groups[group].in_view += usize::from(posed);
            let fresh = fresh || pose.acts || pose.skin.is_empty();
            fresh_poses += usize::from(posed && fresh);
            // Its animation is stepped when it gets a new pose; out of view, every third frame, by turns.
            let steps = if posed { fresh } else { since >= STEP_UNSEEN_MS };
            groups[group].jobs.push(PoseJob { unit, pose, posed, fresh, steps });
        }
        groups.retain(|g| !g.jobs.is_empty());
        let hour = self.sky_time;
        let ctx = PoseContext {
            elapsed_ms,
            from_ms,
            hour,
            slot,
            eye,
            up,
            transitions: &self.transitions,
            bones: self.bones.as_ref(),
            held: &self.held,
        };
        let posed: usize = groups.iter().map(|g| g.in_view).sum();
        // All of it is independent of one another, so shared between threads. The largest groups first, then the models:
        // the threads take them in order.
        groups.sort_by_key(|g| std::cmp::Reverse(g.in_view));
        let mut work: Vec<PoseWork> = groups.into_iter().map(|g| PoseWork::Units(g, Vec::new())).collect();
        let mut animated = animated.into_iter().peekable();
        work.extend(self.meshes.iter_mut().enumerate().filter_map(|(i, pm)| {
            Some(PoseWork::Model(pm, animated.next_if(|&(at, _)| at == i)?.1))
        }));
        // The lamps a few at a time: one is soon played.
        let mut lamps = self.lamps.iter_mut().zip(lamps_due).filter_map(|(lamp, due)| due.then_some(lamp)).peekable();
        while lamps.peek().is_some() {
            work.push(PoseWork::Lamps(lamps.by_ref().take(LAMPS_A_PIECE).collect()));
        }
        // `OPENSTAR_POSE_THREADS=<n>` fixes the count whatever the number of units, to compare.
        static FORCED: std::sync::OnceLock<Option<usize>> = std::sync::OnceLock::new();
        let forced = *FORCED.get_or_init(|| std::env::var("OPENSTAR_POSE_THREADS").ok().and_then(|v| v.parse().ok()));
        let threads = forced.map_or_else(crate::workers::available, |n| n.clamp(1, 64));
        if crate::frame_profile::enabled() && (elapsed_ms as u64 / 5000) != (from_ms as u64 / 5000) {
            let ms = |i: usize| POSE_NS[i].swap(0, std::sync::atomic::Ordering::Relaxed) as f64 / 1e6;
            log::info!(
                target: "perf",
                "scene update: {posed} units posed ({fresh_poses} anew) on {threads} thread(s), {} models; over five seconds on all threads: steps {:.0} ms, poses {:.0} ms, skins {:.0} ms, models {:.0} ms",
                work.len(), ms(0), ms(1), ms(2), ms(3),
            );
        }
        crate::workers::for_each(&mut work, threads, |work| match work {
            PoseWork::Units(group, events) => group.run(&ctx, events),
            PoseWork::Model(pm, world) => {
                let timed = crate::frame_profile::enabled().then(std::time::Instant::now);
                pm.mesh.animate_textures(elapsed_ms, slot);
                let stride = pm.mesh.skin_stride;
                if let (Some(anim), Some(buf)) = (&pm.animator, &mut pm.mesh.skin_buffer) {
                    write_skin_buffer(buf, slot, stride, &anim.pose_facing(elapsed_ms, *world, eye, up));
                }
                pose_took(3, timed);
            }
            PoseWork::Lamps(lamps) => lamps.iter_mut().for_each(|lamp| lamp.play(elapsed_ms, hour)),
        });
        for work in work {
            if let PoseWork::Units(_, events) = work {
                self.events.extend(events);
            }
        }
        drop(span);
        let span = crate::frame_profile::span("    update: attached");
        self.place_attached();
        drop(span);
        let span = crate::frame_profile::span("    update: effects");
        for pose in self.effect_poses.values_mut() {
            write_skin_buffer(&mut pose.skin.buffer, slot, pose.skin.stride, &pose.matrices);
        }
        drop(span);
        let _span = crate::frame_profile::span("    update: skies");
        self.skies.animate(elapsed_ms, self.sky_time, up, slot);
    }

    /// Place the units that hang on another at its attachment point as it was just posed (`FUN_140459330`): the point's own
    /// turn is theirs, and so is its size, but for a rider's, who has their own on whatever they ride (`FUN_1405b5070`
    /// divides it by the platform's, `0x110c`). One whose unit is not there or lacks the point stays where it was.
    fn place_attached(&mut self) {
        let point = |w: &Self, parent: u32, id: u16| {
            let pose = w.poses.get(&parent)?;
            let figure = w.characters.get(&pose.key).and_then(|c| c.animator.as_ref());
            let anim = figure.or_else(|| w.creatures.get(&pose.key))?;
            Some(pose.world * anim.point(&pose.skin, id, (0, 0), [true; 2])?)
        };
        if let Some(at) = self.player_hangs.and_then(|(parent, id)| point(self, parent, id)) {
            self.player = Some(at_size(at, 1.0));
        }
        for i in 0..self.units.len() {
            let Some((parent, id)) = self.units[i].attached else { continue };
            let own = self.units[i].rides.then(|| self.units[i].world.x_axis.truncate().length());
            let place = point(self, parent, id).map(|at| own.map_or(at, |size| at_size(at, size)));
            let unit = self.units[i].unit;
            if let (Some(place), Some(pose)) = (place, self.poses.get_mut(&unit)) {
                pose.world = place;
            }
            if let Some(pose) = self.poses.get(&unit) {
                self.units[i].world = pose.world;
            }
        }
    }

    /// The light of the skies at the time of day, their fog, their dome's bands, the clouds' light, their models' places and
    /// their colour correction: the only place that sets them, as both the clock and the skies' weights change them. They
    /// add up as in the client ([`blend`], `spec/rules/weather.md` §4).
    pub(super) fn relight(&mut self) {
        if self.skies.shown.is_empty() {
            return;
        }
        let shown = &self.skies.shown;
        let skies: Vec<(&Sky, _)> = shown.iter().map(|s| (&*s.sky, s.weights)).collect();
        let sum = blend(&skies, self.skies.over, self.sky_time);
        (self.light, self.fog, self.gradient, self.cloud_light) = (sum.light, sum.fog, sum.dome, sum.clouds);
        // The cubes do not change over the day, so they are added up again only when the shares do.
        let parts = || shown.iter().zip(&sum.color_luts).filter(|p| *p.1 > 0.0);
        let made_of: Vec<(u32, f32)> = parts().map(|(s, &share)| (s.id, share)).collect();
        if made_of != self.lut_parts {
            let cubes: Vec<_> = parts().filter_map(|(s, &share)| Some((s.sky.color_lut.as_ref()?, share))).collect();
            self.color_lut = (!cubes.is_empty()).then(|| Arc::new(ColorLut::composite(&cubes)));
            self.lut_parts = made_of;
        }
        self.skies.place(self.sky_time, &sum.models);
    }

    pub(super) fn color_lut(&self) -> Option<&Arc<ColorLut>> {
        self.color_lut.as_ref()
    }

    pub(super) fn post_process(&self) -> PostProcess {
        self.light.post
    }
}

/// The place `at` for something of `size`, whatever the size of what has the place.
fn at_size(at: Mat4, size: f32) -> Mat4 {
    let axis = |v: glam::Vec4| (v.truncate().normalize_or_zero() * size).extend(0.0);
    Mat4::from_cols(axis(at.x_axis), axis(at.y_axis), axis(at.z_axis), at.w_axis)
}

/// The place that tells what room something standing at `world` is in: a little over its feet, which are on the floor.
fn over_feet(world: Mat4) -> Vec3 {
    world.w_axis.truncate() + Vec3::Y
}

/// The model time each of a unit's sequences is at, at scene time `now_ms`, and its weight, oldest first.
fn shares(layers: &[Layer], now_ms: f32) -> Vec<crate::particles::Layer> {
    layers.iter().map(|l| (l.clip.track_time(now_ms), l.weight(now_ms))).collect()
}

/// What posing a unit reads besides its own state.
struct PoseContext<'a> {
    elapsed_ms: f32,
    from_ms: f32,
    /// The time of day, s.
    hour: u32,
    slot: usize,
    eye: Vec3,
    up: Vec3,
    transitions: &'a HashMap<(u16, u16), u16>,
    bones: Option<&'a BonePriorities>,
    held: &'a HashMap<Arc<str>, HeldSet>,
}

/// Where the posing's time goes, summed over its threads (ns), for the frame profile: stepping the animations,
/// working poses out, writing skins, and the models that are not units.
static POSE_NS: [std::sync::atomic::AtomicU64; 4] = [const { std::sync::atomic::AtomicU64::new(0) }; 4];

/// Add the time since `from` to part `part` of [`POSE_NS`], when profiling.
fn pose_took(part: usize, from: Option<std::time::Instant>) {
    if let Some(from) = from {
        POSE_NS[part].fetch_add(from.elapsed().as_nanos() as u64, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A unit to animate, and whether to pose it too (it is in view, or has never been posed).
struct PoseJob<'a> {
    unit: u32,
    pose: &'a mut UnitPose,
    posed: bool,
    /// Whether the pose is worked out anew this frame; else the one it has is written again ([`pose_every`]).
    fresh: bool,
    /// Whether its animation is stepped this frame: what plays is chosen and its events heard, from the last step on.
    steps: bool,
}

/// A piece of [`WorldView::update`]'s posing.
enum PoseWork<'a> {
    /// The units of one animator, and the (unit, model event)s they came to.
    Units(PoseGroup<'a>, Vec<(u32, ModelCue)>),
    /// A model as its placements share it, and the one its billboard bones face from.
    Model(&'a mut PropMesh, Mat4),
    /// Some of the lamps to play.
    Lamps(Vec<&'a mut Lamp>),
}

/// How many lamps one piece of the posing plays.
const LAMPS_A_PIECE: usize = 16;

/// The units one animator plays: a figure's, with the figure's pieces, or a creature model's, whose units each
/// name the items they hold.
struct PoseGroup<'a> {
    anim: &'a mut Animator,
    figure: Option<&'a [Attachment]>,
    jobs: Vec<PoseJob<'a>>,
    in_view: usize,
}

impl PoseGroup<'_> {
    /// Each unit's own pose: its play state swapped into the animator for the play, advance and pose. A one-shot
    /// plays first (its transition row, if any, before it), or again over the loop for a replay. `events` gets
    /// the (unit, model event)s its sequences came to.
    fn run(&mut self, ctx: &PoseContext, events: &mut Vec<(u32, ModelCue)>) {
        let (elapsed_ms, slot) = (ctx.elapsed_ms, ctx.slot);
        let anim = &mut *self.anim;
        for PoseJob { unit, pose, posed, fresh, steps } in &mut self.jobs {
            let unit = *unit;
            let timed = crate::frame_profile::enabled().then(std::time::Instant::now);
            if !*steps {
                // The pose it has, into this frame's copy of the skin, until every copy has it.
                if *posed && usize::from(pose.written) < crate::scene::FRAMES_IN_FLIGHT {
                    pose.written += 1;
                    let body_skin = std::mem::take(&mut pose.skin);
                    let attachments = self.figure.unwrap_or_else(|| {
                        let held = pose.held.as_ref().and_then(|k| ctx.held.get(k));
                        held.map_or(&[][..], |h| h.attachments.as_slice())
                    });
                    let sheathed = pose.state.actions.weapon.sheathed();
                    if let Some(body) = &mut pose.body {
                        write_skin_buffer(&mut body.buffer, slot, body.stride, &body_skin);
                    }
                    for (att, piece) in attachments.iter().zip(&mut pose.pieces) {
                        if let Some(piece) = piece {
                            write_skin_buffer(&mut piece.buffer, slot, piece.stride, &att.pose(&body_skin, sheathed));
                        }
                    }
                    pose.skin = body_skin;
                    pose_took(2, timed);
                }
                continue;
            }
            // Its first step is put back by a part of the longest wait, by its number.
            let first = elapsed_ms - (unit % 16) as f32 * (STEP_UNSEEN_MS / 16.0);
            let from_ms = pose.stepped_ms.replace(if pose.stepped_ms.is_some() { elapsed_ms } else { first }).unwrap_or(ctx.from_ms);
            let attachments = self.figure.unwrap_or_else(|| {
                let held = pose.held.as_ref().and_then(|k| ctx.held.get(k));
                held.map_or(&[][..], |h| h.attachments.as_slice())
            });
            anim.swap_state(&mut pose.state);
            anim.follow_hour(ctx.hour, elapsed_ms, pose.skin.is_empty());
            if let Some(bones) = ctx.bones {
                anim.tell_weapon(&pose.weapon, elapsed_ms, bones);
            }
            anim.turn(&pose.turn, elapsed_ms, ctx.bones);
            let dead = !pose.death.is_empty();
            match pose.one_shot.take() {
                // A unit first drawn dead lies there; one that dies plays it.
                _ if dead => {
                    if let (true, Some(bones)) = (pose.was_dead != Some(true), ctx.bones) {
                        anim.die(&pose.death, elapsed_ms as u32 as u16, elapsed_ms, pose.was_dead.is_none(), bones);
                        pose.was_dead = Some(true);
                    }
                }
                Some((one_shot, true)) => {
                    anim.interject(&one_shot, &pose.sequences, elapsed_ms);
                }
                one_shot => {
                    let lead_in = one_shot.and_then(|(ids, _)| ids.into_iter().find(|&id| anim.sequence(id).is_some()));
                    anim.play(&pose.sequences, elapsed_ms, ctx.transitions, lead_in, pose.blend_ms);
                }
            }
            if !dead {
                pose.was_dead = Some(false);
            }
            anim.advance_hearing(from_ms, elapsed_ms, |event| events.push((unit, event)));
            pose_took(0, timed);
            if !*posed {
                anim.swap_state(&mut pose.state);
                continue;
            }
            let timed = crate::frame_profile::enabled().then(std::time::Instant::now);
            // Each frame in flight has its own copy of the skin: a pose that is kept is still written to this one's.
            let mut body_skin = if *fresh { anim.pose(elapsed_ms) } else { std::mem::take(&mut pose.skin) };
            anim.swap_state(&mut pose.state);
            pose_took(1, timed);
            let timed = crate::frame_profile::enabled().then(std::time::Instant::now);
            let sheathed = pose.state.actions.weapon.sheathed();
            // A kept pose has its billboard bones turned already.
            if anim.full_matrices && *fresh {
                billboard_bones(&mut body_skin, &anim.bones, pose.world, ctx.eye, ctx.up);
            }
            if let Some(body) = &mut pose.body {
                write_skin_buffer(&mut body.buffer, slot, body.stride, &body_skin);
            }
            for (att, piece) in attachments.iter().zip(&mut pose.pieces) {
                if let Some(piece) = piece {
                    write_skin_buffer(&mut piece.buffer, slot, piece.stride, &att.pose(&body_skin, sheathed));
                }
            }
            pose.skin = body_skin;
            pose.written = 1;
            pose_took(2, timed);
        }
    }
}

#[cfg(test)]
mod pose_every_tests {
    use super::{pose_every, POSE_FAR_MS, POSE_MID, POSE_MID_MS, POSE_NEAR};

    #[test]
    fn a_unit_is_posed_less_often_the_smaller_it_shows() {
        // A figure's sphere of 2 m: every frame up to 30 m, 30 times a second to 80 m, 15 times past that.
        assert_eq!(pose_every(2.0, 2.0 * POSE_NEAR), 0.0);
        assert_eq!(pose_every(2.0, 2.0 * POSE_NEAR + 1.0), POSE_MID_MS);
        assert_eq!(pose_every(2.0, 2.0 * POSE_MID), POSE_MID_MS);
        assert_eq!(pose_every(2.0, 2.0 * POSE_MID + 1.0), POSE_FAR_MS);
        // A large creature as far off still shows large, and is posed every frame.
        assert_eq!(pose_every(12.0, 100.0), 0.0);
    }
}

/// A tile's terrain bounding sphere (its vertices are in world space).
/// A cell of the land for the horizon: its place in the map, the ball about its ground, and what the horizon takes
/// of it.
struct LandCell {
    at: (i32, i32),
    middle: Vec3,
    radius: f32,
    cell: crate::horizon::Cell,
}

/// A tile's land as the horizon takes it: each cell's least and greatest height, whether it is whole, and the
/// stretches of the tile's curtains that lie over it.
fn land_cells(tile: &LoadedTile) -> Vec<LandCell> {
    let first = (i32::from(tile.id.0) * 16, i32::from(tile.id.1) * 16);
    let mut cells = HashMap::new();
    for cell in &tile.area.cells {
        // The 17 × 17 the land is drawn from, without the border (`FUN_14037d790`); the middles of its quads lie
        // between their corners.
        let own = (0..=16).flat_map(|z| (0..=16).filter_map(move |x| cell.vertex_height(x, z)));
        let (low, high) = own.fold((f32::MAX, f32::MIN), |(low, high), y| (low.min(y), high.max(y)));
        if low > high {
            continue;
        }
        let whole = !(0..16).any(|z| (0..16).any(|x| cell.quad_is_hole(x, z)));
        let at = (first.0 + i32::from(cell.x), first.1 + i32::from(cell.z));
        cells.insert(at, crate::horizon::Cell { low, high, whole, curtains: Vec::new() });
    }
    // A curtain that crosses tiles is in each one's file: each takes the stretches over its own cells.
    for curtain in &tile.area.curtains {
        for (at, stretch) in crate::horizon::stretches(&curtain.points) {
            if let Some(cell) = cells.get_mut(&at) {
                cell.curtains.push(stretch);
            }
        }
    }
    let land = cells.into_iter().map(|(at, cell)| {
        let x = ((at.0 - crate::horizon::ORIGIN) as f32 + 0.5) * crate::horizon::CELL;
        let z = ((at.1 - crate::horizon::ORIGIN) as f32 + 0.5) * crate::horizon::CELL;
        let middle = Vec3::new(x, (cell.low + cell.high) * 0.5, z);
        let radius = Vec3::new(crate::horizon::CELL, cell.high - cell.low, crate::horizon::CELL).length() * 0.5;
        LandCell { at, middle, radius, cell }
    });
    land.collect()
}

fn terrain_bounds(tile: &LoadedTile) -> (Vec3, f32) {
    let mut min = Vec3::splat(f32::MAX);
    let mut max = Vec3::splat(f32::MIN);
    for v in &tile.terrain.vertices {
        let p = Vec3::from_array(v.position);
        min = min.min(p);
        max = max.max(p);
    }
    if min.x > max.x {
        return (Vec3::ZERO, f32::MAX);
    }
    ((min + max) * 0.5, (max - min).length() * 0.5)
}

impl Scene {
    /// Upload the ground layers `tile` names that no tile brought before.
    fn upload_ground(&mut self, tile: &LoadedTile) {
        for layer in &tile.layers {
            if self.world.as_ref().is_none_or(|w| w.ground.contains_key(&layer.id)) {
                continue;
            }
            let upload = |map: &Option<openstar_vfs::tex::Levels>| {
                let upload = |map| {
                    GpuImage::upload(&self.device, &self.allocator, self.queue, self.command_pool, map, "world.ground")
                };
                map.as_ref().map(upload).transpose()
            };
            // One there was no memory for is tried again with the next tile that has it.
            let maps = upload(&layer.colour).and_then(|colour| match upload(&layer.normal) {
                Ok(normal) => Ok([colour, normal]),
                Err(e) => {
                    destroy_image(&self.device, &self.allocator, colour);
                    Err(e)
                }
            });
            match (maps, &mut self.world) {
                (Ok(maps), Some(w)) => {
                    w.ground.insert(layer.id, GroundTexture { maps, surface: layer.surface });
                }
                (Err(e), _) => crate::gpu_memory::log_failure("world: ground layer", &layer.id.to_string(), &e),
                _ => {}
            }
        }
    }

    /// Upload a tile's terrain as one static mesh in world space, drawn
    /// opaque through the shader's terrain path (`scene.wgsl`, `light_dir.w`
    /// = 3), one draw per cell. Set 2 carries the cell's four layer colour
    /// maps (images 0..3) and normal maps (4..7), the tile's blend and colour
    /// map atlases (8, 9) and the layers' constants ([`MaterialUniform::set_land_layer`]);
    /// each distinct set of four layers in the tile gets one set.
    fn build_terrain(&mut self, tile: &LoadedTile) -> Result<Mesh> {
        let terrain = &tile.terrain;
        let mut combos: Vec<[u32; 4]> = Vec::new();
        for cell in &terrain.cells {
            if !combos.contains(&cell.layers) {
                combos.push(cell.layers);
            }
        }
        let pool = self.model_pool(combos.len() as u32).ok_or_else(|| anyhow!("no descriptor pool"))?;
        self.build_terrain_mesh(tile, &combos, pool)
            .map(|mesh| Mesh { pool: Some(pool), ..mesh })
            .inspect_err(|_| unsafe { self.device.destroy_descriptor_pool(pool, None) })
    }

    /// [`Scene::build_terrain`]'s mesh, with the sets of the tile's `combos` of layers from `pool`.
    fn build_terrain_mesh(&self, tile: &LoadedTile, combos: &[[u32; 4]], pool: vk::DescriptorPool) -> Result<Mesh> {
        let terrain = &tile.terrain;
        let shared = self.shared_sets();
        let (device, allocator) = (&self.device, &self.allocator);
        let mut making = Making::new(device, allocator, None);
        let w = self.world.as_ref().ok_or_else(|| anyhow!("no world"))?;

        let side = world::TILE_MAP_SIDE as u32;
        let upload = |rgba: &[u8], name: &str| {
            GpuImage::upload_rgba(device, allocator, self.queue, self.command_pool, side, side, rgba, name)
        };
        for (rgba, name) in [(&tile.maps.blend, "world.blend"), (&tile.maps.colour, "world.colour")] {
            making.images.push(upload(rgba, name)?);
        }

        let mut uniforms = vec![0u8; combos.len() * MATERIAL_UNIFORM_STRIDE];
        let mut sets = Vec::with_capacity(combos.len());
        for (i, combo) in combos.iter().enumerate() {
            let mut views = [shared.white_view; MATERIAL_VIEWS];
            let mut material = MaterialUniform::LEGACY;
            for (k, id) in combo.iter().enumerate() {
                let Some(g) = w.ground.get(id) else { continue };
                for (at, map) in g.maps.iter().enumerate() {
                    if let Some(map) = map {
                        views[at * 4 + k] = map.view;
                    }
                }
                material.set_land_layer(k, &g.surface, g.maps[1].is_some());
            }
            views[8] = making.images[0].view;
            views[9] = making.images[1].view;
            let offset = i * MATERIAL_UNIFORM_STRIDE;
            let bytes = bytemuck_cast(std::slice::from_ref(&material));
            uniforms[offset..offset + bytes.len()].copy_from_slice(bytes);
            sets.push((offset, views));
        }
        making.buffers.push(upload_buffer(
            device, allocator, &uniforms, vk::BufferUsageFlags::UNIFORM_BUFFER, "world.terrain.material",
        )?);
        let constants = making.buffers[0].buffer;
        let sets: Vec<vk::DescriptorSet> = sets
            .into_iter()
            .map(|(offset, views)| {
                allocate_material_set(device, pool, shared.material_set_layout, constants, offset as u64, views)
            })
            .collect::<Result<_>>()?;

        making.buffers.push(device_buffer(
            device, allocator, self.command_pool, bytemuck_cast(&tile.gpu_vertices.0),
            vk::BufferUsageFlags::VERTEX_BUFFER, "world.terrain.vertices",
        )?);
        making.buffers.push(device_buffer(
            device, allocator, self.command_pool, bytemuck_cast(&terrain.indices), vk::BufferUsageFlags::INDEX_BUFFER,
            "world.terrain.indices",
        )?);
        let draws = terrain
            .cells
            .iter()
            .map(|cell| DrawCall {
                first_index: cell.first_index,
                index_count: cell.index_count,
                vertex_offset: 0,
                descriptor_set: shared.white_set,
                params: [0.0; 4],
                glow: [0.0; 2],
                uv_scale: 1.0,
                two_sided: false,
                submesh: 0,
                decal: false,
                skin: None,
                material_set: sets[combos.iter().position(|c| *c == cell.layers).unwrap_or(0)],
                layered: false,
            })
            .collect();
        let cells = terrain.cells.iter().map(|cell| super::shadow_pass::cell_sphere(terrain, cell)).collect();
        let [material_buffer, vertex_buffer, index_buffer] = std::array::from_fn(|_| making.buffers.remove(0));
        Ok(Mesh {
            vertex_buffer,
            index_buffer,
            textures: std::mem::take(&mut making.images),
            shared: Vec::new(),
            lacks: false,
            pool: None,
            opaque_draws: draws,
            alpha_draws: Vec::new(),
            additive_draws: Vec::new(),
            modulate_draws: Vec::new(),
            shadow_draws: super::shadow_pass::terrain_casters(terrain),
            billboard: false,
            anchor: Vec3::ZERO,
            rotation: Mat4::IDENTITY,
            tint: Vec4::ONE,
            skin_set: shared.identity_skin_set,
            skin_buffer: None,
            skin_stride: 0,
            material_buffer: Some(material_buffer),
            material_stride: 0,
            texture_animators: Vec::new(),
            dome: false,
            terrain: true,
            far_land: false,
            cells,
        })
    }
}

/// The colour the client multiplies the minimap's tiles by (`FUN_1406be680`, `spec/rules/minimap-window.md` §4): the
/// square root of the sky's light on what faces straight up, or of a grey when that is next to none.
/// **PROVISIONAL**: the vector the client adds to the harmonics (`+0x90` of the frame's lighting) is taken to be the
/// light's colour, which stands before the sun's own (`+0xa0`).
fn minimap_tint(light: &ModelLighting) -> [f32; 3] {
    let sh = openstar_vfs::sky::evaluate_sh(&light.sh, [0.0, 1.0, 0.0]);
    let mut c: [f32; 3] = std::array::from_fn(|i| sh[i] + light.light_colour[i]);
    if c.iter().map(|v| v * v).sum::<f32>() <= 0.0289 {
        c = [0.4; 3];
    }
    c.map(|v| v.max(0.0).sqrt())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shapes_boxes_leave_the_nearest_crossing_as_it_is() {
        // A hundred slats one behind the other across the ray, in an order that is not theirs along it.
        let (mut positions, mut indices) = (Vec::new(), Vec::new());
        for i in 0..100u32 {
            let z = ((i * 37) % 100) as f32 + 5.0;
            let first = positions.len() as u32;
            positions.extend([Vec3::new(-1.0, -1.0, z), Vec3::new(1.0, -1.0, z), Vec3::new(0.0, 1.0, z)]);
            indices.extend([first, first + 1, first + 2]);
        }
        let shape = PickShape::of(positions.clone(), indices.clone());
        assert_eq!(shape.groups.len(), 4);
        for (o, d) in [
            (Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 200.0)),
            (Vec3::new(0.2, -0.3, 150.0), Vec3::new(0.0, 0.1, -120.0)),
            (Vec3::new(0.0, 0.0, 40.5), Vec3::new(0.3, 0.0, 30.0)),
            (Vec3::new(5.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 200.0)),
        ] {
            assert_eq!(shape.hit(o, d), triangle_hit(&positions, &indices, o, d), "{o} {d}");
        }
        // The first crossing is no nearer than where the ray enters the box, and outside it there is none.
        let (o, d) = (Vec3::ZERO, Vec3::new(0.0, 0.0, 200.0));
        assert_eq!((shape.entry(o, d), shape.hit(o, d)), (Some(0.025), Some(0.025)));
        assert_eq!(shape.entry(Vec3::new(5.0, 0.0, 0.0), d), None);
    }

    #[test]
    fn the_minimap_takes_the_skys_light_from_above() {
        let light = |ambient: f32, light_colour: [f32; 3]| ModelLighting {
            sh: std::array::from_fn(|i| if i == 0 { [ambient / 0.282_094_8; 3] } else { [0.0; 3] }),
            dome_sh: [[0.0; 3]; SH_COEFFICIENTS],
            light_dir: [0.0, 1.0, 0.0],
            light_colour,
            sun_colour: [0.0; 3],
            post: PostProcess::NEUTRAL,
        };
        let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-4);
        assert!(near(minimap_tint(&light(0.25, [0.0; 3])), [0.5; 3]));
        assert!(near(minimap_tint(&light(0.25, [0.11, 0.0, 0.39])), [0.6, 0.5, 0.8]));
        // Darker than 0.17 all told is a grey.
        assert!(near(minimap_tint(&light(0.05, [0.0; 3])), [0.4f32.sqrt(); 3]));
        assert!(!near(minimap_tint(&light(0.1, [0.0; 3])), [0.4f32.sqrt(); 3]));
    }
}
