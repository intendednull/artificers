//! World pass and cell-texture upload (tech §2.8).
//!
//! The shaders need the material, two flag bits and the shade. A rain shower
//! dirties most of the sky at once, so send only two bytes per texel.
//!
//! 1. **Choose** ([`choose_rects`]): the dirty chunks drained from the sim, grouped into a few rects. One
//!    write more costs about as much as [`WRITE_COST`] bytes more, so close neighbours share a rect.
//! 2. **Write** ([`upload_cells`], in the extract schedule, where the cells can be read): one
//!    `RenderQueue::write_texture` per packed rect into the existing [`GpuImage`]
//!    texture. On WebGL2 wgpu-hal turns each into `texSubImage2D`, so only the rect crosses to the
//!    GPU. The `Image` asset is never mutated after creation, so Bevy never re-uploads it.
//! 3. **Draw**: one quad with [`CellMaterial`]; `world.wesl` does `textureLoad` on the cells and
//!    the material LUT ([`crate::palette`]), micro-patterns, UA §1.3 auto-shading and the
//!    parallax backdrop behind `Air`. The quad is one cell larger on each side for the 1 px
//!    arena border.

use std::sync::{Arc, Mutex};

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::image::Image;
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, Origin3d, TexelCopyBufferLayout, TexelCopyTextureInfo, TextureAspect,
    TextureDimension, TextureFormat, TextureUsages,
};
use bevy::render::renderer::{RenderDevice, RenderQueue};
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{Material2d, Material2dPlugin};
use sim::{Cell, DirtyRect};

use crate::palette::WorldParams;
use crate::scene::WorldSource;

/// The sim's dirty rects are chunks of this size, clipped at the edges.
const CHUNK: u16 = 32;

/// What one more write costs, in bytes that could be sent instead: a staging buffer, its bookkeeping and
/// a call to the browser.
// Keep the merge area at eight chunks after halving the texel size.
const WRITE_COST: usize = 16 * 1024;
const TEXEL: usize = 2;

/// Which upload strategy to use (spike knob; the shipped client uses `Auto`).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadMode {
    /// Tech §2.8: a few rects round the dirty chunks.
    Auto,
    /// Nothing but the dirty chunks, however many writes that takes.
    Rects,
    /// Always one full-grid write when anything is dirty.
    Full,
    /// Never upload (baseline for measuring upload cost; the picture goes stale).
    None,
}

impl UploadMode {
    pub fn parse(s: &str) -> Option<UploadMode> {
        match s {
            "auto" => Some(UploadMode::Auto),
            "rects" => Some(UploadMode::Rects),
            "full" => Some(UploadMode::Full),
            "none" => Some(UploadMode::None),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            UploadMode::Auto => "auto",
            UploadMode::Rects => "rects",
            UploadMode::Full => "full",
            UploadMode::None => "none",
        }
    }
}

/// Main world: the rects changed since the last extraction. The cells themselves are read
/// straight from [`WorldSource`] during extraction (no mirror copy).
#[derive(Resource)]
pub struct CellFeed {
    pub w: u16,
    pub h: u16,
    /// Total chunk count, for the "more than half dirty" rule.
    pub chunks: usize,
    /// Accumulated until the GPU texture exists, then drained every frame.
    pub dirty: Vec<DirtyRect>,
    /// C3 hitstop: keep accumulating instead of uploading, so the picture holds still.
    pub hold: bool,
}

/// While hitstop holds uploads (`feed.hold`), `game::tick_sim` keeps draining sim dirty rects
/// into `feed.dirty` so the sim's internal flags stay cleared. Collapse to one full-grid rect
/// once half the grid is dirty so `feed.dirty` never accumulates thousands of duplicate rects.
pub(crate) fn coalesce_dirty_if_held(feed: &mut CellFeed) {
    let already_full = feed
        .dirty
        .first()
        .is_some_and(|r| r.x == 0 && r.y == 0 && r.w == feed.w && r.h == feed.h);
    if feed.hold && (already_full || feed.dirty.len() * 2 > feed.chunks) {
        feed.dirty.clear();
        feed.dirty.push(DirtyRect {
            x: 0,
            y: 0,
            w: feed.w,
            h: feed.h,
        });
    }
}

