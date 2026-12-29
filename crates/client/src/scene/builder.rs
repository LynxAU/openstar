//! The world's models, terrain, figures and held items, made into meshes on a thread of their own.
//!
//! Making one is a single piece of work: the vertices are laid out, buffers and images are created and filled, the
//! descriptor sets written, and for a model its animator, picking shape and render states read. On the main thread
//! that was 5 to 10 ms a streamed model and 4 to 14 a figure, whatever a frame was allowed for it, as a piece cannot
//! be cut short. Here the main thread only orders it ([`Builder::order`]) and takes what was made
//! ([`Builder::next`]): the mesh, and the batch of uploads that fills it, which it hands to the next frame's
//! submit ([`upload::hand_over`]) before it draws with the mesh.
//!
//! The thread touches nothing of the scene but what it is handed: the device (creating objects on one needs no
//! lock), the allocator, the world's texture cache and its ground layers behind theirs, and a descriptor pool it
//! makes for each thing.
//! Its uploads are recorded apart ([`upload::apart`]). A texture it puts in the cache is the main thread's to draw
//! with once that has the batch ([`PathCache::unsent`]).
//!
//! `OPENSTAR_UPLOAD_THREAD=0` makes everything on the calling thread as it is ordered, to compare.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::thread::JoinHandle;

use super::world_view::{figure_sets, land_cells, sets_needed, terrain_bounds, Ground, GroundTexture, HeldSet, LandCell, PickShape};
use super::*;
use crate::costume::Piece;
use crate::particles::MeshStates;
use crate::world::{DecodedTextures, LoadedModel, LoadedTile, TileId};

/// Something to make.
pub(super) enum Job {
    /// A streamed prop model, a creature's or a building's sector ([`Scene::world_add_model`]).
    Model(Box<LoadedModel>),
    /// A humanoid's figure under `key`, its atlases from the mips `first_levels` ([`Scene::world_add_character`]).
    Figure {
        key: String,
        costume: Box<Costume>,
        textures: DecodedTextures,
        animator: Box<FigureAnimator>,
        first_levels: [usize; 2],
    },
    /// The items a creature of model key `model` holds, under `key`, with that model's attachment `points` and how
    /// many `bones` it has ([`Scene::world_add_held`]).
    Held {
        key: String,
        model: String,
        pieces: Vec<Piece>,
        textures: DecodedTextures,
        points: HashMap<u16, Anchor>,
        bones: usize,
    },
    /// A streamed tile's terrain, and the ground layers it is drawn with that the world does not hold yet
    /// ([`Scene::world_add_tile`]).
    Tile(Box<LoadedTile>),
}

/// A job with what of the scene it is made with: the sets every mesh draws on, the world's textures and its ground
/// layers.
pub(super) struct Order {
    pub job: Job,
    pub sets: SharedSets,
    pub cache: Arc<Locked<TextureCache>>,
    pub ground: Arc<Locked<Ground>>,
}

/// What became of a [`Job`].
pub(super) enum Made {
    Model(Box<LoadedModel>, Box<MadeModel>),
    Figure { key: String, figure: Result<Box<Character>> },
    Held { key: String, set: HeldSet, missed: bool },
    /// The terrain of tile `id`; `None` where it has none or it could not be made.
    Tile { id: TileId, terrain: Option<Box<MadeTerrain>> },
    /// Nothing: the world was left before its turn came.
    Left,
}

/// A model's mesh and what is read from the model beside it.
#[derive(Default)]
pub(super) struct MadeModel {
    /// There was no pool for its sets.
    pub no_pool: bool,
    /// The mesh, with its pool; `None` when it could not be made or the model shows nothing.
    pub mesh: Option<Mesh>,
    /// It goes without something for want of memory.
    pub missed: bool,
    pub animator: Option<PropAnimator>,
    /// Its triangles, for picking; a sector has none.
    pub shape: Option<Arc<PickShape>>,
    /// A prop's render states and what plays them.
    pub states: Option<(MeshStates, PropPlay)>,
    /// The animator of a creature that is only a camera.
    pub camera: Option<Animator>,
    /// What each unit of a skinned creature plays its own sequences on, and its render states.
    pub creature: Option<(Animator, Option<MeshStates>)>,
}

