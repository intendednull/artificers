//! One `Mesh2d` per effect layer instead of one `Sprite` per particle (P1-2, 2026-12-14).
//!
//! Bevy 0.20.1 draws every `Sprite` through `SpriteMeshPlugin`, which caches one
//! `SpriteMeshMaterial` per distinct `(color, custom_size, ...)` bucket key. A particle that fades
//! or shrinks has a new float colour/size every frame, so each frame it misses the cache and
//! creates a new material: a new 144-byte uniform buffer, a new bind group and its own draw call.
//!
//! A [`QuadBatch`] writes every quad of a layer into one persistent, grow-only vertex buffer
//! drawn through Bevy's own `Transparent2d` phase and `ColorMaterial` pipeline (exact same sort
//! order, blending, camera/post passes and shaders), with one shared grow-only index buffer
//! across all layers. Each changed frame uploads only the exact used vertex bytes (`quads * 144`)
//! via `RenderQueue::write_buffer`, avoiding `MeshAllocator`'s per-frame WebGL2 buffer
//! destroy/recreate cycle and power-of-two padding. Our own vertices carry plain `Float32x2` UVs,
//! so the Adreno compressed-UV bug (`sprite_fix.rs`) does not apply.

use std::mem::offset_of;
use std::sync::{Arc, LazyLock, Mutex};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::core_pipeline::core_2d::Transparent2d;
use bevy::ecs::system::{SystemParamItem, lifetimeless::SRes};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::batching::NoAutomaticBatching;
use bevy::render::render_phase::{
    AddRenderCommand, DrawFunctions, PhaseItem, RenderCommand, RenderCommandResult,
    SetItemPipeline, TrackedRenderPass, ViewSortedRenderPhases,
};
use bevy::render::render_resource::{Buffer, BufferDescriptor, BufferUsages, IndexFormat};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::sync_world::{MainEntity, MainEntityHashMap};
use bevy::render::{Extract, ExtractSchedule, GpuResourceAppExt, Render, RenderApp, RenderSystems};
use bevy::sprite_render::{
    AlphaMode2d, MATERIAL_2D_BIND_GROUP_INDEX, SetMaterial2dBindGroup, SetMesh2dBindGroup,
    SetMesh2dViewBindGroup, queue_material2d_meshes,
};

/// Packed vertex matching Bevy's `Mesh` layout for (`POSITION`, `UV_0`, `COLOR`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct QuadVertex {
    pos: [f32; 3],
    uv: [f32; 2],
    color: [f32; 4],
}

const VERTEX_BYTES: usize = size_of::<QuadVertex>();
const QUAD_VERTEX_BYTES: usize = 4 * VERTEX_BYTES;
const MIN_VERTEX_QUADS: u32 = 16;
const MIN_INDEX_QUADS: u32 = 64;

fn quad_vertex_bytes(verts: &[QuadVertex]) -> &[u8] {
    const {
        assert!(size_of::<QuadVertex>() == 36);
        assert!(align_of::<QuadVertex>() == 4);
        assert!(offset_of!(QuadVertex, pos) == 0);
        assert!(offset_of!(QuadVertex, uv) == 12);
        assert!(offset_of!(QuadVertex, color) == 20);
    };
    // SAFETY: `QuadVertex` is `#[repr(C)]` with tightly packed `f32` fields (no padding), verified
    // by the const assertions above, and `u8` has alignment 1.
    unsafe { std::slice::from_raw_parts(verts.as_ptr().cast(), size_of_val(verts)) }
}

fn index_bytes(indices: &[u32]) -> &[u8] {
    const { assert!(size_of::<u32>() == 4 && align_of::<u32>() == 4) };
    // SAFETY: `u32` has no padding and `u8` has alignment 1.
    unsafe { std::slice::from_raw_parts(indices.as_ptr().cast(), size_of_val(indices)) }
}

/// Grow-only capacity in quads (power of two, never shrinks, 0 when nothing has been needed yet).
fn grow_quad_capacity(current: u32, needed: u32, min_nonempty: u32) -> u32 {
    if needed <= current {
        return current;
    }
    needed
        .checked_next_power_of_two()
        .unwrap_or(needed)
        .max(min_nonempty)
}

/// Shared state between a main-world [`QuadBatch`] handle and its entity's [`QuadBatchSource`].
#[derive(Default)]
struct QuadBatchShared {
    verts: Vec<QuadVertex>,
    generation: u64,
}

/// Attached to every [`QuadBatch`] entity so the render world can extract its committed vertices
/// and free its GPU vertex buffer when the entity is despawned.
#[derive(Component, Clone)]
struct QuadBatchSource(Arc<Mutex<QuadBatchShared>>);

/// A layer of coloured (optionally textured) quads uploaded each frame into a persistent GPU
/// vertex buffer.
pub struct QuadBatch {
    /// Draws the layer; despawn it to end the layer.
    pub entity: Entity,
    shared: Arc<Mutex<QuadBatchShared>>,
    verts: Vec<QuadVertex>,
    /// Colours already converted: thousands of particles repeat a few of them in every frame.
    known: Box<[([f32; 3], [f32; 3]); KNOWN]>,
}

/// Converted colours that a layer remembers.
const KNOWN: usize = 256;

/// UVs for the corners `(-x,-y)`, `(+x,-y)`, `(+x,+y)`, `(-x,+y)` with the image's top row at
/// the top of the quad (world y up), as a `Sprite` samples it.
const QUAD_UV: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];

/// Linear light for each byte of an sRGB channel, by Bevy's own conversion.
static LINEAR: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|i| Srgba::gamma_function(i as f32 / 255.0)));