/// Main world: the GPU cell texture.
#[derive(Resource, Clone)]
pub struct CellTexture(pub Handle<Image>);

/// Per-frame timings shared by both worlds (single-threaded on wasm; no pipelining natively
/// with the client's feature set).
#[derive(Resource, Clone, Default)]
pub struct Probe(pub Arc<Mutex<ProbeData>>);

#[derive(Default, Clone, Copy, Debug)]
pub struct ProbeData {
    /// Set by the main world at the start of `First`.
    pub frame_start: Option<Instant>,
    /// Extract: choosing the rects.
    pub pack_ns: u64,
    /// Extract: the `write_texture` calls.
    pub write_ns: u64,
    pub bytes: u64,
    pub calls: u32,
    pub dirty_chunks: u32,
    /// `First` of the main world → end of the render schedule (CPU, plus a GPU wait when
    /// [`ProbeData::gpu_wait`] is set).
    pub frame_cpu_ns: u64,
    /// Native headless: wait for the GPU at the end of each frame so frame time includes it.
    pub gpu_wait: bool,
}

/// The world material: cells + LUT + shading constants (`render.ron` in the real client).
#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct CellMaterial {
    #[texture(0, sample_type = "u_int")]
    pub cells: Handle<Image>,
    #[texture(1, sample_type = "float", filterable = false)]
    pub lut: Handle<Image>,
    /// `render.ron` shading constants and feature toggles.
    #[uniform(2)]
    pub params: WorldParams,
    #[texture(3, sample_type = "float", filterable = false)]
    pub sky: Handle<Image>,
    pub biome: Option<crate::biome::Biome>,
}

impl CellMaterial {
    pub fn set_biome(&mut self, biome: Option<crate::biome::Biome>, images: &mut Assets<Image>) {
        self.biome = biome;
        self.params.pigments = biome.map_or([Vec4::ZERO; 4], |b| {
            b.pigments().map(|[r, g, b]| {
                let c = Color::srgb_u8(r, g, b).to_linear();
                Vec4::new(c.red, c.green, c.blue, 1.)
            })
        });
        let (width, height, pixels) = match biome {
            Some(b) => (
                crate::biome::WIDTH as u32,
                crate::biome::HEIGHT as u32,
                b.sky(),
            ),
            None => (1, 1, vec![0; 4]),
        };
        self.sky = images.add(Image::new(
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            TextureDimension::D2,
            pixels,
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::RENDER_WORLD,
        ));
    }
}

impl Material2d for CellMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("world.wesl")).with_source("embedded"),
        )
    }
}

pub struct WorldRenderPlugin;

impl Plugin for WorldRenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "world.wesl");
        crate::render_order::after_images::<CellMaterial>(app);
        app.add_plugins(Material2dPlugin::<CellMaterial>::default());
        let probe = app.world().resource::<Probe>().clone();
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .insert_resource(probe)
            .add_systems(ExtractSchedule, upload_cells)
            .add_systems(Render, end_frame_probe.after(RenderSystems::Cleanup));
    }
}

/// Creates the `Rg8Uint` cell texture from the feed's initial cells.
pub fn cell_image(w: u16, h: u16, cells: &[Cell]) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: u32::from(w),
            height: u32::from(h),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        cells.iter().map(texel).collect::<Vec<_>>().into_flattened(),
        TextureFormat::Rg8Uint,
        // Render world only: main-world bytes are dropped after the first upload, and the asset
        // is never touched again, so Bevy never re-uploads it behind our back.
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

