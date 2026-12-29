//! C3 light and atmosphere pass (tech §2.8, UA §1.3, CD §5.1).
//!
//! Three small offscreen passes and one composite, all plain cameras + `Material2d` quads (no
//! render-graph nodes, so it runs unchanged on WebGL2):
//!
//! 1. **Emissive** (`light.wesl`, quarter res, `bloom_downsample`): each texel averages the
//!    emissive glow of its `ds × ds` cells straight from the cell texture + LUT (row 4 B
//!    emissive %, row 6 glow colour; `BURNING`/`CHARGED` flags add fire/arc glow), flickers
//!    `Flicker` materials, and adds the cosmetic point [`Lights`] (projectiles, spell tips,
//!    explosion flashes, sparks) that juice queues each frame. It covers the world target plus
//!    a [`MARGIN`] so lights just off-screen still spill in.
//! 2. **Blur H**, 3. **Blur V** (`blur.wesl`): separable Gaussian, `bloom_radius` texels.
//! 4. **Composite** (`post.wesl`, camera order −1, cell resolution): the world target lit by
//!    the light buffer (bilinear), plus
//!    skyline-masked diagonal rain in cell space, vignette and film grain.
//!
//! The light buffer is `Rgba8UnormSrgb` holding `light / 2` (no float render targets on WebGL2
//! without extensions, and a linear `Rgba8Unorm` camera target needs `VIEW_FORMATS`, which
//! WebGL2 lacks; sRGB storage also gives the dark end more precision).
//! With every switch off ([`crate::config::Fx::post`]) none of this
//! is spawned and C2's sprite blit draws the world as before.

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat, TextureUsages,
};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{Material2d, Material2dPlugin};
use content::present::{Lighting, RenderConsts};
use content::schema::ContentSet;
use sim::Phase;

use crate::camera::{WorldBlit, WorldBlitHalf, WorldCamera, half_rect};
use crate::config::{Config, ShowStage};
use crate::game::{Actors, GameSet};
use crate::palette::hex_linear;
use crate::render_order::{after_images, retarget};
use crate::scene::{GameData, WorldSource};
use crate::world_render::{CellFeed, CellTexture};

/// Extra cells of light buffer around the world target on each side.
pub const MARGIN: u32 = 32;
/// Max cosmetic point lights per frame (uniform array size).
pub const MAX_LIGHTS: usize = 48;

const COMPOSITE_LAYER: usize = 27;
const EMIT_LAYER: usize = 28;
const BLUR_H_LAYER: usize = 29;
const BLUR_V_LAYER: usize = 30;

/// One cosmetic point light, cell coordinates (x right, y down).
#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub cell: Vec2,
    /// Linear RGB, pre-multiplied by intensity.
    pub color: Vec3,
    /// Falloff radius in cells.
    pub radius: f32,
}

/// Lights queued this frame (cleared by the post pass after upload).
#[derive(Resource, Default, Debug)]
pub struct Lights(pub Vec<Light>);

/// Transient full-screen impact flash & dynamic bloom/exposure spike driven by `juice.rs`.
#[derive(Resource, Default, Debug, Clone, Copy, PartialEq)]
pub struct PostImpact {
    /// Linear RGB full-screen flash tint (pre-scaled by intensity).
    pub flash_rgb: Vec3,
    /// Extra additive bloom strength boost during detonations and Ultimate casts.
    pub bloom_boost: f32,
    /// Extra exposure / incandescent core boost during detonations and Ultimate casts.
    pub exposure_boost: f32,
}

/// Applies the `reduced_flash` safety cap right before post-pass uniform upload:
/// strictly zeros out full-screen bright white flash and caps dynamic bloom/exposure spikes.
pub fn sanitize_post_impact(imp: PostImpact, reduced_flash: bool) -> PostImpact {
    if reduced_flash {
        PostImpact {
            flash_rgb: Vec3::ZERO,
            bloom_boost: imp.bloom_boost.clamp(0.0, 0.15),
            exposure_boost: imp.exposure_boost.clamp(0.0, 0.05),
        }
    } else {
        PostImpact {
            flash_rgb: imp.flash_rgb.max(Vec3::ZERO),
            bloom_boost: imp.bloom_boost.max(0.0),
            exposure_boost: imp.exposure_boost.max(0.0),
        }
    }
}

