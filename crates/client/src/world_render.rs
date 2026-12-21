//! World pass and cell-texture upload (tech §2.8).
//!
//! The cell grid lives on the GPU as one `Rgba8Uint` texture (R = `mat`, G = `aux`,
//! B = `flags`, A = `shade`, tech §2.3). Each frame:
//!
//! 1. **Extract** ([`extract_cells`]): take the dirty chunk rects drained from the sim, merge
//!    horizontal runs, and pack only those rows into one byte buffer in the render world. If
//!    more than half the chunks are dirty (or [`UploadMode::Full`]), pack the whole grid instead.
//!    This is the one CPU copy the split main/render worlds require.
//! 2. **Write** ([`write_cells`], `RenderSystems::PrepareResources`): one
//!    `RenderQueue::write_texture` per packed rect into the existing [`GpuImage`] texture, with
//!    `origin` = rect corner and `bytes_per_row` = rect width × 4. On WebGL2 wgpu-hal turns each
//!    into `texSubImage2D` with `UNPACK_ROW_LENGTH` (wgpu-hal 30 `gles/queue.rs`), so only the
//!    rect crosses to the GPU. The `Image` asset is never mutated after creation, so Bevy never
//!    re-uploads it.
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

/// Dirty-chunk percentage above which [`UploadMode::Auto`] switches from per-rect writes
/// to a single full-grid upload (measured 2.1×–3.7× faster `write_texture` on scattered dirty
/// frames than the old 50% cutoff).
pub const AUTO_FULL_UPLOAD_PCT: usize = 18;

/// Returns `true` when [`UploadMode::Auto`] should upload the whole grid in one write.
#[inline]
pub(crate) fn auto_full_upload(dirty_chunks: usize, total_chunks: usize) -> bool {
    dirty_chunks * 100 > total_chunks * AUTO_FULL_UPLOAD_PCT
}

/// Which upload strategy to use (spike knob; the shipped client uses `Auto`).
#[derive(Resource, Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadMode {
    /// Tech §2.8: per-rect writes, one full upload when more than 18% of chunks are dirty.
    Auto,
    /// Always per-rect writes.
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
    /// Extract: drain + merge + pack.
    pub pack_ns: u64,
    /// Render world: the `write_texture` calls.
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
            .init_resource::<CellUpload>()
            .add_systems(ExtractSchedule, extract_cells)
            .add_systems(
                Render,
                (
                    write_cells.in_set(RenderSystems::PrepareResources),
                    end_frame_probe.after(RenderSystems::Cleanup),
                ),
            );
    }
}