/// Groups the dirty chunks into rects for `out`. Two of them share a rect if that sends at most `spare`
/// bytes more. `marks` is only kept for its allocation.
fn choose_rects(
    (w, h): (u16, u16),
    dirty: &[DirtyRect],
    spare: usize,
    marks: &mut Vec<bool>,
    out: &mut Vec<DirtyRect>,
) {
    out.clear();
    let wide = usize::from(w.div_ceil(CHUNK));
    marks.clear();
    marks.resize(wide * usize::from(h.div_ceil(CHUNK)), false);
    for r in dirty.iter().filter(|r| r.w > 0 && r.h > 0) {
        for cy in r.y / CHUNK..(r.y + r.h).min(h).div_ceil(CHUNK) {
            for cx in r.x / CHUNK..(r.x + r.w).min(w).div_ceil(CHUNK) {
                marks[usize::from(cy) * wide + usize::from(cx)] = true;
            }
        }
    }
    for (row, y) in marks.chunks(wide).zip((0..h).step_by(usize::from(CHUNK))) {
        let first = out.len();
        for (_, x) in row
            .iter()
            .zip((0..w).step_by(usize::from(CHUNK)))
            .filter(|(m, _)| **m)
        {
            let chunk = DirtyRect {
                x,
                y,
                w: CHUNK.min(w - x),
                h: CHUNK.min(h - y),
            };
            match out[first..].last_mut() {
                Some(run) if extra(*run, chunk) <= spare => *run = around(*run, chunk),
                _ => out.push(chunk),
            }
        }
        // Then with a rect that ends where this row begins.
        let mut i = first;
        while i < out.len() {
            let run = out[i];
            let above =
                (0..first).find(|&a| out[a].y + out[a].h == y && extra(out[a], run) <= spare);
            if let Some(a) = above {
                out[a] = around(out[a], run);
                out.remove(i);
            } else {
                i += 1;
            }
        }
    }
}