/// The same as `Color::srgba_u8(r, g, b, a).to_linear()`, without its three calls to `powf`.
fn linear([r, g, b, a]: [u8; 4]) -> [f32; 4] {
    let t = &*LINEAR;
    let at = |c: u8| t[usize::from(c)];
    [at(r), at(g), at(b), f32::from(a) / 255.0]
}

/// Two counter-clockwise triangles for each quad.
fn quad_indices(quads: u32) -> Vec<u32> {
    let mut out = Vec::with_capacity(quads as usize * 6);
    for q in 0..quads {
        let base = q * 4;
        out.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    out
}

/// Tiny static placeholder mesh whose attribute layout matches [`QuadVertex`]. Never mutated
/// after spawn so Bevy's `MeshAllocator` touches it once and never reallocates it.
fn placeholder_mesh() -> Mesh {
    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 4])
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, vec![[0.0f32; 2]; 4])
    .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[0.0f32; 4]; 4])
    .with_inserted_indices(Indices::U32(vec![0, 1, 2, 0, 2, 3]))
}

impl QuadBatch {
    /// Spawns the layer's entity at depth `z` (the z the per-particle sprites used).
    pub fn spawn(
        commands: &mut Commands,
        meshes: &mut Assets<Mesh>,
        mats: &mut Assets<ColorMaterial>,
        texture: Option<Handle<Image>>,
        z: f32,
    ) -> Self {
        let shared = Arc::new(Mutex::new(QuadBatchShared::default()));
        let mesh = meshes.add(placeholder_mesh());
        let mat = mats.add(ColorMaterial {
            color: Color::WHITE,
            texture,
            alpha_mode: AlphaMode2d::Blend,
            ..default()
        });
        let entity = commands
            .spawn((
                Mesh2d(mesh),
                MeshMaterial2d(mat),
                Transform::from_xyz(0.0, 0.0, z),
                // The mesh's bounds change every frame; the batch spans the whole world anyway.
                NoFrustumCulling,
                // Each batch binds its own persistent vertex buffer; keep a 1-instance batch range.
                NoAutomaticBatching,
                QuadBatchSource(shared.clone()),
            ))
            .id();
        Self {
            entity,
            shared,
            verts: Vec::new(),
            known: Box::new([Default::default(); KNOWN]),
        }
    }

    /// The colour of every quad pushed since the last clear.
    #[cfg(test)]
    pub(crate) fn colors(&self) -> Vec<[f32; 4]> {
        self.verts.iter().step_by(4).map(|v| v.color).collect()
    }

    pub fn clear(&mut self) {
        self.verts.clear();
    }

    /// Adds a `size` quad centred on `center` (world units), rotated by `rot` radians about its
    /// centre. Later quads draw over earlier ones.
    pub fn push(&mut self, center: Vec2, size: Vec2, rot: f32, color: Color) {
        let linear = match color {
            Color::Srgba(c) => {
                let srgb = [c.red, c.green, c.blue];
                let mixed = srgb.iter().fold(0u32, |h, v| {
                    (h ^ v.to_bits()).wrapping_mul(0x9E37_79B1).rotate_left(15)
                });
                let known = &mut self.known[mixed as usize % KNOWN];
                if known.0 != srgb {
                    let l = LinearRgba::from(c);
                    *known = (srgb, [l.red, l.green, l.blue]);
                }
                let [r, g, b] = known.1;
                [r, g, b, c.alpha]
            }
            _ => color.to_linear().to_f32_array(),
        };
        self.push_quad(center, size, rot, &QUAD_UV, linear);
    }

    /// Adds an upright quad in an 8-bit colour.
    pub fn push_rgba(&mut self, center: Vec2, size: Vec2, color: [u8; 4]) {
        self.push_quad(center, size, 0.0, &QUAD_UV, linear(color));
    }

    /// The same with the part `[left, top, right, bottom]` of the layer's texture.
    pub fn push_stamp(
        &mut self,
        center: Vec2,
        size: Vec2,
        [left, top, right, bottom]: [f32; 4],
        color: [u8; 4],
    ) {
        let uv = [[left, bottom], [right, bottom], [right, top], [left, top]];
        self.push_quad(center, size, 0.0, &uv, linear(color));
    }

    fn push_quad(
        &mut self,
        center: Vec2,
        size: Vec2,
        rot: f32,
        uv: &[[f32; 2]; 4],
        color: [f32; 4],
    ) {
        let h = size * 0.5;
        let (s, c) = if rot == 0.0 {
            (0.0, 1.0)
        } else {
            rot.sin_cos()
        };
        let offsets = [(-h.x, -h.y), (h.x, -h.y), (h.x, h.y), (-h.x, h.y)];
        let quad = std::array::from_fn::<QuadVertex, 4, _>(|i| {
            let (dx, dy) = offsets[i];
            QuadVertex {
                pos: [center.x + dx * c - dy * s, center.y + dx * s + dy * c, 0.0],
                uv: uv[i],
                color,
            }
        });
        self.verts.extend_from_slice(&quad);
    }

    /// Uploads this frame's quads. A layer with the same quads as last time touches nothing, so an
    /// idle layer costs no upload at all.
    pub fn commit(&mut self, _meshes: &mut Assets<Mesh>) {
        let Ok(mut shared) = self.shared.lock() else {
            return;
        };
        if shared.verts == self.verts {
            return;
        }
        shared.verts.clear();
        shared.verts.extend_from_slice(&self.verts);
        shared.generation = shared.generation.wrapping_add(1);
    }