#[derive(Clone, Copy, Debug, ShaderType)]
pub struct EmitParams {
    /// xy cell of light texel (0, 0)'s top-left corner, z downsample, w light count.
    pub origin: Vec4,
    /// xy grid size, z/w flicker Hz range.
    pub grid: Vec4,
    /// x flicker depth (fraction).
    pub misc: Vec4,
    /// xyz pos (cells) + radius, then linear colour, per light.
    pub lights: [Vec4; MAX_LIGHTS * 2],
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct EmitMaterial {
    #[texture(0, sample_type = "u_int")]
    pub cells: Handle<Image>,
    #[texture(1, sample_type = "float", filterable = false)]
    pub lut: Handle<Image>,
    #[uniform(2)]
    pub params: EmitParams,
}

impl Material2d for EmitMaterial {
    fn fragment_shader() -> ShaderRef {
        shader(embedded_path!("light.wesl"))
    }
}

/// Max symmetric bilinear tap pairs on each side of the center tap (covers radius up to 12).
pub const MAX_BLUR_PAIRS: usize = 6;

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct BlurParams {
    /// xy step direction (texels), z center weight, w pair count (0..=MAX_BLUR_PAIRS).
    pub dir: Vec4,
    /// Precomputed symmetric bilinear taps: x = offset (texels), y = combined weight.
    pub taps: [Vec4; MAX_BLUR_PAIRS],
}

/// Precomputes normalized symmetric bilinear Gaussian tap pairs so `blur.wesl` runs with
/// zero `exp()` calls and roughly half the texture fetches (7 fetches for radius 6).
pub fn blur_params(step: Vec2, sigma: f32, radius: i32) -> BlurParams {
    let s = sigma.max(0.5);
    let r = radius.clamp(0, (MAX_BLUR_PAIRS * 2) as i32) as usize;
    let k = -0.5 / (s * s);
    let mut w = [0.0f32; MAX_BLUR_PAIRS * 2 + 1];
    w[0] = 1.0;
    let mut wsum = 1.0f32;
    for (i, wi) in w.iter_mut().enumerate().take(r + 1).skip(1) {
        let v = ((i * i) as f32 * k).exp();
        *wi = v;
        wsum += 2.0 * v;
    }
    let inv = 1.0 / wsum;
    let mut taps = [Vec4::ZERO; MAX_BLUR_PAIRS];
    let mut count = 0usize;
    let mut i = 1usize;
    while i <= r && count < MAX_BLUR_PAIRS {
        if i < r {
            let wa = w[i] * inv;
            let wb = w[i + 1] * inv;
            let wp = wa + wb;
            let op = (wa * i as f32 + wb * (i + 1) as f32) / wp;
            taps[count] = Vec4::new(op, wp, 0.0, 0.0);
            i += 2;
        } else {
            taps[count] = Vec4::new(i as f32, w[i] * inv, 0.0, 0.0);
            i += 1;
        }
        count += 1;
    }
    BlurParams {
        dir: Vec4::new(step.x, step.y, w[0] * inv, count as f32),
        taps,
    }
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct BlurMaterial {
    #[texture(0)]
    #[sampler(2)]
    pub src: Handle<Image>,
    #[uniform(1)]
    pub params: BlurParams,
}

impl Material2d for BlurMaterial {
    fn fragment_shader() -> ShaderRef {
        shader(embedded_path!("blur.wesl"))
    }
}

#[derive(Clone, Copy, Debug, Default, ShaderType)]
pub struct PostParams {
    /// xy world target size (cells), zw grid cell of target texel (0, 0).
    pub target: Vec4,
    /// x margin (cells), y downsample, zw light buffer size (texels).
    pub light: Vec4,
    /// xy grid size, z feature bits, w unused.
    pub grid: Vec4,
    /// x light gain, y bloom strength, z vignette, w grain.
    pub shade: Vec4,
    /// x drop chance per lane cycle (whole rain), y speed (cells/s), z slant (tan, with
    /// wind), w splash alpha.
    pub rain: Vec4,
    pub rain_color: Vec4,
    /// Front and back rain layers: x min length, y max length, z alpha, w share of the drops.
    pub rain_fg: Vec4,
    pub rain_bg: Vec4,
    /// x/y vignette ramp start/end (fraction of the half-diagonal).
    pub vignette: Vec4,
    /// rgb linear full-screen impact flash tint, w dynamic exposure/core boost.
    pub impact_flash: Vec4,
}

impl PostParams {
    pub const LIGHT: u32 = 1;
    pub const RAIN: u32 = 2;
    pub const VIGNETTE: u32 = 4;
    pub const GRAIN: u32 = 8;
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PostMaterial {
    #[texture(0, sample_type = "float", filterable = false)]
    pub world: Handle<Image>,
    #[texture(1)]
    #[sampler(2)]
    pub light: Handle<Image>,
    #[texture(3, sample_type = "u_int")]
    pub skyline: Handle<Image>,
    #[uniform(4)]
    pub params: PostParams,
}

impl Material2d for PostMaterial {
    fn fragment_shader() -> ShaderRef {
        shader(embedded_path!("post.wesl"))
    }
}

fn shader(path: std::path::PathBuf) -> ShaderRef {
    ShaderRef::Path(AssetPath::from_path_buf(path).with_source("embedded"))
}

/// `render.ron` `lighting`, or the values Neon set for C3 when the block is absent.
pub fn lighting(r: &RenderConsts) -> Lighting {
    r.lighting.clone().unwrap_or(Lighting {
        gain: 2.2,
        flicker_pct: 8,
        wand_tip: (10, 0.55),
        eyes: (4, 0.35),
        projectile: (12, 18, 0.85),
        explosion: (36, 48),
        explosion_frames: 10,
        reduced_flash_max: 0.45,
        vignette_radius_pct: (65, 100),
    })
}

/// Which materials stop rain (solids, powders, liquids), by id.
pub fn rain_blockers(set: &ContentSet) -> [bool; 256] {
    let mut t = [false; 256];
    for m in &set.materials {
        if m.id != 0 && matches!(m.phase, Phase::Solid | Phase::Powder | Phase::Liquid) {
            t[usize::from(m.id)] = true;
        }
    }
    t
}

/// First blocking row of each column (`h` when open to the floor).
/// Scans rows left to right so cell reads stay contiguous; resolved columns are skipped.
pub fn skyline(cells: &[sim::Cell], w: u16, h: u16, blocks: &[bool; 256], out: &mut Vec<u16>) {
    let (w, hh) = (usize::from(w), usize::from(h));
    out.clear();
    out.resize(w, h);
    let mut remaining = w;
    for y in 0..hh {
        let row = &cells[y * w..(y + 1) * w];
        for (x, cell) in row.iter().enumerate() {
            if out[x] == h && blocks[usize::from(cell.mat.0)] {
                out[x] = y as u16;
                remaining -= 1;
            }
        }
        if remaining == 0 {
            break;
        }
    }
}

/// Rescans only columns marked true in `dirty_cols`, clearing each mark and updating `out` in
/// place. Returns `true` if at least one column's first blocking row changed.
pub fn skyline_columns(
    cells: &[sim::Cell],
    w: u16,
    h: u16,
    blocks: &[bool; 256],
    dirty_cols: &mut [bool],
    active: &mut Vec<usize>,
    out: &mut [u16],
) -> bool {
    let (wu, hh) = (usize::from(w), usize::from(h));
    active.clear();
    for (x, dirty) in dirty_cols.iter_mut().take(wu).enumerate() {
        if *dirty {
            *dirty = false;
            active.push(x);
        }
    }
    if active.is_empty() {
        return false;
    }
    let mut changed = false;
    for y in 0..hh {
        let row = &cells[y * wu..(y + 1) * wu];
        let y16 = y as u16;
        active.retain(|&x| {
            if blocks[usize::from(row[x].mat.0)] {
                if out[x] != y16 {
                    out[x] = y16;
                    changed = true;
                }
                false
            } else {
                true
            }
        });
        if active.is_empty() {
            break;
        }
    }
    for &x in active.iter() {
        if out[x] != h {
            out[x] = h;
            changed = true;
        }
    }
    changed
}

#[derive(Resource)]
struct Post {
    emit: Handle<EmitMaterial>,
    blur_h: Handle<BlurMaterial>,
    blur_v: Handle<BlurMaterial>,
    post: Handle<PostMaterial>,
    skyline_img: Handle<Image>,
    blocks: [bool; 256],
    skyline: Vec<u16>,
    skyline_scratch: Vec<u16>,
    /// Columns whose cell at or above the current skyline changed since the last scan.
    skyline_dirty_cols: Vec<bool>,
    /// Reusable column-index list for incremental skyline scans.
    skyline_active_cols: Vec<usize>,
    /// True on boot, grid resize, rain resume, or when no dirty-rect feed is available.
    skyline_full_rescan: bool,
    /// A cell changed since the last skyline scan (dirty rects may be drained on non-scan frames).
    skyline_dirty: bool,
    /// Rain was enabled on the previous frame (resuming rain must rescan the skyline).
    prev_rain: bool,
    /// Light buffer size in texels.
    lsize: UVec2,
    /// Final blurred light buffer (`BLUR_V` target), for `?show=light`.
    light_out: Handle<Image>,
    world_rt: Option<Handle<Image>>,
    /// The composited cell-res picture C2's blit shows, and its size.
    out: Handle<Image>,
    out_size: UVec2,
    out_int_scale: bool,
    frame: u32,
}

impl Post {
    /// Records changed columns from this frame's dirty rects (ignoring rects strictly below the
    /// current skyline), latches rain resumption, and reports whether this frame should scan.
    fn record_skyline_dirty(
        &mut self,
        rain: bool,
        w: u16,
        dirty: Option<&[sim::DirtyRect]>,
    ) -> bool {
        let wu = usize::from(w);
        if rain && !self.prev_rain {
            self.skyline_dirty = true;
            self.skyline_full_rescan = true;
        }
        self.prev_rain = rain;
        if !rain {
            if dirty.is_none_or(|d| !d.is_empty()) {
                self.skyline_dirty = true;
                self.skyline_full_rescan = true;
            }
            return false;
        }
        if self.skyline.len() != wu {
            self.skyline_dirty = true;
            self.skyline_full_rescan = true;
            return true;
        }
        if !self.skyline_full_rescan {
            match dirty {
                None => {
                    self.skyline_dirty = true;
                    self.skyline_full_rescan = true;
                }
                Some(rects) if !rects.is_empty() => {
                    if self.skyline_dirty_cols.len() != wu {
                        self.skyline_dirty_cols.resize(wu, false);
                    }
                    for r in rects {
                        let x0 = usize::from(r.x).min(wu);
                        let x1 = usize::from(r.x.saturating_add(r.w)).min(wu);
                        if x0 == 0 && x1 >= wu && r.y == 0 {
                            self.skyline_dirty = true;
                            self.skyline_full_rescan = true;
                            break;
                        }
                        for x in x0..x1 {
                            if r.y <= self.skyline[x] {
                                self.skyline_dirty_cols[x] = true;
                                self.skyline_dirty = true;
                            }
                        }
                    }
                }
                Some(_) => {}
            }
        }
        self.frame % 4 == 1 && self.skyline_dirty
    }
}

#[derive(Component)]
struct PassCamera(usize);

pub struct PostPlugin;

impl Plugin for PostPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "light.wesl");
        embedded_asset!(app, "blur.wesl");
        embedded_asset!(app, "post.wesl");
        app.init_resource::<Lights>().init_resource::<PostImpact>();
        let cfg = app.world().resource::<Config>();
        if cfg.fx_override && !cfg.fx.post() {
            return;
        }
        after_images::<EmitMaterial>(app);
        after_images::<BlurMaterial>(app);
        after_images::<PostMaterial>(app);
        app.add_plugins((
            Material2dPlugin::<EmitMaterial>::default(),
            Material2dPlugin::<BlurMaterial>::default(),
            Material2dPlugin::<PostMaterial>::default(),
        ))
        .add_systems(PostStartup, setup)
        .add_systems(
            Update,
            resize_grid.after(GameSet::Tick).before(GameSet::Sprites),
        )
        .add_systems(Update, update.after(GameSet::Sprites));
    }
}