/// A tile's terrain as one mesh, with the land a cell at a time for the horizon and its bounding sphere.
pub(super) struct MadeTerrain {
    pub mesh: Mesh,
    pub cells: Vec<LandCell>,
    pub bounds: (Vec3, f32),
}

/// What was made, the uploads that fill it, and the textures of the cache the main thread has the uploads of with
/// them ([`PathCache::sent`]).
pub(super) struct Done {
    pub made: Made,
    pub batch: Option<upload::Batch>,
    pub sent: Vec<String>,
}

/// The device as a thread of its own holds it.
struct Hands {
    device: ash::Device,
    allocator: Arc<Mutex<Allocator>>,
    queue: vk::Queue,
    command_pool: vk::CommandPool,
    start: Instant,
}

impl Hands {
    /// Make `order`'s job on this thread, or nothing when the world was `left`.
    fn make(&self, order: Order, left: bool) -> Done {
        let Order { job, sets, cache, ground } = order;
        let (device, allocator) = (&self.device, &self.allocator);
        let maker = Maker { device, allocator, queue: self.queue, command_pool: self.command_pool, sets, start: self.start };
        let made = if left { Made::Left } else { maker.make(job, &cache, &ground) };
        let batch = upload::take_apart(device);
        let sent = if upload::is_apart() { cache.borrow().unsent() } else { Vec::new() };
        Done { made, batch, sent }
    }
}

/// Where the world's meshes are made.
pub(super) struct Builder {
    /// To the thread; `None` without one.
    orders: Option<Sender<Order>>,
    /// From it; locked only for the scene to be shared between threads, as one thread takes from it.
    done: Mutex<Receiver<Done>>,
    /// What was made on the calling thread, or taken from the other while waiting for it.
    ready: VecDeque<Done>,
    /// How many orders the thread has that have not come back.
    ordered: usize,
    /// The world was left: what is still ordered is not to be made.
    left: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
    hands: Hands,
}

impl Builder {
    /// A builder for `device`, recording its uploads in pools of queue family `family`. `command_pool` is the main
    /// thread's, for what is made there.
    pub fn new(
        device: &ash::Device,
        allocator: &Arc<Mutex<Allocator>>,
        queue: vk::Queue,
        command_pool: vk::CommandPool,
        family: u32,
        start: Instant,
    ) -> Builder {
        let hands = |command_pool| Hands { device: device.clone(), allocator: allocator.clone(), queue, command_pool, start };
        let (to_thread, orders) = channel::<Order>();
        let (to_main, done) = channel::<Done>();
        let left = Arc::new(AtomicBool::new(false));
        let wanted = std::env::var("OPENSTAR_UPLOAD_THREAD").map_or(true, |v| v != "0");
        let thread = wanted.then(|| {
            // The pool is unused where uploads are recorded apart.
            let (own, left) = (hands(vk::CommandPool::null()), left.clone());
            std::thread::Builder::new().name("scene-upload".into()).spawn(move || {
                upload::apart(family);
                for order in orders {
                    if to_main.send(own.make(order, left.load(Ordering::Relaxed))).is_err() {
                        break;
                    }
                }
            })
        });
        let thread = thread.and_then(|spawned| spawned.map_err(|e| log::warn!("scene: no upload thread: {e}")).ok());
        let orders = thread.is_some().then_some(to_thread);
        Builder { orders, done: Mutex::new(done), ready: VecDeque::new(), ordered: 0, left, thread, hands: hands(command_pool) }
    }

    /// Have `order` made: on the thread, or here and now without one.
    pub fn order(&mut self, order: Order) {
        let order = match &self.orders {
            Some(orders) => match orders.send(order) {
                Ok(()) => {
                    self.ordered += 1;
                    return;
                }
                // The thread is gone.
                Err(back) => {
                    self.orders = None;
                    back.0
                }
            },
            None => order,
        };
        self.ready.push_back(self.hands.make(order, false));
    }

    /// Something that needed no making, to come out in its turn.
    pub fn push(&mut self, made: Made) {
        self.ready.push_back(Done { made, batch: None, sent: Vec::new() });
    }