    /// Small layers such as projectile halos upload only their exact used quads too.
    pub fn commit_small(&mut self, meshes: &mut Assets<Mesh>) {
        self.commit(meshes);
    }
}

/// Returns committed quad vertex positions for layers whose `z` satisfies `pick` (for tests).
#[cfg(test)]
pub(crate) fn drawn_positions(world: &mut World, pick: impl Fn(f32) -> bool) -> Vec<Vec3> {
    let mut q = world.query::<(&QuadBatchSource, &Transform)>();
    let mut out = Vec::new();
    for (src, tf) in q.iter(world) {
        if !pick(tf.translation.z) {
            continue;
        }
        if let Ok(shared) = src.0.lock() {
            out.extend(shared.verts.iter().map(|v| Vec3::from(v.pos)));
        }
    }
    out
}

/// Registers the render-world systems and draw command that render [`QuadBatch`] layers from
/// persistent, grow-only vertex buffers and one shared index buffer.
pub struct QuadBatchPlugin;

impl Plugin for QuadBatchPlugin {
    fn build(&self, app: &mut App) {
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<ExtractedQuadBatches>()
            .init_gpu_resource::<QuadBatchGpuBuffers>()
            .add_render_command::<Transparent2d, DrawQuadBatch>()
            .add_systems(ExtractSchedule, extract_quad_batches)
            .add_systems(
                Render,
                (
                    patch_quad_batch_draw_functions
                        .in_set(RenderSystems::QueueMeshes)
                        .after(queue_material2d_meshes),
                    prepare_quad_batch_buffers.in_set(RenderSystems::PrepareResources),
                ),
            );
    }
}

struct ExtractedQuadBatch {
    verts: Vec<QuadVertex>,
    quad_count: u32,
    generation: u64,
    seen_tick: u64,
    dirty: bool,
}

#[derive(Resource, Default)]
struct ExtractedQuadBatches {
    extract_tick: u64,
    batches: MainEntityHashMap<ExtractedQuadBatch>,
}

/// Pure grow-only bookkeeping shared by the GPU upload path and unit tests.
struct GpuBatchSlot<B> {
    buffer: Option<B>,
    quad_capacity: u32,
    quad_count: u32,
}

impl<B> Default for GpuBatchSlot<B> {
    fn default() -> Self {
        Self {
            buffer: None,
            quad_capacity: 0,
            quad_count: 0,
        }
    }
}

struct SharedIndexSlot<B> {
    buffer: Option<B>,
    quad_capacity: u32,
}

impl<B> Default for SharedIndexSlot<B> {
    fn default() -> Self {
        Self {
            buffer: None,
            quad_capacity: 0,
        }
    }
}

#[derive(Resource, Default)]
struct QuadBatchGpuBuffers {
    batches: MainEntityHashMap<GpuBatchSlot<Buffer>>,
    shared_indices: SharedIndexSlot<Buffer>,
}

/// Syncs `batches` and `shared_indices` against `extracted` using caller-provided buffer
/// create/write callbacks so both real `wgpu::Buffer` uploads and headless unit tests execute
/// the exact same allocation, growth, shrink and despawn logic.
fn sync_gpu_buffers<B>(
    extracted: &mut ExtractedQuadBatches,
    batches: &mut MainEntityHashMap<GpuBatchSlot<B>>,
    shared_indices: &mut SharedIndexSlot<B>,
    mut create_vertex_buf: impl FnMut(u64) -> B,
    mut write_vertex_buf: impl FnMut(&B, &[u8]),
    mut create_index_buf: impl FnMut(u64) -> B,
    mut write_index_buf: impl FnMut(&B, &[u8]),
) {
    batches.retain(|entity, _| extracted.batches.contains_key(entity));

    let max_quads = extracted
        .batches
        .values()
        .map(|b| b.quad_count)
        .max()
        .unwrap_or(0);
    if max_quads > shared_indices.quad_capacity
        || (max_quads > 0 && shared_indices.buffer.is_none())
    {
        let new_cap = grow_quad_capacity(shared_indices.quad_capacity, max_quads, MIN_INDEX_QUADS);
        let indices = quad_indices(new_cap);
        let bytes = index_bytes(&indices);
        let buf = create_index_buf(bytes.len() as u64);
        write_index_buf(&buf, bytes);
        shared_indices.buffer = Some(buf);
        shared_indices.quad_capacity = new_cap;
    }

    for (&main_entity, batch) in &mut extracted.batches {
        let slot = batches.entry(main_entity).or_default();
        slot.quad_count = batch.quad_count;
        let needs_upload = batch.dirty || (batch.quad_count > 0 && slot.buffer.is_none());
        if needs_upload {
            if batch.quad_count > 0 {
                if batch.quad_count > slot.quad_capacity || slot.buffer.is_none() {
                    let new_cap =
                        grow_quad_capacity(slot.quad_capacity, batch.quad_count, MIN_VERTEX_QUADS);
                    let byte_cap = u64::from(new_cap) * QUAD_VERTEX_BYTES as u64;
                    slot.buffer = Some(create_vertex_buf(byte_cap));
                    slot.quad_capacity = new_cap;
                }
                if let Some(buf) = &slot.buffer {
                    let used = batch.quad_count as usize * 4;
                    write_vertex_buf(buf, quad_vertex_bytes(&batch.verts[..used]));
                }
            }
            batch.dirty = false;
        }
    }
}