fn light_target(images: &mut Assets<Image>, size: UVec2) -> Handle<Image> {
    let mut img = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    img.sampler = ImageSampler::linear();
    images.add(img)
}

fn cell_target(images: &mut Assets<Image>, size: UVec2, int_scale: bool) -> Handle<Image> {
    let mut img = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    img.sampler = if int_scale {
        ImageSampler::nearest()
    } else {
        ImageSampler::linear()
    };
    images.add(img)
}

fn quad_camera(
    commands: &mut Commands,
    order: isize,
    layer: usize,
    target: Handle<Image>,
    is_active: bool,
) {
    commands.spawn((
        Camera2d,
        Camera {
            order,
            is_active,
            clear_color: ClearColorConfig::Custom(Color::BLACK),
            ..default()
        },
        RenderTarget::Image(target.into()),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::Fixed {
                width: 1.0,
                height: 1.0,
            },
            ..OrthographicProjection::default_2d()
        }),
        Tonemapping::None,
        Msaa::Off,
        RenderLayers::layer(layer),
        PassCamera(layer),
    ));
}

fn new_skyline(images: &mut Assets<Image>, gw: u16) -> Handle<Image> {
    let mut skyline_img = Image::new(
        Extent3d {
            width: u32::from(gw),
            height: 1,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![0; usize::from(gw) * 4],
        TextureFormat::Rgba8Uint,
        RenderAssetUsages::default(),
    );
    skyline_img.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    images.add(skyline_img)
}

/// Light emission reads the arena texture directly. The rain occlusion strip
/// is one pixel wide per arena column. Both follow a resized cell texture,
/// even when a quality tier currently hides the relevant effect.
fn resize_grid(
    mut post: ResMut<Post>,
    texture: Res<CellTexture>,
    source: Res<WorldSource>,
    mut images: ResMut<Assets<Image>>,
    mut emits: ResMut<Assets<EmitMaterial>>,
    mut posts: ResMut<Assets<PostMaterial>>,
) {
    if !texture.is_changed() {
        return;
    }
    let (w, h) = source.size();
    let Some(mut emit) = emits.get_mut(&post.emit) else {
        return;
    };
    if emit.cells == texture.0 {
        return;
    }
    emit.cells = texture.0.clone();
    emit.params.grid.x = f32::from(w);
    emit.params.grid.y = f32::from(h);
    post.skyline.clear();
    post.skyline_dirty_cols.clear();
    post.skyline_full_rescan = true;
    post.skyline_dirty = true;
    post.skyline_img = new_skyline(&mut images, w);
    if let Some(mut composite) = posts.get_mut(&post.post) {
        composite.skyline = post.skyline_img.clone();
        composite.params.grid.x = f32::from(w);
        composite.params.grid.y = f32::from(h);
    }
}

#[allow(clippy::too_many_arguments)]
fn setup(
    mut commands: Commands,
    cfg: Res<Config>,
    data: Res<GameData>,
    cells: Res<CellTexture>,
    source: Res<WorldSource>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut emits: ResMut<Assets<EmitMaterial>>,
    mut blurs: ResMut<Assets<BlurMaterial>>,
    mut posts: ResMut<Assets<PostMaterial>>,
) {
    let r = &data.present.render;
    let (gw, gh) = source.size();
    let lsize = UVec2::splat(2);
    let a = light_target(&mut images, lsize);
    let b = light_target(&mut images, lsize);
    let c = light_target(&mut images, lsize);
    let lut = images.add(crate::palette::lut_image(&data.set, r));
    let ds = f32::from(r.bloom_downsample.max(1));
    let grid = Vec4::new(f32::from(gw), f32::from(gh), r.flicker_hz.0, r.flicker_hz.1);
    let emit = emits.add(EmitMaterial {
        cells: cells.0.clone(),
        lut,
        params: EmitParams {
            origin: Vec4::new(0.0, 0.0, ds, 0.0),
            grid,
            misc: Vec4::new(f32::from(lighting(r).flicker_pct) / 100.0, 0.0, 0.0, 0.0),
            lights: [Vec4::ZERO; MAX_LIGHTS * 2],
        },
    });
    let sigma = r.bloom_radius.max(0.5);
    let taps = (sigma * 2.0).ceil().min((MAX_BLUR_PAIRS * 2) as f32) as i32;
    let blur_h = blurs.add(BlurMaterial {
        src: a.clone(),
        params: blur_params(Vec2::X, sigma, taps),
    });
    let blur_v = blurs.add(BlurMaterial {
        src: b.clone(),
        params: blur_params(Vec2::Y, sigma, taps),
    });
    let skyline_img = new_skyline(&mut images, gw);
    let fx = cfg.fx;
    let mut feats = 0;
    for (on, bit) in [
        (fx.light, PostParams::LIGHT),
        (fx.rain, PostParams::RAIN),
        (fx.vignette, PostParams::VIGNETTE),
        (fx.grain, PostParams::GRAIN),
    ] {
        if on {
            feats |= bit;
        }
    }
    let rain = &r.rain;
    // Drops per lane cycle: `density` drops per 100 columns per second over lanes that each
    // pass `speed / RAIN_PERIOD` cycles per second (RAIN_PERIOD = 64 in post.wesl).
    let chance = (f32::from(rain.density) / 100.0) * 64.0 / rain.speed.max(1.0);
    let mut rain_color = hex_linear(&rain.color);
    rain_color.w = f32::from(rain.alpha_pct) / 100.0;
    let layer = |i: usize, share: f32| {
        rain.layers.get(i).map_or(Vec4::ZERO, |l| {
            Vec4::new(
                f32::from(l.len.0),
                f32::from(l.len.1.max(l.len.0)),
                f32::from(l.alpha_pct) / 100.0,
                share,
            )
        })
    };
    let (rain_fg, rain_bg) = if rain.layers.is_empty() {
        (Vec4::new(5.0, 5.0, rain_color.w, 1.0), Vec4::ZERO)
    } else if rain.layers.len() == 1 {
        (layer(0, 1.0), Vec4::ZERO)
    } else {
        (layer(0, 0.4), layer(1, 0.6))
    };
    let lit = lighting(r);
    let post = posts.add(PostMaterial {
        world: images.add(Image::new_target_texture(
            2,
            2,
            TextureFormat::Rgba8UnormSrgb,
            None,
        )),
        light: c.clone(),
        skyline: skyline_img.clone(),
        params: PostParams {
            target: Vec4::ZERO,
            light: Vec4::new(MARGIN as f32, ds, 2.0, 2.0),
            grid: Vec4::new(f32::from(gw), f32::from(gh), feats as f32, 0.0),
            shade: Vec4::new(
                lit.gain,
                r.bloom_strength,
                f32::from(r.vignette_pct) / 100.0,
                f32::from(r.grain_pct) / 100.0,
            ),
            rain: Vec4::new(
                chance.min(1.0),
                rain.speed,
                rain.angle_deg.to_radians().tan(),
                f32::from(rain.splash_pct) / 100.0,
            ),
            rain_color,
            rain_fg,
            rain_bg,
            vignette: Vec4::new(
                f32::from(lit.vignette_radius_pct.0) / 100.0,
                f32::from(lit.vignette_radius_pct.1.max(lit.vignette_radius_pct.0 + 1)) / 100.0,
                0.0,
                0.0,
            ),
            impact_flash: Vec4::ZERO,
        },
    });

    let quad = meshes.add(Rectangle::new(1.0, 1.0));
    let light_out = c.clone();
    // Always spawn the 3 light cameras (respecting initial `fx.light` via `is_active`) so
    // toggling Emissive Glow on at runtime works even if persisted off at boot.
    quad_camera(&mut commands, -6, EMIT_LAYER, a, fx.light);
    quad_camera(&mut commands, -5, BLUR_H_LAYER, b, fx.light);
    quad_camera(&mut commands, -4, BLUR_V_LAYER, c, fx.light);
    commands.spawn((
        Mesh2d(quad.clone()),
        MeshMaterial2d(emit.clone()),
        RenderLayers::layer(EMIT_LAYER),
    ));
    commands.spawn((
        Mesh2d(quad.clone()),
        MeshMaterial2d(blur_h.clone()),
        RenderLayers::layer(BLUR_H_LAYER),
    ));
    commands.spawn((
        Mesh2d(quad.clone()),
        MeshMaterial2d(blur_v.clone()),
        RenderLayers::layer(BLUR_V_LAYER),
    ));
    // After the world camera (−2, camera.rs); C2's blit then shows `out` instead of the raw
    // world target whenever any post feature is active.
    let out = cell_target(&mut images, UVec2::splat(2), cfg.int_scale);
    quad_camera(
        &mut commands,
        -1,
        COMPOSITE_LAYER,
        out.clone(),
        cfg.fx.post(),
    );
    commands.spawn((
        Mesh2d(quad),
        MeshMaterial2d(post.clone()),
        RenderLayers::layer(COMPOSITE_LAYER),
    ));
    commands.insert_resource(Post {
        emit,
        blur_h,
        blur_v,
        post,
        skyline_img,
        blocks: rain_blockers(&data.set),
        skyline: Vec::new(),
        skyline_scratch: Vec::new(),
        skyline_dirty_cols: Vec::new(),
        skyline_active_cols: Vec::new(),
        skyline_full_rescan: true,
        skyline_dirty: false,
        prev_rain: false,
        lsize,
        light_out,
        world_rt: None,
        out,
        out_size: UVec2::splat(2),
        out_int_scale: cfg.int_scale,
        frame: 0,
    });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn update(
    mut post: ResMut<Post>,
    cfg: Res<Config>,
    data: Res<GameData>,
    actors: Res<Actors>,
    stage: (
        Res<WorldSource>,
        Option<Res<crate::hub::Lab>>,
        Option<Res<CellFeed>>,
    ),
    impact: Option<Res<PostImpact>>,
    mut lights: ResMut<Lights>,
    mut images: ResMut<Assets<Image>>,
    mut emits: ResMut<Assets<EmitMaterial>>,
    mut blurs: ResMut<Assets<BlurMaterial>>,
    mut posts: ResMut<Assets<PostMaterial>>,
    mut color_mats: ResMut<Assets<ColorMaterial>>,
    world_cam: Query<(&Transform, &RenderTarget), With<WorldCamera>>,
    mut blit_sprites: Query<(&mut Sprite, Option<&WorldBlitHalf>), With<WorldBlit>>,
    blit_meshes: Query<&MeshMaterial2d<ColorMaterial>, With<WorldBlit>>,
    mut pass_cams: Query<
        (&PassCamera, &mut RenderTarget, &mut Projection, &mut Camera),
        Without<WorldCamera>,
    >,
) {
    let (source, lab, feed) = stage;
    // Look out from the dry gallery. The ordinary weather preference
    // still applies as soon as a player enters Practice or a match.
    let rain = cfg.fx.rain && !lab.is_some_and(|lab| lab.visible);
    let raw_imp = impact.as_deref().copied().unwrap_or_default();
    let imp = sanitize_post_impact(raw_imp, cfg.fx.reduced_flash);
    let has_impact = imp.exposure_boost > 0.001 || imp.flash_rgb.length_squared() > 0.00001;
    let post_active = cfg.fx.light
        || rain
        || cfg.fx.vignette
        || cfg.fx.grain
        || cfg.fx.colorblind > 0
        || has_impact;
    let post = &mut *post;
    post.frame = post.frame.wrapping_add(1);
    let Ok((cam_tf, RenderTarget::Image(world_rt))) = world_cam.single() else {
        lights.0.clear();
        return;
    };
    let Some(size) = images.get(&world_rt.handle).map(|i| i.size()) else {
        lights.0.clear();
        return;
    };
    let (gw, gh) = actors.size;
    // The composite output tracks the world target's size and Pixel Scale sampler mode.
    if post_active {
        if size != post.out_size {
            post.out_size = size;
            post.out_int_scale = cfg.int_scale;
            post.out = cell_target(&mut images, size, cfg.int_scale);
            for (pc, mut target, mut projection, _) in &mut pass_cams {
                if pc.0 == COMPOSITE_LAYER {
                    retarget(&mut target, &mut projection, post.out.clone());
                }
            }
        } else if post.out_int_scale != cfg.int_scale {
            post.out_int_scale = cfg.int_scale;
            if let Some(mut img) = images.get_mut(&post.out) {
                img.sampler = if cfg.int_scale {
                    ImageSampler::nearest()
                } else {
                    ImageSampler::linear()
                };
            }
        }
    }
    // Toggle offscreen light & composite cameras at runtime (skipping composite saves ~0.3 ms/frame).
    for (pc, _, _, mut cam) in &mut pass_cams {
        let want = match pc.0 {
            EMIT_LAYER | BLUR_H_LAYER | BLUR_V_LAYER => cfg.fx.light,
            COMPOSITE_LAYER => post_active,
            _ => continue,
        };
        if cam.is_active != want {
            cam.is_active = want;
        }
    }
    // Grid cell of target texel (0, 0): the camera sits on whole world units.
    let whole = cam_tf.translation.truncate();
    let origin = Vec2::new(
        whole.x - size.x as f32 / 2.0 + f32::from(gw) / 2.0,
        f32::from(gh) / 2.0 - (whole.y + size.y as f32 / 2.0),
    );

    // Skyline: every 4th frame is plenty for rain. Record changed columns each frame (dirty rects
    // are drained every frame, not only on scan frames), scan only changed columns when due, and
    // only touch the image asset when a column's blocking row actually changed.
    let (w, h) = source.size();
    let dirty = feed.as_deref().map(|f| f.dirty.as_slice());
    if post.record_skyline_dirty(rain, w, dirty) {
        let changed = if post.skyline_full_rescan || post.skyline.len() != usize::from(w) {
            skyline(
                source.cells(),
                w,
                h,
                &post.blocks,
                &mut post.skyline_scratch,
            );
            let diff = post.skyline_scratch != post.skyline;
            if diff {
                std::mem::swap(&mut post.skyline, &mut post.skyline_scratch);
            }
            post.skyline_dirty_cols.clear();
            post.skyline_dirty_cols.resize(usize::from(w), false);
            post.skyline_full_rescan = false;
            diff
        } else {
            skyline_columns(
                source.cells(),
                w,
                h,
                &post.blocks,
                &mut post.skyline_dirty_cols,
                &mut post.skyline_active_cols,
                &mut post.skyline,
            )
        };
        if changed
            && let Some(mut img) = images.get_mut(&post.skyline_img)
            && let Some(data) = img.data.as_mut()
        {
            for (px, &y) in data.chunks_exact_mut(4).zip(&post.skyline) {
                px[0] = y as u8;
                px[1] = (y >> 8) as u8;
            }
        }
        post.skyline_dirty = false;
    }

    let ds = posts
        .get(&post.post)
        .map_or(4.0, |m| m.params.light.y)
        .max(1.0);
    let lsize = ((size + UVec2::splat(2 * MARGIN)).as_vec2() / ds)
        .ceil()
        .as_uvec2()
        .max(UVec2::splat(2));
    let mut fresh: [Option<Handle<Image>>; 3] = [None, None, None];
    if cfg.fx.light {
        let resized = lsize != post.lsize;
        if resized {
            post.lsize = lsize;
            for f in &mut fresh {
                *f = Some(light_target(&mut images, lsize));
            }
            for (pc, mut target, mut projection, _) in &mut pass_cams {
                let i = match pc.0 {
                    EMIT_LAYER => 0,
                    BLUR_H_LAYER => 1,
                    BLUR_V_LAYER => 2,
                    _ => continue,
                };
                if let Some(h) = &fresh[i] {
                    retarget(&mut target, &mut projection, h.clone());
                }
            }
            if let Some(mut m) = blurs.get_mut(&post.blur_h)
                && let Some(h) = &fresh[0]
            {
                m.src = h.clone();
            }
            if let Some(mut m) = blurs.get_mut(&post.blur_v)
                && let Some(h) = &fresh[1]
            {
                m.src = h.clone();
            }
            if let Some(h) = &fresh[2] {
                post.light_out = h.clone();
            }
        }

        let o = origin - Vec2::splat(MARGIN as f32);
        let n = lights.0.len().min(MAX_LIGHTS);
        let want_origin = Vec4::new(o.x, o.y, ds, n as f32);
        let mut emit_changed = false;
        if let Some(m) = emits.get(&post.emit) {
            if m.params.origin != want_origin {
                emit_changed = true;
            } else {
                for (i, l) in lights.0.iter().take(MAX_LIGHTS).enumerate() {
                    if m.params.lights[2 * i] != l.cell.extend(0.0).extend(l.radius)
                        || m.params.lights[2 * i + 1] != l.color.extend(1.0)
                    {
                        emit_changed = true;
                        break;
                    }
                }
            }
        }
        if emit_changed && let Some(mut m) = emits.get_mut(&post.emit) {
            m.params.origin = want_origin;
            for (i, l) in lights.0.iter().take(MAX_LIGHTS).enumerate() {
                m.params.lights[2 * i] = l.cell.extend(0.0).extend(l.radius);
                m.params.lights[2 * i + 1] = l.color.extend(1.0);
            }
        }
    }
    lights.0.clear();

    let blit_img = match cfg.show {
        ShowStage::Out if post_active => &post.out,
        ShowStage::Out | ShowStage::World => &world_rt.handle,
        ShowStage::Light => &post.light_out,
    };
    let blit_size = images.get(blit_img).map(Image::size);
    for (mut sprite, half) in &mut blit_sprites {
        if sprite.image != *blit_img {
            sprite.image = blit_img.clone();
        }
        if let (Some(half), Some(img_size)) = (half, blit_size) {
            let r = half_rect(half.0, img_size);
            if sprite.rect != Some(r) {
                sprite.rect = Some(r);
            }
        }
    }
    for mat_h in &blit_meshes {
        if let Some(mut mat) = color_mats.get_mut(&mat_h.0)
            && mat.texture.as_ref() != Some(blit_img)
        {
            mat.texture = Some(blit_img.clone());
        }
    }

    if !post_active {
        return;
    }
    let mut feats = 0u32;
    for (on, bit) in [
        (cfg.fx.light, PostParams::LIGHT),
        (rain, PostParams::RAIN),
        (cfg.fx.vignette, PostParams::VIGNETTE),
        (cfg.fx.grain, PostParams::GRAIN),
    ] {
        if on {
            feats |= bit;
        }
    }
    let want_target = Vec4::new(size.x as f32, size.y as f32, origin.x, origin.y);
    let r = &data.present.render;
    let base_gain = lighting(r).gain;
    let want_shade_x = base_gain + imp.exposure_boost * 1.4;
    let want_shade_y = r.bloom_strength + imp.bloom_boost;
    let want_impact = imp.flash_rgb.extend(imp.exposure_boost);
    let rain_cfg = &r.rain;
    let wind = f32::from(actors.turn.map_or(0, |t| t.wind)) / 100.0;
    let want_rain_z = (rain_cfg.angle_deg + wind * rain_cfg.wind_deg)
        .to_radians()
        .tan();
    let world_changed = post.world_rt.as_ref() != Some(&world_rt.handle);
    let light_changed = fresh[2].is_some();
    let params_changed = posts.get(&post.post).is_some_and(|m| {
        m.params.grid.z != feats as f32
            || m.params.grid.w != f32::from(cfg.fx.colorblind.min(3))
            || m.params.target != want_target
            || m.params.light.z != lsize.x as f32
            || m.params.light.w != lsize.y as f32
            || m.params.shade.x != want_shade_x
            || m.params.shade.y != want_shade_y
            || m.params.impact_flash != want_impact
            || m.params.rain.z != want_rain_z
    });
    if (world_changed || light_changed || params_changed)
        && let Some(mut m) = posts.get_mut(&post.post)
    {
        if world_changed {
            post.world_rt = Some(world_rt.handle.clone());
            m.world = world_rt.handle.clone();
        }
        if let Some(h) = &fresh[2] {
            m.light = h.clone();
        }
        m.params.grid.z = feats as f32;
        m.params.grid.w = f32::from(cfg.fx.colorblind.min(3));
        m.params.target = want_target;
        m.params.light.z = lsize.x as f32;
        m.params.light.w = lsize.y as f32;
        m.params.shade.x = want_shade_x;
        m.params.shade.y = want_shade_y;
        m.params.impact_flash = want_impact;
        m.params.rain.z = want_rain_z;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::Cell;

    #[test]
    fn map_resize_rebinds_light_and_skyline_even_when_disabled() {
        let mut app = App::new();
        let mut cfg = Config::defaults();
        cfg.fx.light = false;
        cfg.fx.rain = false;
        let data = GameData::load().unwrap();
        let sim = crate::scene::match_upload::level(&data, 512, 288);
        app.insert_resource(cfg)
            .insert_resource(data)
            .insert_resource(WorldSource::Sim {
                sim: Box::new(sim),
                spawns: Vec::new(),
                books: Vec::new(),
            })
            .init_resource::<Assets<Image>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Assets<EmitMaterial>>()
            .init_resource::<Assets<BlurMaterial>>()
            .init_resource::<Assets<PostMaterial>>()
            .insert_resource(CellTexture(Handle::default()))
            .add_systems(Startup, setup)
            .add_systems(Update, resize_grid);
        app.update();
        for (w, h) in [(768, 432), (1024, 576), (256, 160)] {
            let sim = crate::scene::match_upload::level(app.world().resource::<GameData>(), w, h);
            let image = crate::world_render::cell_image(w, h, sim.cells());
            app.insert_resource(WorldSource::Sim {
                sim: Box::new(sim),
                spawns: Vec::new(),
                books: Vec::new(),
            });
            let handle = app.world_mut().resource_mut::<Assets<Image>>().add(image);
            app.insert_resource(CellTexture(handle.clone()));
            app.world_mut().resource_mut::<Post>().skyline.push(5);
            app.update();
            let world = app.world();
            let post = world.resource::<Post>();
            assert!(post.skyline.is_empty());
            let light = world
                .resource::<Assets<EmitMaterial>>()
                .get(&post.emit)
                .unwrap();
            assert_eq!(light.cells, handle);
            assert_eq!(
                light.params.grid.truncate().truncate(),
                Vec2::new(f32::from(w), f32::from(h))
            );
            let composite = world
                .resource::<Assets<PostMaterial>>()
                .get(&post.post)
                .unwrap();
            assert_eq!(composite.skyline, post.skyline_img);
            assert_eq!(
                composite.params.grid.truncate().truncate(),
                Vec2::new(f32::from(w), f32::from(h))
            );
            assert_eq!(
                world
                    .resource::<Assets<Image>>()
                    .get(&post.skyline_img)
                    .unwrap()
                    .width(),
                u32::from(w)
            );
        }
    }

    #[test]
    fn skyline_rescans_after_dirty_frame_between_scan_frames() {
        let mut p = Post {
            emit: Handle::default(),
            blur_h: Handle::default(),
            blur_v: Handle::default(),
            post: Handle::default(),
            skyline_img: Handle::default(),
            blocks: [false; 256],
            skyline: vec![4, 4],
            skyline_scratch: Vec::new(),
            skyline_dirty_cols: vec![false, false],
            skyline_active_cols: Vec::new(),
            skyline_full_rescan: false,
            skyline_dirty: false,
            prev_rain: false,
            lsize: UVec2::splat(2),
            light_out: Handle::default(),
            world_rt: None,
            out: Handle::default(),
            out_size: UVec2::splat(2),
            out_int_scale: true,
            frame: 2,
        };
        let one_col = [sim::DirtyRect {
            x: 0,
            y: 2,
            w: 1,
            h: 1,
        }];
        // Dirty on a non-scan frame is remembered, not lost when the feed drains.
        assert!(!p.record_skyline_dirty(true, 2, Some(&one_col)));
        assert!(p.skyline_dirty);
        // The next 4th frame rescans even though the current frame has no fresh dirty rects.
        p.frame = 5;
        assert!(p.record_skyline_dirty(true, 2, Some(&[])));
        p.skyline_dirty = false;
        p.skyline_full_rescan = false;
        // A clean static skyline does not rescan every 4th frame.
        p.frame = 9;
        assert!(!p.record_skyline_dirty(true, 2, Some(&[])));
        // Dirtiness while rain is off is latched; resuming rain scans at the next scan frame.
        p.frame = 2;
        assert!(!p.record_skyline_dirty(false, 2, Some(&one_col)));
        assert!(p.skyline_dirty);
        p.skyline_dirty = false;
        assert!(!p.record_skyline_dirty(true, 2, Some(&[])));
        assert!(p.skyline_dirty && p.skyline_full_rescan);
        p.frame = 5;
        assert!(p.record_skyline_dirty(true, 2, Some(&[])));
        p.skyline_dirty = false;
        p.skyline_full_rescan = false;
        // First frame / resize always scans; rain-off never scans.
        p.skyline.clear();
        assert!(p.record_skyline_dirty(true, 2, Some(&[])));
        p.skyline = vec![0];
        assert!(!p.record_skyline_dirty(false, 1, Some(&one_col)));
    }

    #[test]
    fn skyline_columns_matches_full_scan_and_ignores_below_skyline_edits() {
        let data = GameData::load().unwrap();
        let blocks = rain_blockers(&data.set);
        let id = |n: &str| data.set.materials.iter().find(|m| m.name == n).unwrap().id;
        let (stone, water, smoke) = (id("Stone"), id("Water"), id("Smoke"));
        let (w, h) = (12u16, 10u16);
        let mut cells = vec![Cell::default(); usize::from(w) * usize::from(h)];
        for x in 0..usize::from(w) {
            cells[6 * usize::from(w) + x].mat = sim::MatId(stone);
        }
        let mut inc = Vec::new();
        skyline(&cells, w, h, &blocks, &mut inc);
        let mut full = Vec::new();
        let mut p = Post {
            emit: Handle::default(),
            blur_h: Handle::default(),
            blur_v: Handle::default(),
            post: Handle::default(),
            skyline_img: Handle::default(),
            blocks,
            skyline: inc,
            skyline_scratch: Vec::new(),
            skyline_dirty_cols: vec![false; usize::from(w)],
            skyline_active_cols: Vec::new(),
            skyline_full_rescan: false,
            skyline_dirty: false,
            prev_rain: true,
            lsize: UVec2::splat(2),
            light_out: Handle::default(),
            world_rt: None,
            out: Handle::default(),
            out_size: UVec2::splat(2),
            out_int_scale: true,
            frame: 5,
        };

        // 1. Edit strictly below skyline (y=7 > skyline[x]=6) should not mark any column dirty.
        cells[7 * usize::from(w) + 3].mat = sim::MatId(water);
        let below = [sim::DirtyRect {
            x: 2,
            y: 7,
            w: 4,
            h: 2,
        }];
        assert!(!p.record_skyline_dirty(true, w, Some(&below)));
        assert!(!p.skyline_dirty);
        assert!(p.skyline_dirty_cols.iter().all(|&d| !d));

        // 2. Place a blocker above skyline on col 2, non-blocker smoke on col 3, and carve col 5
        //    down to open floor; verify only touched columns scan and output matches full scan.
        cells[2 * usize::from(w) + 2].mat = sim::MatId(water);
        cells[3 * usize::from(w) + 3].mat = sim::MatId(smoke);
        cells[6 * usize::from(w) + 5].mat = sim::MatId(0);
        let edits = [
            sim::DirtyRect {
                x: 2,
                y: 2,
                w: 2,
                h: 2,
            },
            sim::DirtyRect {
                x: 5,
                y: 6,
                w: 1,
                h: 1,
            },
        ];
        assert!(p.record_skyline_dirty(true, w, Some(&edits)));
        assert_eq!(
            p.skyline_dirty_cols,
            vec![
                false, false, true, true, false, true, false, false, false, false, false, false
            ]
        );
        let changed = skyline_columns(
            &cells,
            w,
            h,
            &p.blocks,
            &mut p.skyline_dirty_cols,
            &mut p.skyline_active_cols,
            &mut p.skyline,
        );
        assert!(changed);
        assert!(p.skyline_dirty_cols.iter().all(|&d| !d));
        skyline(&cells, w, h, &p.blocks, &mut full);
        assert_eq!(p.skyline, full);

        // 3. Re-marking a column whose blocking row did not actually change returns changed=false.
        p.skyline_dirty_cols[3] = true;
        let changed2 = skyline_columns(
            &cells,
            w,
            h,
            &p.blocks,
            &mut p.skyline_dirty_cols,
            &mut p.skyline_active_cols,
            &mut p.skyline,
        );
        assert!(!changed2);
        assert_eq!(p.skyline, full);
    }

    #[test]
    fn skyline_finds_first_blocker_per_column() {
        let data = GameData::load().unwrap();
        let blocks = rain_blockers(&data.set);
        let id = |n: &str| data.set.materials.iter().find(|m| m.name == n).unwrap().id;
        let (stone, water, smoke) = (id("Stone"), id("Water"), id("Smoke"));
        assert!(blocks[usize::from(stone)] && blocks[usize::from(water)]);
        assert!(!blocks[0] && !blocks[usize::from(smoke)]);
        let (w, h) = (3u16, 4u16);
        let mut cells = vec![Cell::default(); 12];
        cells[2 * 3].mat = sim::MatId(stone); // column 0 roof at row 2
        cells[3].mat = sim::MatId(smoke); // column 0 smoke at row 1 lets rain through
        cells[3 + 1].mat = sim::MatId(water); // column 1 at row 1
        let mut out = Vec::new();
        skyline(&cells, w, h, &blocks, &mut out);
        assert_eq!(out, vec![2, 1, 4]);
    }

    #[test]
    fn blur_params_pair_gaussian_weights_accurately() {
        let p = blur_params(Vec2::X, 3.0, 6);
        assert_eq!(p.dir.w, 3.0);
        let mut total = p.dir.z;
        for t in p.taps.iter().take(3) {
            total += 2.0 * t.y;
        }
        assert!((total - 1.0).abs() < 1e-5, "weight sum = {total}");
        // Verify first pair matches discrete (1, 2) taps on a linear ramp f(x) = x.
        let k = -0.5f32 / 9.0;
        let w = |i: i32| ((i * i) as f32 * k).exp();
        let wsum = w(0) + 2.0 * (1..=6).map(w).sum::<f32>();
        let want_weighted = (w(1) * 1.0 + w(2) * 2.0) / wsum;
        let got_weighted = p.taps[0].x * p.taps[0].y;
        assert!((got_weighted - want_weighted).abs() < 1e-5);
    }
}

#[cfg(test)]
mod lighting_tests {
    use super::*;

    #[test]
    fn builtin_lighting_defaults_match_render_ron() {
        let data = GameData::load().unwrap();
        let mut r = data.present.render.clone();
        let shipped = r.lighting.take().unwrap();
        assert_eq!(lighting(&r), shipped);
    }

    #[test]
    fn reduced_flash_suppresses_screen_flash_and_caps_bloom_spike() {
        let spike = PostImpact {
            flash_rgb: Vec3::new(0.24, 0.22, 0.18),
            bloom_boost: 1.9,
            exposure_boost: 0.75,
        };
        let normal = sanitize_post_impact(spike, false);
        assert_eq!(normal.flash_rgb, spike.flash_rgb);
        assert_eq!(normal.bloom_boost, 1.9);

        let reduced = sanitize_post_impact(spike, true);
        assert_eq!(reduced.flash_rgb, Vec3::ZERO);
        assert!(reduced.bloom_boost <= 0.15);
        assert!(reduced.exposure_boost <= 0.05);
    }
}