    /// The next thing made, if any is.
    pub fn next(&mut self) -> Option<Done> {
        if let Some(done) = self.ready.pop_front() {
            return Some(done);
        }
        match self.done.get_mut().ok()?.try_recv() {
            Ok(done) => {
                self.ordered -= 1;
                Some(done)
            }
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                if std::mem::take(&mut self.ordered) > 0 {
                    log::error!("scene: the upload thread is gone with what it was making; the rest is made here");
                }
                self.orders = None;
                None
            }
        }
    }

    /// The world is left: wait for the thread to be through with its orders, making no more than the one it is at, and
    /// return all that was made and not taken.
    pub fn leave(&mut self) -> Vec<Done> {
        self.left.store(true, Ordering::Relaxed);
        let mut all: Vec<Done> = self.ready.drain(..).collect();
        while self.ordered > 0 {
            match self.done.get_mut().map_err(|_| ()).and_then(|done| done.recv().map_err(|_| ())) {
                Ok(done) => {
                    self.ordered -= 1;
                    all.push(done);
                }
                // It is gone, with what it had.
                Err(_) => {
                    (self.ordered, self.orders) = (0, None);
                }
            }
        }
        self.left.store(false, Ordering::Relaxed);
        all
    }
}

impl Drop for Builder {
    fn drop(&mut self) {
        self.orders = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// `mesh` as the owner of the `pool` its sets are from, which goes at once when it could not be made (logged, as
/// `what` of the kind `kind`).
pub(super) fn own_pool(
    device: &ash::Device, mesh: Result<Mesh>, pool: vk::DescriptorPool, kind: &'static str, what: &str,
) -> Option<Mesh> {
    match mesh {
        Ok(mut mesh) => {
            mesh.pool = Some(pool);
            Some(mesh)
        }
        Err(e) => {
            unsafe { device.destroy_descriptor_pool(pool, None) };
            gpu_memory::log_failure(kind, what, &e);
            None
        }
    }
}

impl Maker<'_> {
    fn make(&self, job: Job, cache: &Locked<TextureCache>, ground: &Locked<Ground>) -> Made {
        match job {
            Job::Tile(tile) => {
                self.ground(&tile, ground);
                let terrain = (!tile.terrain.indices.is_empty()).then(|| self.terrain(&tile, ground)).and_then(|mesh| {
                    let id = format!("{:02x}{:02x}", tile.id.1, tile.id.0);
                    let mesh = mesh.inspect_err(|e| gpu_memory::log_failure("world: terrain of tile", &id, e)).ok()?;
                    Some(Box::new(MadeTerrain { mesh, cells: land_cells(&tile), bounds: terrain_bounds(&tile) }))
                });
                Made::Tile { id: tile.id, terrain }
            }
            Job::Model(loaded) => {
                let made = Box::new(self.model(&loaded, cache));
                Made::Model(loaded, made)
            }
            Job::Figure { key, costume, textures, animator, first_levels } => {
                let figure = create_descriptor_pool(self.device, figure_sets(&costume)).and_then(|pool| {
                    let fs = Some(&textures as &dyn TextureSource);
                    self.build_character(&costume, fs, pool, Some(*animator), LayeredMaterials::All, Some(cache), first_levels)
                        .map(Box::new)
                        .inspect_err(|_| unsafe { self.device.destroy_descriptor_pool(pool, None) })
                });
                Made::Figure { key, figure }
            }
            Job::Held { key, model, pieces, textures, points, bones } => {
                let (set, missed) = self.held(&key, &model, &pieces, &textures, &points, bones, cache);
                Made::Held { key, set, missed }
            }
        }
    }

    /// A streamed model's mesh (its textures were decoded on the streamer's thread) and what else is read from it.
    fn model(&self, loaded: &LoadedModel, cache: &Locked<TextureCache>) -> MadeModel {
        let Some(model) = &loaded.model else { return MadeModel::default() };
        let pool = match create_descriptor_pool(self.device, sets_needed(model)) {
            Ok(pool) => pool,
            Err(e) => {
                gpu_memory::log_failure("world:", "descriptor pool", &e);
                return MadeModel { no_pool: true, ..Default::default() };
            }
        };
        // A creature bound to its root alone, as the drops on the ground are, moves with it and has its points.
        let creature = loaded.path.starts_with(crate::entities::MODEL_KEY_PREFIX);
        let animator = match creature {
            true => PropAnimator::of_creature(model).filter(|_| !model.bones.is_empty()),
            false => PropAnimator::new(model).filter(|_| is_skinned(model)),
        };
        let pose = animator.as_ref().map(|a| a.pose(0.0));
        let layered = if loaded.sector { LayeredMaterials::Structure } else { LayeredMaterials::All };
        let mesh = build_mesh(
            self.device, self.allocator, self.queue, self.command_pool, pool, &self.sets, model,
            Some(&loaded.textures as &dyn TextureSource), false, Mat4::IDENTITY, Vec4::ONE,
            pose.as_deref(), None, layered, Some(cache),
        );
        let missed = mesh.as_ref().map_or_else(gpu_memory::is_shortage, |m| m.lacks);
        let mesh = match mesh {
            // Nothing to draw, as a camera alone.
            Err(_) if model.submeshes.is_empty() => {
                unsafe { self.device.destroy_descriptor_pool(pool, None) };
                None
            }
            mesh => own_pool(self.device, mesh, pool, "world: model", &loaded.path),
        };
        let mut made = MadeModel { missed, ..Default::default() };
        // A creature that is only a camera, as a cinematic's can be: nothing of it is drawn.
        if creature && model.submeshes.is_empty() && !model.cameras.is_empty() {
            made.camera = Animator::new(model);
        }
        let Some(mesh) = mesh else { return made };
        if !(creature || loaded.sector) {
            made.states = MeshStates::of_unit(model).map(|states| (states, PropPlay::of(model).unwrap_or_default()));
        }
        if !loaded.sector {
            made.shape = Some(Arc::new(PickShape::new(model)));
        }
        // A creature's units each play their own sequences, posed as its shared idle is.
        if creature && animator.is_some() && mesh.skin_buffer.is_some() {
            if let Some(mut anim) = Animator::new(model) {
                anim.full_matrices = true;
                made.creature = Some((anim, MeshStates::of_unit(model)));
            }
        }
        (made.mesh, made.animator) = (Some(mesh), animator);
        made
    }

    /// The item models `pieces` of a creature, each held at its attachment point among the creature's `points`; one
    /// the creature lacks is left out, as a figure's is. Also whether something of it goes without memory.
    #[allow(clippy::too_many_arguments)]
    fn held(
        &self,
        key: &str,
        model: &str,
        pieces: &[Piece],
        fs: &dyn TextureSource,
        points: &HashMap<u16, Anchor>,
        bones: usize,
        cache: &Locked<TextureCache>,
    ) -> (HeldSet, bool) {
        let (mut missed, device) = (false, self.device);
        let mut set = HeldSet {
            attachments: Vec::new(),
            points: HashMap::new(),
            states: HashMap::new(),
            objects: HashMap::new(),
            pool: vk::DescriptorPool::null(),
        };
        set.pool = match create_descriptor_pool(device, pieces.iter().map(|p| sets_needed(&p.model)).sum::<u32>() + 1) {
            Ok(pool) => pool,
            Err(e) => {
                log::warn!("world: held items {key}: {e}");
                return (set, false);
            }
        };
        let body_skin0 = vec![Mat4::IDENTITY; bones];
        let now_ms = self.start.elapsed().as_secs_f32() * 1000.0;
        for piece in pieces {
            let Some(hold_points) = piece.hold else { continue };
            let Some(hold) = Hold::of(piece.side, hold_points, |id| points.get(&id).copied()) else {
                log::debug!("world: held items {key} (slot {}): {model} has none of {hold_points:?}", piece.slot);
                continue;
            };
            // Such a costume does not sheathe: both its points are the drawn one (`costume::held_pieces`).
            let Some(anchor) = hold.at([false; 2]) else { continue };
            let bones = piece.model.bones.len().max(1);
            let init = anchored_skin(anchor, bones, &body_skin0);
            let layered = LayeredMaterials::All;
            match self.build_character_mesh(&piece.model, Some(&init), None, layered, Some(fs), set.pool, Some(cache)) {
                Ok(mesh) => {
                    held_points(&mut set.points, piece.slot, &piece.model, &hold);
                    held_states(&mut set.states, (piece.slot, piece.side), &piece.model, hold_points, now_ms);
                    set.objects.extend(piece.object.clone().map(|object| ((piece.slot, piece.side), object)));
                    let driver = vec![None; bones];
                    set.attachments.push(Attachment { mesh, slot: piece.slot, driver, hold: Some(hold) });
                }
                Err(e) => {
                    missed |= gpu_memory::is_shortage(&e);
                    gpu_memory::log_failure("world: held items", key, &e);
                }
            }
        }
        missed |= set.attachments.iter().any(|a| a.mesh.lacks);
        if set.attachments.is_empty() {
            unsafe { device.destroy_descriptor_pool(std::mem::take(&mut set.pool), None) };
        }
        log::debug!("world: held items {key} on {model}: {} pieces", set.attachments.len());
        (set, missed)
    }

    /// Upload the ground layers of `tile` that the world does not hold. One there was no memory for is tried again
    /// with the next tile that has it.
    fn ground(&self, tile: &LoadedTile, ground: &Locked<Ground>) {
        let (device, allocator) = (self.device, self.allocator);
        for layer in &tile.layers {
            if ground.borrow().contains_key(&layer.id) {
                continue;
            }
            let upload = |map: &Option<openstar_vfs::tex::Levels>| {
                let upload = |map| GpuImage::upload(device, allocator, self.queue, self.command_pool, map, "world.ground");
                map.as_ref().map(upload).transpose()
            };
            let maps = upload(&layer.colour).and_then(|colour| match upload(&layer.normal) {
                Ok(normal) => Ok([colour, normal]),
                Err(e) => {
                    // No frame has drawn it: it goes with the uploads it is in.
                    upload::discard(device, allocator, Vec::new(), colour.into_iter().collect());
                    Err(e)
                }
            });
            match maps {
                Ok(maps) => _ = ground.borrow_mut().insert(layer.id, GroundTexture { maps, surface: layer.surface }),
                Err(e) => gpu_memory::log_failure("world: ground layer", &layer.id.to_string(), &e),
            }
        }
    }

    /// A tile's terrain as one static mesh in world space, drawn opaque through the shader's terrain path
    /// (`scene.wgsl`, `light_dir.w` = 3), one draw per cell. Set 2 carries the cell's four layer colour maps (images
    /// 0..3) and normal maps (4..7), the tile's blend and colour map atlases (8, 9) and the layers' constants
    /// ([`MaterialUniform::set_land_layer`]); each distinct set of four layers in the tile gets one set.
    fn terrain(&self, tile: &LoadedTile, ground: &Locked<Ground>) -> Result<Mesh> {
        let mut combos: Vec<[u32; 4]> = Vec::new();
        for cell in &tile.terrain.cells {
            if !combos.contains(&cell.layers) {
                combos.push(cell.layers);
            }
        }
        let pool = create_descriptor_pool(self.device, combos.len() as u32)?;
        self.terrain_mesh(tile, &combos, pool, ground)
            .map(|mesh| Mesh { pool: Some(pool), ..mesh })
            .inspect_err(|_| unsafe { self.device.destroy_descriptor_pool(pool, None) })
    }

    /// [`Maker::terrain`]'s mesh, with the sets of the tile's `combos` of layers from `pool`.
    fn terrain_mesh(
        &self, tile: &LoadedTile, combos: &[[u32; 4]], pool: vk::DescriptorPool, ground: &Locked<Ground>,
    ) -> Result<Mesh> {
        let terrain = &tile.terrain;
        let shared = &self.sets;
        let (device, allocator) = (self.device, self.allocator);
        let mut making = Making::new(device, allocator, None);

        let side = world::TILE_MAP_SIDE as u32;
        let upload = |rgba: &[u8], name: &str| {
            GpuImage::upload_rgba(device, allocator, self.queue, self.command_pool, side, side, rgba, name)
        };
        for (rgba, name) in [(&tile.maps.blend, "world.blend"), (&tile.maps.colour, "world.colour")] {
            making.images.push(upload(rgba, name)?);
        }

        let mut uniforms = vec![0u8; combos.len() * MATERIAL_UNIFORM_STRIDE];
        let mut sets = Vec::with_capacity(combos.len());
        // The layers stay while the tile is being made ([`WorldView::tiles_making`]), so their views do.
        let ground = ground.borrow();
        for (i, combo) in combos.iter().enumerate() {
            let mut views = [shared.white_view; MATERIAL_VIEWS];
            let mut material = MaterialUniform::LEGACY;
            for (k, id) in combo.iter().enumerate() {
                let Some(g) = ground.get(id) else { continue };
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
        drop(ground);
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
        let cells = terrain.cells.iter().map(|cell| shadow_pass::cell_sphere(terrain, cell)).collect();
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
            shadow_draws: shadow_pass::terrain_casters(terrain),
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