fn extract_quad_batches(
    query: Extract<Query<(Entity, &QuadBatchSource)>>,
    mut extracted: ResMut<ExtractedQuadBatches>,
) {
    extracted.extract_tick = extracted.extract_tick.wrapping_add(1);
    let tick = extracted.extract_tick;
    for (entity, source) in &query {
        let main_entity = MainEntity::from(entity);
        let Ok(shared) = source.0.lock() else {
            continue;
        };
        let entry = extracted
            .batches
            .entry(main_entity)
            .or_insert_with(|| ExtractedQuadBatch {
                verts: Vec::new(),
                quad_count: 0,
                generation: 0,
                seen_tick: tick,
                dirty: false,
            });
        entry.seen_tick = tick;
        if entry.generation != shared.generation {
            entry.generation = shared.generation;
            entry.verts.clear();
            entry.verts.extend_from_slice(&shared.verts);
            entry.quad_count = u32::try_from(shared.verts.len() / 4).unwrap_or(u32::MAX / 6);
            entry.dirty = true;
        }
    }
    extracted.batches.retain(|_, batch| batch.seen_tick == tick);
}

fn patch_quad_batch_draw_functions(
    extracted: Res<ExtractedQuadBatches>,
    draw_functions: Res<DrawFunctions<Transparent2d>>,
    mut phases: ResMut<ViewSortedRenderPhases<Transparent2d>>,
) {
    let draw_quad_batch = draw_functions.read().id::<DrawQuadBatch>();
    for phase in phases.values_mut() {
        for &main_entity in extracted.batches.keys() {
            if let Some(item) = phase.items.get_mut(&(Entity::PLACEHOLDER, main_entity)) {
                item.draw_function = draw_quad_batch;
            }
        }
    }
}