/// Creates the `Rgba8Uint` cell texture from the feed's initial cells.
pub fn cell_image(w: u16, h: u16, cells: &[Cell]) -> Image {
    let mut image = Image::new(
        Extent3d {
            width: u32::from(w),
            height: u32::from(h),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        cells.iter().flat_map(|c| c.to_bytes()).collect(),
        TextureFormat::Rgba8Uint,
        // Render world only: main-world bytes are dropped after the first upload, and the asset
        // is never touched again, so Bevy never re-uploads it behind our back.
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    image
}

/// Render world: this frame's packed upload.
#[derive(Resource, Default)]
struct CellUpload {
    packed: Vec<u8>,
    /// (rect, byte offset into `packed`); rows are tightly packed at `rect.w * 4` bytes.
    rects: Vec<(DirtyRect, usize)>,
    handle: Option<AssetId<Image>>,
}

fn extract_cells(
    mut main: ResMut<MainWorld>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    mut upload: ResMut<CellUpload>,
    probe: Res<Probe>,
) {
    let t0 = Instant::now();
    upload.packed.clear();
    upload.rects.clear();
    let (Some(tex), Some(mode)) = (
        main.get_resource::<CellTexture>().cloned(),
        main.get_resource::<UploadMode>().copied(),
    ) else {
        return;
    };
    // Until the texture exists its initial data covers everything; keep accumulating.
    if gpu_images.get(tex.0.id()).is_none() {
        return;
    }
    upload.handle = Some(tex.0.id());
    let Some(mut feed) = main.get_resource_mut::<CellFeed>() else {
        return;
    };
    if feed.hold {
        return;
    }
    let mut dirty = std::mem::take(&mut feed.dirty);
    let (w, h, chunks) = (feed.w, feed.h, feed.chunks);
    let dirty_chunks = dirty.len();
    let full = match mode {
        UploadMode::None => {
            dirty.clear();
            false
        }
        UploadMode::Full => dirty_chunks > 0,
        UploadMode::Auto => auto_full_upload(dirty_chunks, chunks),
        UploadMode::Rects => false,
    };
    let upload = &mut *upload;
    let Some(source) = main.get_resource::<WorldSource>() else {
        return;
    };
    let cells = source.cells();
    // A frame prepared for another board must never be packed using stale
    // dimensions. A replacement texture already includes its initial data.
    if source.size() != (w, h) || cells.len() != usize::from(w) * usize::from(h) {
        return;
    }
    if full {
        let all = DirtyRect { x: 0, y: 0, w, h };
        pack(cells, w, all, &mut upload.packed, &mut upload.rects);
    } else {
        // Chunk rects arrive row-major: merge horizontal neighbours into one wider write.
        let mut run: Option<DirtyRect> = None;
        for r in dirty.iter().copied() {
            run = match run {
                Some(mut cur) if cur.y == r.y && cur.h == r.h && cur.x + cur.w == r.x => {
                    cur.w += r.w;
                    Some(cur)
                }
                Some(cur) => {
                    pack(cells, w, cur, &mut upload.packed, &mut upload.rects);
                    Some(r)
                }
                None => Some(r),
            };
        }
        if let Some(cur) = run {
            pack(cells, w, cur, &mut upload.packed, &mut upload.rects);
        }
    }
    // Hand the (cleared) vector back to keep its allocation.
    dirty.clear();
    if let Some(mut feed) = main.get_resource_mut::<CellFeed>() {
        feed.dirty = dirty;
    }
    if let Ok(mut p) = probe.0.lock() {
        p.pack_ns = t0.elapsed().as_nanos() as u64;
        p.dirty_chunks = dirty_chunks as u32;
        p.bytes = upload.packed.len() as u64;
        p.calls = upload.rects.len() as u32;
    }
}

fn pack(
    cells: &[Cell],
    grid_w: u16,
    r: DirtyRect,
    out: &mut Vec<u8>,
    rects: &mut Vec<(DirtyRect, usize)>,
) {
    rects.push((r, out.len()));
    let gw = usize::from(grid_w);
    let rw = usize::from(r.w);
    let row_bytes = rw * 4;
    let start = out.len();
    out.reserve(row_bytes * usize::from(r.h));
    // SAFETY: `Cell` is `#[repr(C)]` with four 1-byte fields in `[mat, aux, flags, shade]`
    // order and no padding (`Cell::to_bytes` has the same order; the unit test below checks
    // the packed bytes against `to_bytes` for every rect case). `out` has room for the whole
    // rect, the source rows are inside `cells`, and `u8` has alignment 1.
    unsafe {
        let mut dst = out.as_mut_ptr().add(start);
        for y in usize::from(r.y)..usize::from(r.y + r.h) {
            let row = &cells[y * gw + usize::from(r.x)..y * gw + usize::from(r.x) + rw];
            std::ptr::copy_nonoverlapping(row.as_ptr().cast::<u8>(), dst, row_bytes);
            dst = dst.add(row_bytes);
        }
        out.set_len(start + row_bytes * usize::from(r.h));
    }
}

fn write_cells(
    upload: Res<CellUpload>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    queue: Res<RenderQueue>,
    probe: Res<Probe>,
) {
    let t0 = Instant::now();
    let Some(image) = upload.handle.and_then(|h| gpu_images.get(h)) else {
        return;
    };
    for &(r, offset) in &upload.rects {
        let len = usize::from(r.w) * usize::from(r.h) * 4;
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
            &upload.packed[offset..offset + len],
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(u32::from(r.w) * 4),
                rows_per_image: None,
            },
            Extent3d {
                width: u32::from(r.w),
                height: u32::from(r.h),
                depth_or_array_layers: 1,
            },
        );
    }
    if let Ok(mut p) = probe.0.lock() {
        p.write_ns = t0.elapsed().as_nanos() as u64;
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

    #[test]
    fn pack_matches_cell_to_bytes_layout() {
        let (w, h) = (96u16, 64u16);
        let cells: Vec<Cell> = (0..usize::from(w) * usize::from(h))
            .map(|i| Cell {
                mat: sim::MatId((i % 28) as u8),
                aux: (i * 7 % 251) as u8,
                flags: sim::CellFlags::from_bits_truncate((i % 16) as u8),
                shade: (i % 4) as u8,
            })
            .collect();
        let rects = [
            DirtyRect { x: 0, y: 0, w, h },
            DirtyRect {
                x: 5,
                y: 7,
                w: 32,
                h: 32,
            },
            DirtyRect {
                x: 64,
                y: 0,
                w: 32,
                h: 64,
            },
            DirtyRect {
                x: 0,
                y: 40,
                w,
                h: 24,
            },
            DirtyRect {
                x: 90,
                y: 60,
                w: 6,
                h: 4,
            },
        ];
        for r in rects {
            let mut packed = Vec::new();
            let mut out_rects = Vec::new();
            pack(&cells, w, r, &mut packed, &mut out_rects);
            let mut expected = Vec::new();
            for y in r.y..r.y + r.h {
                let row = &cells[usize::from(y) * usize::from(w) + usize::from(r.x)
                    ..usize::from(y) * usize::from(w) + usize::from(r.x + r.w)];
                expected.extend(row.iter().flat_map(|c| c.to_bytes()));
            }
            assert_eq!(packed, expected, "rect {r:?}");
            assert_eq!(out_rects, vec![(r, 0)]);
        }
    }

    /// CPU cost of packing cells for the GPU texture upload, without a graphics context.
    /// Median of 7 batches of 200 calls, in nanoseconds per call.
    #[test]
    #[ignore = "manual native cell-upload packing benchmark"]
    fn time_cell_pack() {
        for (w, h) in [(512u16, 288u16), (768, 432), (1024, 576)] {
            let cells: Vec<Cell> = (0..usize::from(w) * usize::from(h))
                .map(|i| Cell {
                    mat: sim::MatId((i % 28) as u8),
                    aux: (i % 5) as u8,
                    flags: sim::CellFlags::empty(),
                    shade: (i % 3) as u8,
                })
                .collect();
            let cases = [
                ("full", DirtyRect { x: 0, y: 0, w, h }),
                (
                    "row-runs",
                    DirtyRect {
                        x: 0,
                        y: h / 2,
                        w,
                        h: 32.min(h - h / 2),
                    },
                ),
                (
                    "chunk",
                    DirtyRect {
                        x: 0,
                        y: 0,
                        w: 32.min(w),
                        h: 32.min(h),
                    },
                ),
            ];
            for (label, rect) in cases {
                let mut out = Vec::new();
                let mut rects = Vec::new();
                let mut elapsed = Vec::new();
                for batch in 0..7 {
                    let t = Instant::now();
                    for _ in 0..200 {
                        out.clear();
                        rects.clear();
                        pack(black_box(&cells), w, rect, &mut out, &mut rects);
                        black_box(&out);
                    }
                    let ns = t.elapsed().as_nanos() / 200;
                    if batch >= 1 {
                        elapsed.push(ns);
                    }
                }
                elapsed.sort_unstable();
                println!(
                    "pack {w}x{h} {label} median {} ns bytes {}",
                    elapsed[elapsed.len() / 2],
                    usize::from(rect.w) * usize::from(rect.h) * 4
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

    #[test]
    fn auto_full_upload_threshold_is_18_percent() {
        // Canonical 512×288 grid has 16×9 = 144 chunks; 18% = 25.92.
        assert!(!auto_full_upload(0, 144));
        assert!(!auto_full_upload(25, 144));
        assert!(auto_full_upload(26, 144));
    }
}