/// The smallest rect round both.
fn around(a: DirtyRect, b: DirtyRect) -> DirtyRect {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    DirtyRect {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}

/// How many bytes more one rect round both sends than the two.
fn extra(a: DirtyRect, b: DirtyRect) -> usize {
    bytes(around(a, b)).saturating_sub(bytes(a) + bytes(b))
}

fn bytes(r: DirtyRect) -> usize {
    usize::from(r.w) * usize::from(r.h) * TEXEL
}

/// The material stays in R for terrain, gas and lighting. In G, BURNING
/// and CHARGED retain their bit positions and the top two bits hold shade.
/// No shader reads the lifetime or corrosion budget in Cell::aux.
#[inline]
fn texel(c: &Cell) -> [u8; TEXEL] {
    [c.mat.0, (c.flags.bits() & 6) | (c.shade << 6)]
}

/// Pack only the actual rectangle, with no arena-width gaps between rows.
/// Reuse the largest allocation even when a frame has many small writes.
fn pack(grid_w: u16, cells: &[Cell], r: DirtyRect, scratch: &mut Vec<u8>) {
    let stride = usize::from(grid_w);
    let width = usize::from(r.w);
    let base = usize::from(r.y) * stride + usize::from(r.x);
    let n = bytes(r);
    if scratch.len() < n {
        scratch.resize(n, 0)
    }
    for (y, row) in scratch[..n].chunks_exact_mut(width * TEXEL).enumerate() {
        let start = base + y * stride;
        for (out, cell) in row
            .as_chunks_mut::<TEXEL>()
            .0
            .iter_mut()
            .zip(&cells[start..start + width])
        {
            *out = texel(cell);
        }
    }
}

fn upload_cells(
    mut main: ResMut<MainWorld>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    probe: Res<Probe>,
    mut marks: Local<Vec<bool>>,
    mut rects: Local<Vec<DirtyRect>>,
    mut scratch: Local<Vec<u8>>,
) {
    let t0 = Instant::now();
    let (Some(tex), Some(mode)) = (
        main.get_resource::<CellTexture>().cloned(),
        main.get_resource::<UploadMode>().copied(),
    ) else {
        return;
    };
    // Until the texture exists its initial data covers everything; keep accumulating.
    let Some(image) = gpu_images.get(tex.0.id()) else {
        return;
    };
    let Some(mut feed) = main.get_resource_mut::<CellFeed>() else {
        return;
    };
    if feed.hold {
        return;
    }
    let mut dirty = std::mem::take(&mut feed.dirty);
    let (w, h) = (feed.w, feed.h);
    let dirty_chunks = dirty.len();
    let Some(source) = main.get_resource::<WorldSource>() else {
        return;
    };
    let cells = source.cells();
    // A frame prepared for another board must never be sent using stale
    // dimensions. A replacement texture already includes its initial data.
    if source.size() != (w, h) || cells.len() != usize::from(w) * usize::from(h) {
        return;
    }
    rects.clear();
    match mode {
        UploadMode::None => {}
        UploadMode::Full if dirty.is_empty() => {}
        UploadMode::Full => rects.push(DirtyRect { x: 0, y: 0, w, h }),
        UploadMode::Rects => choose_rects((w, h), &dirty, 0, &mut marks, &mut rects),
        UploadMode::Auto => choose_rects((w, h), &dirty, WRITE_COST, &mut marks, &mut rects),
    }
    let mut packing = t0.elapsed();
    for &r in rects.iter() {
        let start = Instant::now();
        pack(w, cells, r, &mut scratch);
        packing += start.elapsed();
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &image.texture,
                mip_level: 0,
                origin: Origin3d {
                    x: u32::from(r.x),
                    y: u32::from(r.y),
                    z: 0,
                },
                aspect: TextureAspect::All,
            },
            &scratch[..bytes(r)],
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(u32::from(r.w) * TEXEL as u32),
                rows_per_image: None,
            },
            Extent3d {
                width: u32::from(r.w),
                height: u32::from(r.h),
                depth_or_array_layers: 1,
            },
        );
    }
    // Hand the (cleared) vector back to keep its allocation.
    dirty.clear();
    if let Some(mut feed) = main.get_resource_mut::<CellFeed>() {
        feed.dirty = dirty;
    }
    if let Ok(mut p) = probe.0.lock() {
        p.pack_ns = packing.as_nanos() as u64;
        p.write_ns = t0.elapsed().saturating_sub(packing).as_nanos() as u64;
        p.dirty_chunks = dirty_chunks as u32;
        p.bytes = rects.iter().map(|r| bytes(*r) as u64).sum();
        p.calls = rects.len() as u32;
    }
}