fn prepare_quad_batch_buffers(
    device: Res<RenderDevice>,
    queue: Res<RenderQueue>,
    mut extracted: ResMut<ExtractedQuadBatches>,
    mut gpu: ResMut<QuadBatchGpuBuffers>,
) {
    let gpu = &mut *gpu;
    sync_gpu_buffers(
        &mut extracted,
        &mut gpu.batches,
        &mut gpu.shared_indices,
        |size| {
            device.create_buffer(&BufferDescriptor {
                label: Some("quad_batch_vertex_buffer"),
                size,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        },
        |buf, bytes| queue.write_buffer(buf, 0, bytes),
        |size| {
            device.create_buffer(&BufferDescriptor {
                label: Some("quad_batch_shared_index_buffer"),
                size,
                usage: BufferUsages::INDEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        },
        |buf, bytes| queue.write_buffer(buf, 0, bytes),
    );
}

type DrawQuadBatch = (
    SkipEmptyQuadBatch,
    SetItemPipeline,
    SetMesh2dViewBindGroup<0>,
    SetMesh2dBindGroup<1>,
    SetMaterial2dBindGroup<MATERIAL_2D_BIND_GROUP_INDEX>,
    DrawQuadBatchBuffers,
);

struct SkipEmptyQuadBatch;
impl<P: PhaseItem> RenderCommand<P> for SkipEmptyQuadBatch {
    type Param = SRes<QuadBatchGpuBuffers>;
    type ViewQuery = ();
    type ItemQuery = ();

    #[inline]
    fn render<'w>(
        item: &P,
        _view: (),
        _entity: Option<()>,
        gpu: SystemParamItem<'w, '_, Self::Param>,
        _pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let gpu = gpu.into_inner();
        let Some(slot) = gpu.batches.get(&item.main_entity()) else {
            return RenderCommandResult::Skip;
        };
        if slot.quad_count == 0
            || slot.buffer.is_none()
            || gpu.shared_indices.buffer.is_none()
            || gpu.shared_indices.quad_capacity < slot.quad_count
        {
            return RenderCommandResult::Skip;
        }
        RenderCommandResult::Success
    }
}

struct DrawQuadBatchBuffers;
impl<P: PhaseItem> RenderCommand<P> for DrawQuadBatchBuffers {
    type Param = SRes<QuadBatchGpuBuffers>;
    type ViewQuery = ();
    type ItemQuery = ();

    #[inline]
    fn render<'w>(
        item: &P,
        _view: (),
        _entity: Option<()>,
        gpu: SystemParamItem<'w, '_, Self::Param>,
        pass: &mut TrackedRenderPass<'w>,
    ) -> RenderCommandResult {
        let gpu = gpu.into_inner();
        let Some(slot) = gpu.batches.get(&item.main_entity()) else {
            return RenderCommandResult::Skip;
        };
        let (Some(vbuf), Some(ibuf)) = (&slot.buffer, &gpu.shared_indices.buffer) else {
            return RenderCommandResult::Skip;
        };
        if slot.quad_count == 0 {
            return RenderCommandResult::Skip;
        }
        let used_vbytes = u64::from(slot.quad_count) * QUAD_VERTEX_BYTES as u64;
        let index_count = slot.quad_count * 6;
        let used_ibytes = u64::from(index_count) * size_of::<u32>() as u64;
        pass.set_vertex_buffer(0, vbuf.slice(0..used_vbytes));
        pass.set_index_buffer(ibuf.slice(0..used_ibytes), IndexFormat::Uint32);
        pass.draw_indexed(0..index_count, 0, item.batch_range().clone());
        RenderCommandResult::Success
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::mesh::{MeshVertexBufferLayouts, VertexAttributeValues};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins)
            .add_plugins(AssetPlugin::default())
            .init_asset::<Mesh>()
            .init_asset::<Image>()
            .init_asset::<ColorMaterial>();
        app
    }

    fn spawn(app: &mut App, tex: bool) -> QuadBatch {
        spawn_at(app, tex, 12.0)
    }

    fn spawn_at(app: &mut App, tex: bool, z: f32) -> QuadBatch {
        let world = app.world_mut();
        world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
            world.resource_scope(|world, mut mats: Mut<Assets<ColorMaterial>>| {
                let mut commands = world.commands();
                let tex = tex.then(Handle::default);
                QuadBatch::spawn(&mut commands, &mut meshes, &mut mats, tex, z)
            })
        })
    }

    fn committed(b: &QuadBatch) -> Vec<QuadVertex> {
        b.shared.lock().unwrap().verts.clone()
    }

    fn generation(b: &QuadBatch) -> u64 {
        b.shared.lock().unwrap().generation
    }

    struct SyncPlan<B> {
        batches: MainEntityHashMap<GpuBatchSlot<B>>,
        shared_indices: SharedIndexSlot<B>,
    }

    impl<B> Default for SyncPlan<B> {
        fn default() -> Self {
            Self {
                batches: MainEntityHashMap::default(),
                shared_indices: SharedIndexSlot::default(),
            }
        }
    }

    #[derive(Default)]
    struct MockGpu {
        plan: SyncPlan<u32>,
        next_vbuf: u32,
        next_ibuf: u32,
        vertex_creates: Vec<(u32, u64)>,
        vertex_writes: Vec<(u32, usize)>,
        index_creates: Vec<(u32, u64)>,
        index_writes: Vec<(u32, usize)>,
    }

    impl MockGpu {
        fn extract_and_sync(&mut self, world: &mut World, extracted: &mut ExtractedQuadBatches) {
            extracted.extract_tick = extracted.extract_tick.wrapping_add(1);
            let tick = extracted.extract_tick;
            let mut q = world.query::<(Entity, &QuadBatchSource)>();
            for (entity, source) in q.iter(world) {
                let main_entity = MainEntity::from(entity);
                let shared = source.0.lock().unwrap();
                let entry =
                    extracted
                        .batches
                        .entry(main_entity)
                        .or_insert_with(|| ExtractedQuadBatch {
                            verts: Vec::new(),
                            quad_count: 0,
                            generation: 0,
                            seen_tick: tick,
                            dirty: false,
                        });
                entry.seen_tick = tick;
                if entry.generation != shared.generation {
                    entry.generation = shared.generation;
                    entry.verts.clear();
                    entry.verts.extend_from_slice(&shared.verts);
                    entry.quad_count = (shared.verts.len() / 4) as u32;
                    entry.dirty = true;
                }
            }
            extracted.batches.retain(|_, b| b.seen_tick == tick);

            self.vertex_creates.clear();
            self.vertex_writes.clear();
            self.index_creates.clear();
            self.index_writes.clear();
            let next_vbuf = &mut self.next_vbuf;
            let next_ibuf = &mut self.next_ibuf;
            let v_creates = &mut self.vertex_creates;
            let v_writes = &mut self.vertex_writes;
            let i_creates = &mut self.index_creates;
            let i_writes = &mut self.index_writes;
            sync_gpu_buffers(
                extracted,
                &mut self.plan.batches,
                &mut self.plan.shared_indices,
                |size| {
                    *next_vbuf += 1;
                    v_creates.push((*next_vbuf, size));
                    *next_vbuf
                },
                |&id, bytes| v_writes.push((id, bytes.len())),
                |size| {
                    *next_ibuf += 1;
                    i_creates.push((*next_ibuf, size));
                    *next_ibuf
                },
                |&id, bytes| i_writes.push((id, bytes.len())),
            );
        }
    }

    #[test]
    fn one_entity_and_one_material_however_many_quads() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        app.world_mut().flush();
        for frame in 0..30 {
            b.clear();
            for i in 0..2_736 {
                let fade = (i + frame) as f32 / 3_000.0;
                b.push(
                    Vec2::new(i as f32, 0.0),
                    Vec2::splat(1.0 + fade),
                    0.0,
                    Color::srgba(1.0, 0.5, 0.2, fade),
                );
            }
            b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        }
        let w = app.world_mut();
        assert_eq!(w.resource::<Assets<ColorMaterial>>().len(), 1);
        assert_eq!(w.resource::<Assets<Mesh>>().len(), 1);
        assert_eq!(w.query::<&Mesh2d>().iter(w).count(), 1);
        // Exact used vertices only — no power-of-two padding.
        assert_eq!(committed(&b).len(), 2_736 * 4);
    }

    #[test]
    fn vertex_bytes_match_bevy_mesh_layout_exactly() {
        let mut app = app();
        let mut b = spawn(&mut app, true);
        b.push(
            Vec2::new(10.0, 20.0),
            Vec2::new(4.0, 2.0),
            0.4,
            Color::srgba(0.8, 0.4, 0.2, 0.75),
        );
        b.push_stamp(
            Vec2::new(-3.0, 5.0),
            Vec2::new(6.0, 8.0),
            [0.25, 0.1, 0.75, 0.9],
            [12, 34, 56, 200],
        );
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        let verts = committed(&b);

        let pos: Vec<[f32; 3]> = verts.iter().map(|v| v.pos).collect();
        let uv: Vec<[f32; 2]> = verts.iter().map(|v| v.uv).collect();
        let col: Vec<[f32; 4]> = verts.iter().map(|v| v.color).collect();
        let mesh = Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, pos)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, col);

        let mut layouts = MeshVertexBufferLayouts::default();
        let layout = mesh.get_mesh_vertex_buffer_layout(&mut layouts);
        assert_eq!(layout.0.layout().array_stride as usize, VERTEX_BYTES);
        let placeholder_layout = placeholder_mesh().get_mesh_vertex_buffer_layout(&mut layouts);
        assert_eq!(layout, placeholder_layout);

        let packed = mesh.create_packed_vertex_buffer_data();
        assert_eq!(quad_vertex_bytes(&verts), packed.as_slice());
    }

    #[test]
    fn quad_matches_sprite_geometry_and_uvs() {
        let mut app = app();
        let mut b = spawn(&mut app, true);
        b.push(
            Vec2::new(10.0, 20.0),
            Vec2::new(4.0, 2.0),
            0.0,
            Color::WHITE,
        );
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        let verts = committed(&b);
        assert_eq!(verts.len(), 4);
        assert_eq!(
            [verts[0].pos, verts[1].pos, verts[2].pos, verts[3].pos],
            [
                [8.0, 19.0, 0.0],
                [12.0, 19.0, 0.0],
                [12.0, 21.0, 0.0],
                [8.0, 21.0, 0.0]
            ]
        );
        // Image top row (v = 0) on the quad's top edge (larger world y), as a Sprite draws it.
        assert_eq!(verts[2].uv, [1.0, 0.0]);
        assert_eq!(verts[0].uv, [0.0, 1.0]);
        // Counter-clockwise triangles (front faces under Mesh2d's winding).
        let idx = quad_indices(1);
        for t in idx.chunks(3) {
            let (a, b2, c) = (
                verts[t[0] as usize].pos,
                verts[t[1] as usize].pos,
                verts[t[2] as usize].pos,
            );
            let cross = (b2[0] - a[0]) * (c[1] - a[1]) - (b2[1] - a[1]) * (c[0] - a[0]);
            assert!(cross > 0.0, "triangle {t:?} is clockwise");
        }
    }

    #[test]
    fn rotation_turns_about_the_centre() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        b.push(
            Vec2::ZERO,
            Vec2::new(2.0, 0.0),
            std::f32::consts::FRAC_PI_2,
            Color::WHITE,
        );
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        let v0 = committed(&b)[0].pos;
        // (-1, 0) rotated 90° is (0, -1).
        assert!(v0[0].abs() < 1e-6 && (v0[1] + 1.0).abs() < 1e-6, "{v0:?}");
    }

    #[test]
    fn a_layer_with_the_same_quads_as_last_time_is_not_uploaded_again() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        let mut frame = |x: f32, uv: f32, blue: u8| {
            let before = generation(&b);
            b.clear();
            b.push_rgba(Vec2::new(x, 1.0), Vec2::ONE, [1, 2, blue, 255]);
            b.push_stamp(Vec2::ONE, Vec2::ONE, [0.0, 0.0, uv, 1.0], [9; 4]);
            b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
            generation(&b) - before
        };
        assert_eq!(frame(1.0, 0.5, 3), 1);
        assert_eq!(frame(1.0, 0.5, 3), 0, "nothing changed");
        assert_eq!(frame(2.0, 0.5, 3), 1, "a quad moved");
        assert_eq!(frame(2.0, 0.25, 3), 1, "another stamp");
        assert_eq!(frame(2.0, 0.25, 4), 1, "another colour");
    }

    #[test]
    fn colours_are_the_ones_bevy_computes() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        for i in 0..=255u8 {
            let [r, g, blue, a] = [i, 255 - i, i / 2, i];
            b.clear();
            b.push_rgba(Vec2::ZERO, Vec2::ONE, [r, g, blue, a]);
            // Twice each: the second takes the remembered colour, and only the alpha is new.
            for alpha in [a, 255 - a] {
                b.push(
                    Vec2::ZERO,
                    Vec2::ONE,
                    0.0,
                    Color::srgba_u8(r, g, blue, alpha),
                );
            }
            let want = |alpha| {
                Color::srgba_u8(r, g, blue, alpha)
                    .to_linear()
                    .to_f32_array()
            };
            assert_eq!(b.colors(), [want(a), want(a), want(255 - a)]);
        }
    }

    #[test]
    fn remembered_colours_are_right_when_they_share_a_place() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        let colour = |i: u32| {
            let part = |k: u32| ((i * k) % 1_009) as f32 / 1_008.0;
            Color::srgba(part(7), part(31), part(113), part(3))
        };
        for i in (0..3_000).chain((0..3_000).rev().step_by(7)) {
            b.clear();
            b.push(Vec2::ZERO, Vec2::ONE, 0.0, colour(i));
            assert_eq!(b.colors(), [colour(i).to_linear().to_f32_array()], "{i}");
        }
    }

    #[test]
    fn empty_batches_allocate_and_upload_nothing() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        app.world_mut().flush();
        let mut extracted = ExtractedQuadBatches::default();
        let mut gpu = MockGpu::default();

        // Committing an empty layer never allocates a vertex or index buffer.
        for _ in 0..3 {
            b.clear();
            b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
            gpu.extract_and_sync(app.world_mut(), &mut extracted);
            assert!(gpu.vertex_creates.is_empty());
            assert!(gpu.vertex_writes.is_empty());
            assert!(gpu.index_creates.is_empty());
            assert!(gpu.index_writes.is_empty());
            assert_eq!(gpu.plan.batches[&MainEntity::from(b.entity)].quad_count, 0);
            assert!(
                gpu.plan.batches[&MainEntity::from(b.entity)]
                    .buffer
                    .is_none()
            );
        }

        // Becoming non-empty then empty again stops uploading and keeps the buffer.
        b.push(Vec2::ONE, Vec2::ONE, 0.0, Color::WHITE);
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert_eq!(gpu.vertex_creates.len(), 1);
        assert_eq!(gpu.vertex_writes[0].1, QUAD_VERTEX_BYTES);
        assert_eq!(gpu.index_creates.len(), 1);

        let buf_id = gpu.plan.batches[&MainEntity::from(b.entity)].buffer;
        b.clear();
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert!(gpu.vertex_creates.is_empty());
        assert!(gpu.vertex_writes.is_empty());
        assert_eq!(gpu.plan.batches[&MainEntity::from(b.entity)].quad_count, 0);
        assert_eq!(gpu.plan.batches[&MainEntity::from(b.entity)].buffer, buf_id);

        // Staying empty does nothing at all.
        let gen_before = generation(&b);
        b.clear();
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        assert_eq!(generation(&b), gen_before);
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert!(gpu.vertex_creates.is_empty());
        assert!(gpu.vertex_writes.is_empty());
    }

    #[test]
    fn buffer_grows_only_when_needed_and_writes_exact_bytes_after_shrinking() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        app.world_mut().flush();
        let mut extracted = ExtractedQuadBatches::default();
        let mut gpu = MockGpu::default();
        let key = MainEntity::from(b.entity);

        let push_n = |b: &mut QuadBatch, app: &mut App, n: usize, salt: f32| {
            b.clear();
            for i in 0..n {
                b.push(
                    Vec2::new(i as f32 + salt, 0.0),
                    Vec2::ONE,
                    0.0,
                    Color::WHITE,
                );
            }
            b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        };

        // Start small: 1 quad -> allocates 16-quad vertex buffer, 64-quad shared index buffer,
        // uploads only 1 quad (144 B).
        push_n(&mut b, &mut app, 1, 0.0);
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert_eq!(gpu.vertex_creates.len(), 1);
        assert_eq!(
            gpu.vertex_creates[0].1,
            u64::from(MIN_VERTEX_QUADS) * QUAD_VERTEX_BYTES as u64
        );
        assert_eq!(gpu.vertex_writes[0].1, QUAD_VERTEX_BYTES);
        assert_eq!(gpu.index_creates.len(), 1);
        assert_eq!(gpu.plan.shared_indices.quad_capacity, MIN_INDEX_QUADS);

        // Grow within capacity (12 quads <= 16): zero allocations, exact 12-quad upload.
        push_n(&mut b, &mut app, 12, 1.0);
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert!(gpu.vertex_creates.is_empty());
        assert!(gpu.index_creates.is_empty());
        assert_eq!(gpu.vertex_writes[0].1, 12 * QUAD_VERTEX_BYTES);

        // Big effect (3,000 quads): vertex and shared index buffers grow once to 4,096 quads,
        // but only the 3,000 used quads are uploaded.
        push_n(&mut b, &mut app, 3_000, 2.0);
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert_eq!(gpu.vertex_creates.len(), 1);
        assert_eq!(gpu.plan.batches[&key].quad_capacity, 4_096);
        assert_eq!(gpu.vertex_writes[0].1, 3_000 * QUAD_VERTEX_BYTES);
        assert_eq!(gpu.index_creates.len(), 1);
        assert_eq!(gpu.plan.shared_indices.quad_capacity, 4_096);
        assert_eq!(gpu.index_writes[0].1, 4_096 * 6 * 4);
        let peak_vbuf = gpu.plan.batches[&key].buffer;
        let peak_ibuf = gpu.plan.shared_indices.buffer;

        // Shrink after big effect (down to 7 quads, then 1, then 50): zero buffer reallocations,
        // exact used bytes uploaded each frame, capacity never shrinks.
        for (step, n) in [(3.0, 7usize), (4.0, 1), (5.0, 50)] {
            push_n(&mut b, &mut app, n, step);
            gpu.extract_and_sync(app.world_mut(), &mut extracted);
            assert!(gpu.vertex_creates.is_empty());
            assert!(gpu.index_creates.is_empty());
            assert!(gpu.index_writes.is_empty());
            assert_eq!(gpu.plan.batches[&key].buffer, peak_vbuf);
            assert_eq!(gpu.plan.batches[&key].quad_capacity, 4_096);
            assert_eq!(gpu.plan.batches[&key].quad_count, n as u32);
            assert_eq!(gpu.plan.shared_indices.buffer, peak_ibuf);
            assert_eq!(gpu.vertex_writes.len(), 1);
            assert_eq!(gpu.vertex_writes[0].1, n * QUAD_VERTEX_BYTES);
        }

        // Idle frame after shrinking: zero writes at all.
        push_n(&mut b, &mut app, 50, 5.0);
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert!(gpu.vertex_writes.is_empty());
        assert!(gpu.index_writes.is_empty());

        // Static placeholder mesh was never touched or resized.
        let meshes = app.world().resource::<Assets<Mesh>>();
        let m = meshes.iter().next().unwrap().1;
        let Some(VertexAttributeValues::Float32x3(pos)) = m.attribute(Mesh::ATTRIBUTE_POSITION)
        else {
            panic!("placeholder positions");
        };
        assert_eq!(pos.len(), 4);
    }

    #[test]
    fn several_batches_in_one_frame_share_one_index_buffer() {
        let mut app = app();
        let mut empty = spawn_at(&mut app, false, 1.0);
        let mut small = spawn_at(&mut app, true, 5.0);
        let mut large = spawn_at(&mut app, false, 12.0);
        let mut steady = spawn_at(&mut app, true, 15.0);
        app.world_mut().flush();

        let mut extracted = ExtractedQuadBatches::default();
        let mut gpu = MockGpu::default();

        // Frame 1: 0, 5, 200, 12 quads across 4 layers.
        empty.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        for i in 0..5 {
            small.push(Vec2::splat(i as f32), Vec2::ONE, 0.0, Color::WHITE);
        }
        small.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        for i in 0..200 {
            large.push(Vec2::splat(i as f32), Vec2::ONE, 0.0, Color::WHITE);
        }
        large.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        for i in 0..12 {
            steady.push(Vec2::splat(i as f32), Vec2::ONE, 0.0, Color::WHITE);
        }
        steady.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());

        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        // Only the 3 non-empty layers created vertex buffers; all share 1 index buffer sized for 200 -> 256.
        assert_eq!(gpu.vertex_creates.len(), 3);
        assert_eq!(gpu.index_creates.len(), 1);
        assert_eq!(gpu.plan.shared_indices.quad_capacity, 256);
        assert!(
            gpu.plan.batches[&MainEntity::from(empty.entity)]
                .buffer
                .is_none()
        );
        let total_vbytes: usize = gpu.vertex_writes.iter().map(|w| w.1).sum();
        assert_eq!(total_vbytes, (5 + 200 + 12) * QUAD_VERTEX_BYTES);

        // Frame 2: only `small` changes (to 9 quads); `large` and `steady` are idle; `empty` stays empty.
        small.clear();
        for i in 0..9 {
            small.push(Vec2::splat(i as f32 + 1.0), Vec2::ONE, 0.0, Color::WHITE);
        }
        small.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        large.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        steady.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        empty.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());

        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert!(gpu.vertex_creates.is_empty());
        assert!(gpu.index_creates.is_empty());
        assert_eq!(gpu.vertex_writes.len(), 1);
        assert_eq!(gpu.vertex_writes[0].1, 9 * QUAD_VERTEX_BYTES);
    }

    #[test]
    fn match_change_frees_despawned_batches_and_reuses_survivors_and_indices() {
        let mut app = app();
        let mut fx = spawn_at(&mut app, false, 12.0);
        let mut orb_match1 = spawn_at(&mut app, true, 11.0);
        app.world_mut().flush();

        let mut extracted = ExtractedQuadBatches::default();
        let mut gpu = MockGpu::default();

        for i in 0..100 {
            fx.push(Vec2::splat(i as f32), Vec2::ONE, 0.0, Color::WHITE);
        }
        fx.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        for i in 0..3 {
            orb_match1.push(Vec2::splat(i as f32), Vec2::ONE, 0.0, Color::WHITE);
        }
        orb_match1.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert_eq!(gpu.plan.batches.len(), 2);
        let shared_ibuf = gpu.plan.shared_indices.buffer;
        let fx_vbuf = gpu.plan.batches[&MainEntity::from(fx.entity)].buffer;

        // Match ends: orb layer despawns, persistent fx layer clears.
        let orb1_key = MainEntity::from(orb_match1.entity);
        app.world_mut().despawn(orb_match1.entity);
        fx.clear();
        fx.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert!(!gpu.plan.batches.contains_key(&orb1_key));
        assert_eq!(gpu.plan.batches.len(), 1);
        assert_eq!(gpu.plan.batches[&MainEntity::from(fx.entity)].quad_count, 0);
        assert_eq!(
            gpu.plan.batches[&MainEntity::from(fx.entity)].buffer,
            fx_vbuf
        );
        assert_eq!(gpu.plan.shared_indices.buffer, shared_ibuf);

        // Next match starts: a fresh orb batch spawns and fx gets new quads.
        let mut orb_match2 = spawn_at(&mut app, true, 11.0);
        app.world_mut().flush();
        orb_match2.push(Vec2::new(5.0, 6.0), Vec2::ONE, 0.0, Color::WHITE);
        orb_match2.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        for i in 0..20 {
            fx.push(Vec2::new(i as f32, 2.0), Vec2::ONE, 0.0, Color::WHITE);
        }
        fx.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        gpu.extract_and_sync(app.world_mut(), &mut extracted);

        // Only the brand-new orb entity creates a vertex buffer; fx and shared indices are reused.
        assert_eq!(gpu.vertex_creates.len(), 1);
        assert!(gpu.index_creates.is_empty());
        assert_eq!(gpu.plan.batches.len(), 2);
        assert_eq!(
            gpu.plan.batches[&MainEntity::from(fx.entity)].buffer,
            fx_vbuf
        );
        assert_eq!(gpu.plan.shared_indices.buffer, shared_ibuf);
    }

    #[test]
    fn render_device_reset_reuploads_idle_nonempty_batch() {
        let mut app = app();
        let mut b = spawn(&mut app, false);
        app.world_mut().flush();
        let mut extracted = ExtractedQuadBatches::default();
        let mut gpu = MockGpu::default();

        b.push(Vec2::ONE, Vec2::ONE, 0.0, Color::WHITE);
        b.commit(&mut app.world_mut().resource_mut::<Assets<Mesh>>());
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert_eq!(gpu.vertex_writes.len(), 1);

        // Simulate RenderStartup resetting the GPU resource (e.g. lost device recovery) while the
        // main-world batch is unchanged/idle.
        gpu.plan = SyncPlan::default();
        gpu.extract_and_sync(app.world_mut(), &mut extracted);
        assert_eq!(gpu.vertex_creates.len(), 1);
        assert_eq!(gpu.vertex_writes.len(), 1);
        assert_eq!(gpu.vertex_writes[0].1, QUAD_VERTEX_BYTES);
        assert_eq!(gpu.index_creates.len(), 1);
        assert_eq!(gpu.index_writes.len(), 1);
    }
}