fn end_frame_probe(probe: Res<Probe>, device: Res<RenderDevice>) {
    let Ok(mut p) = probe.0.lock() else {
        return;
    };
    if p.gpu_wait {
        let _ = device.poll(bevy::render::render_resource::PollType::wait_indefinitely());
    }
    if let Some(t0) = p.frame_start {
        p.frame_cpu_ns = t0.elapsed().as_nanos() as u64;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::hint::black_box;
    use std::time::Instant;

    fn board(w: u16, h: u16) -> Vec<Cell> {
        (0..usize::from(w) * usize::from(h))
            .map(|i| Cell {
                mat: sim::MatId((i % 28) as u8),
                aux: (i * 7 % 251) as u8,
                flags: sim::CellFlags::from_bits_truncate((i % 16) as u8),
                shade: (i % 4) as u8,
            })
            .collect()
    }

    /// Chunks as the sim lists them: about `pct` percent of them, scattered.
    fn scattered(w: u16, h: u16, pct: u64, luck: &mut u64) -> Vec<DirtyRect> {
        let mut out = vec![];
        for y in (0..h).step_by(32) {
            for x in (0..w).step_by(32) {
                *luck = luck
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                if (*luck >> 33) % 100 < pct {
                    out.push(DirtyRect {
                        x,
                        y,
                        w: 32.min(w - x),
                        h: 32.min(h - y),
                    });
                }
            }
        }
        out
    }

    #[test]
    fn what_is_sent_matches_the_layout_of_the_texture() {
        let (w, h) = (96u16, 64u16);
        let cells = board(w, h);
        let rects = [
            (0, 0, w, h),
            (5, 7, 32, 32),
            (64, 0, 32, 64),
            (0, 40, w, 24),
            (90, 60, 6, 4),
        ];
        let mut scratch = Vec::new();
        for (x, y, rw, rh) in rects {
            let r = DirtyRect { x, y, w: rw, h: rh };
            pack(w, &cells, r, &mut scratch);
            for (i, pixel) in scratch[..bytes(r)].chunks_exact(2).enumerate() {
                let c = cells[(usize::from(y) + i / usize::from(rw)) * usize::from(w)
                    + usize::from(x)
                    + i % usize::from(rw)];
                assert_eq!(pixel[0], c.mat.0);
                assert_eq!(pixel[1] >> 6, c.shade);
                for flag in [sim::CellFlags::BURNING, sim::CellFlags::CHARGED] {
                    assert_eq!(pixel[1] & flag.bits() != 0, c.flags.contains(flag));
                }
            }
        }
    }

    #[test]
    fn every_dirty_chunk_is_sent_with_little_else() {
        let (mut marks, mut out, mut luck) = (vec![], vec![], 7);
        for (w, h) in [(512u16, 288u16), (1024, 576), (500, 270), (32, 32)] {
            for pct in [0, 2, 10, 30, 50, 90, 100] {
                let dirty = scattered(w, h, pct, &mut luck);
                let need: usize = dirty.iter().map(|r| bytes(*r)).sum();
                for spare in [0, WRITE_COST] {
                    choose_rects((w, h), &dirty, spare, &mut marks, &mut out);
                    let inside = |r: &DirtyRect, o: &DirtyRect| {
                        o.x <= r.x && o.y <= r.y && r.x + r.w <= o.x + o.w && r.y + r.h <= o.y + o.h
                    };
                    assert!(dirty.iter().all(|r| out.iter().any(|o| inside(r, o))));
                    assert!(out.iter().all(|o| o.x + o.w <= w && o.y + o.h <= h));
                    let sent: usize = out.iter().map(|r| bytes(*r)).sum();
                    // A write is only ever saved for less than it costs.
                    assert!(sent + out.len() * spare <= need + dirty.len() * spare);
                    if pct == 100 {
                        assert_eq!(out, [DirtyRect { x: 0, y: 0, w, h }]);
                    }
                    if spare == 0 {
                        assert_eq!(sent, need);
                    }
                }
            }
        }
    }

    /// The graphics card's copy gets only what is sent, in frames of one to twelve ticks.
    #[test]
    fn a_copy_that_only_gets_what_is_sent_keeps_up_with_a_match() {
        let data = crate::scene::GameData::load().unwrap();
        for scene in [crate::scene::Scene::Storm, crate::scene::Scene::Starter(5)] {
            let WorldSource::Sim { mut sim, .. } = WorldSource::build(scene, 7, &data).unwrap()
            else {
                panic!("no match in {scene:?}");
            };
            let mut view = crate::scene::MatchView::new(1, &sim, vec![], None);
            let (w, h) = sim.size();
            let mut copy = vec![0u8; usize::from(w) * usize::from(h) * TEXEL];
            let mut scratch = Vec::new();
            let (mut marks, mut out, mut ev, mut saved) = (vec![], vec![], vec![], 0);
            for frame in 0..60u32 {
                for tick in 0..frame % 12 + 1 {
                    let cast = sim::Act::Cast {
                        slot: (frame % 7) as u8,
                        power: 87,
                    };
                    let act = (tick == 0 && frame % 10 == 3).then_some(cast);
                    sim.tick(
                        sim::TickInput {
                            aim: 4_000,
                            act,
                            ..Default::default()
                        },
                        &mut ev,
                    );
                }
                ev.clear();
                view.sync(&mut sim, None, false);
                let mut source = WorldSource::Match(Box::new(std::mem::take(&mut view)));
                let mut dirty = vec![];
                source.drain_render_dirty(&mut dirty);
                choose_rects((w, h), &dirty, WRITE_COST, &mut marks, &mut out);
                for &r in &out {
                    pack(w, source.cells(), r, &mut scratch);
                    let len = usize::from(r.w) * TEXEL;
                    for row in 0..usize::from(r.h) {
                        let to =
                            ((usize::from(r.y) + row) * usize::from(w) + usize::from(r.x)) * TEXEL;
                        copy[to..to + len].copy_from_slice(&scratch[row * len..(row + 1) * len]);
                    }
                }
                assert!(
                    copy.as_chunks::<TEXEL>()
                        .0
                        .iter()
                        .copied()
                        .eq(sim.cells().iter().map(texel)),
                    "{scene:?}: frame {frame} left something out"
                );
                saved += usize::from(out.iter().map(|r| bytes(*r)).sum::<usize>() * 2 < copy.len());
                let WorldSource::Match(v) = source else {
                    unreachable!()
                };
                view = *v;
            }
            assert!(
                saved > 10,
                "{scene:?}: only {saved} frames sent less than half the board"
            );
        }
    }

    #[test]
    fn doubled_and_whole_rects_are_sent_once() {
        let (mut marks, mut out) = (vec![], vec![]);
        let chunk = DirtyRect {
            x: 32,
            y: 64,
            w: 32,
            h: 32,
        };
        choose_rects((512, 288), &[chunk; 40], WRITE_COST, &mut marks, &mut out);
        assert_eq!(out, [chunk]);
        let all = DirtyRect {
            x: 0,
            y: 0,
            w: 512,
            h: 288,
        };
        choose_rects(
            (512, 288),
            &[chunk, all, chunk],
            WRITE_COST,
            &mut marks,
            &mut out,
        );
        assert_eq!(out, [all]);
    }

    /// CPU cost of choosing what to send, without a graphics context.
    /// Median of 7 batches of 200 calls, in nanoseconds per call.
    #[test]
    #[ignore = "manual native cell-upload benchmark"]
    fn time_cell_rects() {
        for (w, h) in [(512u16, 288u16), (768, 432), (1024, 576)] {
            for (label, pct) in [("tenth", 10), ("half", 50), ("full", 100)] {
                let dirty = scattered(w, h, pct, &mut 7);
                let (mut marks, mut out, mut elapsed) = (vec![], vec![], vec![]);
                for _ in 0..7 {
                    let t = Instant::now();
                    for _ in 0..200 {
                        choose_rects((w, h), black_box(&dirty), WRITE_COST, &mut marks, &mut out);
                        black_box(&out);
                    }
                    elapsed.push(t.elapsed().as_nanos() / 200);
                }
                elapsed.sort_unstable();
                println!(
                    "rects {w}x{h} {label} median {} ns bytes {}",
                    elapsed[elapsed.len() / 2],
                    out.iter().map(|r| bytes(*r)).sum::<usize>()
                );
            }
        }
    }

    #[test]
    fn coalesce_dirty_if_held_caps_accumulated_rects() {
        let mut feed = CellFeed {
            w: 512,
            h: 288,
            chunks: 144,
            dirty: Vec::new(),
            hold: true,
        };
        for i in 0..500u16 {
            feed.dirty.push(DirtyRect {
                x: (i % 16) * 32,
                y: 0,
                w: 32,
                h: 32,
            });
            coalesce_dirty_if_held(&mut feed);
        }
        assert_eq!(
            feed.dirty,
            vec![DirtyRect {
                x: 0,
                y: 0,
                w: 512,
                h: 288
            }]
        );
    }
}
