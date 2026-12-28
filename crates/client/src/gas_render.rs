//! Decoupled gas/fluid presentation plugin (`gas.wesl`).
//!
//! Packs the `64×36` integer [`sim::GasSnapshot`] into two RGBA textures and
//! one RG8 texture for neutral density and material identity. Renders a smooth shader overlay clipped strictly
//! against the live `cells` + `lut` solid mask.

pub(crate) mod flavor;

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::image::{Image, ImageSampler};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::{
    AsBindGroup, Extent3d, Origin3d, ShaderType, TexelCopyBufferLayout, TexelCopyTextureInfo,
    TextureAspect, TextureDimension, TextureFormat, TextureUsages,
};
use bevy::render::renderer::RenderQueue;
use bevy::render::texture::GpuImage;
use bevy::render::{ExtractSchedule, MainWorld, Render, RenderApp, RenderSystems};
use bevy::shader::ShaderRef;
use bevy::sprite_render::{AlphaMode2d, Material2d, Material2dPlugin};
use sim::{GAS_DENS_MAX, GAS_H, GAS_W};

use crate::config::Config;
use crate::scene::WorldSource;

/// Renders above world terrain (`z=0`) & scorch (`z=2`), behind Artificer sprites (`z=10`).
const Z_GAS: f32 = 6.0;

/// The count of frames at the start of the session in which the overlay is drawn
/// with no gas.
///
/// The graphics driver compiles the shader of a material at the first draw of
/// that material. The overlay shader is large, and the compilation stops the
/// main thread for approximately one second. The overlay is spawned during the
/// load, but it stayed hidden until the first gas or steam, thus the
/// compilation occurred in play and froze the game. These first draws move the
/// compilation into the load.
///
/// They must draw as real gas does. With `GasParams::extra.y` at 0.0 the shader
/// discards each pixel on its first line, and a software renderer then compiled
/// the rest at the first real mist: a stop of 0.7 to 1.2 s in play. The textures
/// hold no gas yet, thus the shader finds nothing to show.
const WARMUP_FRAMES: u32 = 30;

/// Gives the visibility of the overlay and the value of `GasParams::extra.y`.
///
/// `warmup` is the count of warm-up frames that remain (refer to
/// [`WARMUP_FRAMES`]).
fn overlay_state(has_gas: bool, warmup: u32) -> (Visibility, f32) {
    if has_gas {
        (Visibility::Inherited, 1.0)
    } else if warmup > 0 {
        // Drawn as real gas is, from textures without gas.
        (Visibility::Inherited, 1.0)
    } else {
        (Visibility::Hidden, 0.0)
    }
}

#[derive(ShaderType, Clone, Copy, Debug)]
pub struct GasParams {
    /// x = time, y = mode (0.0 enhanced, 1.0 raw), z = grid_w, w = grid_h
    pub cfg: Vec4,
    /// x = intensity, y = active (0/1), z = unused, w = unused
    pub extra: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GasMaterial {
    #[texture(0)]
    #[sampler(5)]
    pub dens: Handle<Image>,
    #[texture(1)]
    pub vel: Handle<Image>,
    #[texture(6)]
    pub neutral: Handle<Image>,
    #[texture(2, sample_type = "u_int")]
    pub cells: Handle<Image>,
    #[texture(3, sample_type = "float", filterable = false)]
    pub lut: Handle<Image>,
    #[uniform(4)]
    pub params: GasParams,
}

impl Material2d for GasMaterial {
    fn fragment_shader() -> ShaderRef {
        ShaderRef::Path(
            AssetPath::from_path_buf(embedded_path!("gas.wesl")).with_source("embedded"),
        )
    }

    fn alpha_mode(&self) -> AlphaMode2d {
        AlphaMode2d::Blend
    }
}

/// Shared handles created by `game::setup_world`.
#[derive(Resource, Clone)]
pub struct GasWorldRefs {
    pub cells: Handle<Image>,
    pub lut: Handle<Image>,
}

#[derive(Resource, Default)]
pub struct GasFeed {
    pub dens_handle: Option<Handle<Image>>,
    pub vel_handle: Option<Handle<Image>>,
    pub neutral_handle: Option<Handle<Image>>,
    pub mat_handle: Option<Handle<GasMaterial>>,
    pub mesh_entity: Option<Entity>,
    pub size: (u16, u16),
    pub active: bool,
    pub dirty: bool,
    pub dens_bytes: Vec<u8>,
    pub vel_bytes: Vec<u8>,
    pub neutral_bytes: Vec<u8>,
    pub last_uploaded_tick: Option<u32>,
    pub last_logged_tick: u32,
    /// The count of warm-up frames that remain (refer to [`WARMUP_FRAMES`]).
    pub warmup: u32,
    /// Real gas was uploaded. The textures keep it after the gas has gone.
    pub filled: bool,
}

#[derive(Resource, Default)]
struct GasUpload {
    dens_id: Option<AssetId<Image>>,
    vel_id: Option<AssetId<Image>>,
    neutral_id: Option<AssetId<Image>>,
    dens_bytes: Vec<u8>,
    vel_bytes: Vec<u8>,
    neutral_bytes: Vec<u8>,
}

pub struct GasRenderPlugin;

impl Plugin for GasRenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "gas.wesl");
        crate::render_order::after_images::<GasMaterial>(app);
        app.add_plugins(Material2dPlugin::<GasMaterial>::default())
            .init_resource::<GasFeed>()
            .add_systems(Update, sync_gas_overlay.after(crate::game::GameSet::Tick));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .init_resource::<GasUpload>()
            .add_systems(ExtractSchedule, extract_gas)
            .add_systems(Render, write_gas.in_set(RenderSystems::PrepareResources));
    }
}

/// Wind in x and y as [`GasFeed::pack`] writes a calm, then the density of brine and ether.
const NO_WIND: [u8; 4] = [127, 127, 0, 0];

/// A texture in which each cell holds `texel`.
fn empty_gas_image(texel: &[u8], format: TextureFormat) -> Image {
    let n = usize::from(GAS_W) * usize::from(GAS_H);
    let mut img = Image::new(
        Extent3d {
            width: u32::from(GAS_W),
            height: u32::from(GAS_H),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        texel.repeat(n),
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::linear();
    img.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    img
}

#[allow(clippy::too_many_arguments)]
fn sync_gas_overlay(
    mut commands: Commands,
    cfg: Res<Config>,
    source: Res<WorldSource>,
    data: Res<crate::scene::GameData>,
    refs: Option<Res<GasWorldRefs>>,
    mut feed: ResMut<GasFeed>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<GasMaterial>>,
    mut vis_q: Query<&mut Visibility>,
) {
    let Some(refs) = refs else {
        return;
    };
    let (w, h) = source.size();
    let dens_h = feed.dens_handle.clone().unwrap_or_else(|| {
        let dh = images.add(empty_gas_image(&[0; 4], TextureFormat::Rgba8Unorm));
        let vh = images.add(empty_gas_image(&NO_WIND, TextureFormat::Rgba8Unorm));
        feed.neutral_handle = Some(images.add(empty_gas_image(&[0; 2], TextureFormat::Rg8Unorm)));
        feed.dens_handle = Some(dh.clone());
        feed.vel_handle = Some(vh);
        dh
    });
    let vel_h = feed.vel_handle.clone().expect("vel handle");
    let neutral_h = feed.neutral_handle.clone().expect("neutral gas handle");

    let mat_h = feed.mat_handle.clone().unwrap_or_else(|| {
        let mh = materials.add(GasMaterial {
            dens: dens_h.clone(),
            vel: vel_h.clone(),
            neutral: neutral_h.clone(),
            cells: refs.cells.clone(),
            lut: refs.lut.clone(),
            params: GasParams {
                cfg: Vec4::new(
                    0.0,
                    if cfg.gas_raw { 1.0 } else { 0.0 },
                    f32::from(GAS_W),
                    f32::from(GAS_H),
                ),
                extra: Vec4::new(1.0, 0.0, 0.0, 0.0),
            },
        });
        let e = commands
            .spawn((
                Mesh2d(meshes.add(Rectangle::new(f32::from(w), f32::from(h)))),
                MeshMaterial2d(mh.clone()),
                Transform::from_xyz(0.0, 0.0, Z_GAS),
                Visibility::Hidden,
            ))
            .id();
        feed.mat_handle = Some(mh.clone());
        feed.mesh_entity = Some(e);
        feed.size = (w, h);
        feed.warmup = WARMUP_FRAMES;
        mh
    });

    if feed.size != (w, h) {
        if let Some(e) = feed.mesh_entity {
            commands.entity(e).insert(Mesh2d(
                meshes.add(Rectangle::new(f32::from(w), f32::from(h))),
            ));
        }
        feed.size = (w, h);
    }

    // Check tick before cloning the full gas grid.
    let sim_unchanged = match &*source {
        WorldSource::Sim { sim, .. } => {
            feed.active && feed.last_uploaded_tick == Some(sim.tick_count())
        }
        WorldSource::Match(m) => {
            feed.active
                && m.gas
                    .as_ref()
                    .is_some_and(|g| feed.last_uploaded_tick == Some(g.tick))
        }
        WorldSource::Synthetic { .. } => false,
    };

    let want_mode = if cfg.gas_raw { 1.0 } else { 0.0 };
    if sim_unchanged {
        if let Some(e) = feed.mesh_entity
            && let Ok(mut v) = vis_q.get_mut(e)
            && *v != Visibility::Inherited
        {
            *v = Visibility::Inherited;
        }
        let mat_changed = materials.get(&mat_h).is_some_and(|mat| {
            mat.cells != refs.cells
                || mat.lut != refs.lut
                || mat.params.cfg.y != want_mode
                || mat.params.extra.y != 1.0
        });
        if mat_changed && let Some(mut mat) = materials.get_mut(&mat_h) {
            mat.cells = refs.cells.clone();
            mat.lut = refs.lut.clone();
            mat.params.cfg.y = want_mode;
            mat.params.extra.y = 1.0;
        }
        return;
    }

    let owned_snap;
    let snap: Option<&sim::GasSnapshot> = match &*source {
        WorldSource::Sim { sim, .. } => {
            owned_snap = sim.gas_snapshot();
            owned_snap.as_ref()
        }
        WorldSource::Match(m) => m.gas.as_ref(),
        WorldSource::Synthetic { .. } => None,
    };

    let (want_vis, want_active) = feed.overlay(snap.is_some());
    if let Some(e) = feed.mesh_entity
        && let Ok(mut v) = vis_q.get_mut(e)
        && *v != want_vis
    {
        *v = want_vis;
    }

    // Only mutate the material when mode/active/grid bindings actually change (shader reads globals.time).
    let mat_changed = materials.get(&mat_h).is_some_and(|mat| {
        mat.cells != refs.cells
            || mat.lut != refs.lut
            || mat.params.cfg.y != want_mode
            || mat.params.extra.y != want_active
    });
    if mat_changed && let Some(mut mat) = materials.get_mut(&mat_h) {
        mat.cells = refs.cells.clone();
        mat.lut = refs.lut.clone();
        mat.params.cfg.y = want_mode;
        mat.params.extra.y = want_active;
    }

    let Some(snap) = snap else {
        feed.active = false;
        feed.last_uploaded_tick = None;
        return;
    };
    if feed.active && feed.last_uploaded_tick == Some(snap.tick) {
        return;
    }

    let t0 = Instant::now();
    feed.pack(snap, &data.tables);
    let pack_us = t0.elapsed().as_nanos() as f64 / 1000.0;
    feed.active = true;
    feed.dirty = true;
    feed.last_uploaded_tick = Some(snap.tick);

    if cfg.gas_demo && snap.tick != feed.last_logged_tick && snap.tick % 30 == 0 {
        let sum_m: u64 = snap.miasma.iter().map(|&v| u64::from(v)).sum();
        let sum_f: u64 = snap.flame.iter().map(|&v| u64::from(v)).sum();
        info!(
            "gas_demo t={:03} raw={} miasma={sum_m} flame={sum_f} pack_us={pack_us:.1}",
            snap.tick, cfg.gas_raw
        );
        feed.last_logged_tick = snap.tick;
    }
}

impl GasFeed {
    /// [`overlay_state`] for this frame. The warm-up draws what the textures hold, so
    /// it ends with the first real gas: the shader is compiled then, and the gas must
    /// not stay on the screen when it has gone from the world.
    fn overlay(&mut self, has_gas: bool) -> (Visibility, f32) {
        if self.filled {
            self.warmup = 0;
        }
        let state = overlay_state(has_gas, self.warmup);
        self.warmup = self.warmup.saturating_sub(1);
        state
    }

    fn pack(&mut self, snap: &sim::GasSnapshot, tables: &sim::Tables) {
        let looks = flavor::Flavor::layers(tables, snap);
        let n = usize::from(snap.w) * usize::from(snap.h);
        self.dens_bytes.resize(n * 4, 0);
        self.vel_bytes.resize(n * 4, 128);
        self.neutral_bytes.resize(n * 2, 0);
        let inv_d = 255.0 / f32::from(GAS_DENS_MAX);
        // Velocity stored in FX_ONE=256 units, clamp range ±4.0 cells/tick -> 0..=255.
        for (i, layers) in looks.iter().enumerate() {
            let o = i * 4;
            self.neutral_bytes[i * 2 + 1] = layers.iter().fold(0, |code, look| code | look.bits());
            self.neutral_bytes[i * 2] =
                (f32::from(snap.neutral[i]) * inv_d).clamp(0.0, 255.0) as u8;
            self.dens_bytes[o] = (f32::from(snap.miasma[i]) * inv_d).clamp(0.0, 255.0) as u8;
            self.dens_bytes[o + 1] = (f32::from(snap.flame[i]) * inv_d).clamp(0.0, 255.0) as u8;
            self.dens_bytes[o + 2] = (f32::from(snap.steam[i]) * inv_d).clamp(0.0, 255.0) as u8;
            self.dens_bytes[o + 3] = (f32::from(snap.gust[i]) * inv_d).clamp(0.0, 255.0) as u8;

            let vx = (f32::from(snap.vx[i]) / 256.0 * 0.125 + 0.5).clamp(0.0, 1.0);
            let vy = (f32::from(snap.vy[i]) / 256.0 * 0.125 + 0.5).clamp(0.0, 1.0);
            self.vel_bytes[o] = (vx * 255.0) as u8;
            self.vel_bytes[o + 1] = (vy * 255.0) as u8;
            self.vel_bytes[o + 2] = (f32::from(snap.brine[i]) * inv_d).clamp(0.0, 255.0) as u8;
            self.vel_bytes[o + 3] = (f32::from(snap.ether[i]) * inv_d).clamp(0.0, 255.0) as u8;
        }
    }
}

fn extract_gas(
    mut main: ResMut<MainWorld>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    mut upload: ResMut<GasUpload>,
) {
    upload.dens_id = None;
    upload.vel_id = None;
    upload.neutral_id = None;
    let Some(mut feed) = main.get_resource_mut::<GasFeed>() else {
        return;
    };
    if !feed.dirty || !feed.active {
        return;
    }
    let (Some(dh), Some(vh), Some(nh)) =
        (&feed.dens_handle, &feed.vel_handle, &feed.neutral_handle)
    else {
        return;
    };
    if [dh, vh, nh]
        .iter()
        .any(|h| gpu_images.get(h.id()).is_none())
    {
        return;
    }
    upload.dens_id = Some(dh.id());
    upload.vel_id = Some(vh.id());
    upload.neutral_id = Some(nh.id());
    upload.neutral_bytes.clone_from(&feed.neutral_bytes);
    upload.dens_bytes.clear();
    upload.dens_bytes.extend_from_slice(&feed.dens_bytes);
    upload.vel_bytes.clear();
    upload.vel_bytes.extend_from_slice(&feed.vel_bytes);
    feed.dirty = false;
    feed.filled = true;
}

fn write_gas(
    queue: Res<RenderQueue>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    upload: Res<GasUpload>,
) {
    let extent = Extent3d {
        width: u32::from(GAS_W),
        height: u32::from(GAS_H),
        depth_or_array_layers: 1,
    };
    for (id, bytes, channels) in [
        (upload.dens_id, &upload.dens_bytes, 4),
        (upload.vel_id, &upload.vel_bytes, 4),
        (upload.neutral_id, &upload.neutral_bytes, 2),
    ] {
        let Some(gpu) = id.and_then(|id| gpu_images.get(id)) else {
            continue;
        };
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &gpu.texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            bytes,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(u32::from(GAS_W) * channels),
                rows_per_image: Some(u32::from(GAS_H)),
            },
            extent,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The overlay must be drawn exactly as real gas is for its first frames, and
    /// must be hidden after them, until gas occurs.
    #[test]
    fn the_overlay_is_drawn_like_gas_for_its_first_frames_and_is_hidden_after_them() {
        let mut warmup = WARMUP_FRAMES;
        for frame in 0..WARMUP_FRAMES {
            assert_eq!(
                overlay_state(false, warmup),
                overlay_state(true, 0),
                "frame {frame} must be drawn like gas"
            );
            warmup = warmup.saturating_sub(1);
        }
        // The warm-up is complete.
        assert_eq!(warmup, 0);
        assert_eq!(overlay_state(false, warmup), (Visibility::Hidden, 0.0));
        // Gas shows the overlay, in the warm-up and after it.
        assert_eq!(overlay_state(true, 0), (Visibility::Inherited, 1.0));
        assert_eq!(
            overlay_state(true, WARMUP_FRAMES),
            (Visibility::Inherited, 1.0)
        );
    }

    /// Gas can come and go while the warm-up still counts: on joining a match, in a
    /// replay, or early in the Lab. The textures keep it, so nothing may draw them then.
    #[test]
    fn gas_that_has_gone_is_not_drawn_by_the_warm_up() {
        for (pause, map) in [(1, (512, 288)), (2 * WARMUP_FRAMES, (768, 432))] {
            let mut app = App::new();
            app.insert_resource(Config::defaults())
                .insert_resource(crate::scene::GameData::load().unwrap())
                .insert_resource(GasWorldRefs {
                    cells: Handle::default(),
                    lut: Handle::default(),
                })
                .init_resource::<Assets<Image>>()
                .init_resource::<Assets<Mesh>>()
                .init_resource::<Assets<GasMaterial>>()
                .init_resource::<GasFeed>()
                .add_systems(Update, sync_gas_overlay);
            // One frame of a match: is the overlay drawn, and with which switch?
            let mut frame = |size, gas: Option<u32>, uploaded: bool| {
                app.insert_resource(WorldSource::Match(Box::new(crate::scene::MatchView {
                    size,
                    gas: gas.map(|tick| sim::GasSnapshot {
                        tick,
                        ..empty_gas()
                    }),
                    ..default()
                })));
                app.update();
                let world = app.world_mut();
                // What `extract_gas` does once the textures exist.
                let mut feed = world.resource_mut::<GasFeed>();
                if uploaded && feed.dirty && feed.active {
                    (feed.dirty, feed.filled) = (false, true);
                }
                let (e, m) = (feed.mesh_entity.unwrap(), feed.mat_handle.clone().unwrap());
                let on = *world.get::<Visibility>(e).unwrap() == Visibility::Inherited;
                let material = world.resource::<Assets<GasMaterial>>().get(&m).unwrap();
                (on, material.params.extra.y)
            };
            let small = (512, 288);
            frame(small, None, true);
            assert_eq!(frame(small, None, true), (true, 1.0), "the warm-up");
            // The same tick again and again: a pause, or a match that waits.
            for _ in 0..pause {
                assert_eq!(frame(small, Some(7), true), (true, 1.0));
            }
            for _ in 0..WARMUP_FRAMES {
                assert_eq!(frame(map, None, true), (false, 0.0), "pause {pause}");
            }
            assert_eq!(frame(map, Some(9), true), (true, 1.0));
        }
        // Gas that went before its upload has left the textures empty: the warm-up goes on.
        let mut feed = GasFeed {
            warmup: WARMUP_FRAMES,
            ..default()
        };
        feed.overlay(true);
        for _ in 1..WARMUP_FRAMES {
            assert_eq!(feed.overlay(false), (Visibility::Inherited, 1.0));
        }
        assert_eq!(feed.overlay(false), (Visibility::Hidden, 0.0));
    }

    /// The first frames draw these textures, so what they hold must be what a world
    /// without gas and wind uploads.
    #[test]
    fn the_textures_of_the_first_frames_hold_neither_gas_nor_wind() {
        let n = usize::from(GAS_W) * usize::from(GAS_H);
        let mut feed = GasFeed::default();
        feed.pack(
            &empty_gas(),
            &crate::scene::GameData::load().unwrap().tables,
        );
        for (texel, format, uploaded) in [
            (&[0; 4][..], TextureFormat::Rgba8Unorm, &feed.dens_bytes),
            (&NO_WIND[..], TextureFormat::Rgba8Unorm, &feed.vel_bytes),
            (&[0; 2][..], TextureFormat::Rg8Unorm, &feed.neutral_bytes),
        ] {
            let image = empty_gas_image(texel, format);
            assert_eq!(image.data.as_ref().unwrap().len(), n * texel.len());
            assert_eq!(image.data.as_ref().unwrap(), uploaded);
        }
    }

    #[test]
    fn quenched_lava_and_water_gas_share_channel_tint_and_scald() {
        use sim::{
            Act, ArtificerId, DamageCause, DamageKind, Level, MatchInit, MatchMode, Sim, SimEvent,
            TickInput, WindPreset,
        };
        let data = crate::scene::GameData::load().unwrap();
        let t = &data.tables;
        let sample = |cast: bool| {
            let mut init = MatchInit::duel(51, t);
            init.config.mode = MatchMode::Sandbox;
            init.config.wind = WindPreset::Calm;
            init.level = Level::flat(512, 288);
            init.level.spawns = vec![(24, 228), (108, 228)];
            // A thin platform keeps both targets dry. Wet halves burn
            // damage, which would otherwise mask the scald comparison.
            init.level.cells[229 * 512..230 * 512].fill(data.mat("Bedrock"));
            init.level.cells[232 * 512..].fill(data.mat("Bedrock"));
            init.seats[0].spellbook = content::starter::books(t).unwrap().remove(0).0;
            init.seats[0].spellbook.spells[0] =
                content::starter::recipe(t, 0, "gas element:Water").unwrap();
            if !cast {
                for (y, name) in [(230, "Water"), (231, "Lava")] {
                    init.level.cells[y * 512 + 76..y * 512 + 160].fill(data.mat(name));
                }
            }
            let mut sim = Sim::new(t.clone(), &init).unwrap();
            let mut events = Vec::new();
            for tick in 0..60 {
                events.clear();
                sim.tick(
                    TickInput {
                        act: (cast && tick == 0).then_some(Act::Cast {
                            slot: 0,
                            power: 100,
                        }),
                        ..Default::default()
                    },
                    &mut events,
                );
                let Some(amount) = events.iter().find_map(|event| match event {
                    SimEvent::Damage {
                        artificer: ArtificerId(1),
                        kind: DamageKind::Burn,
                        cause: DamageCause::Status { .. },
                        amount,
                        ..
                    } => Some(*amount),
                    _ => None,
                }) else {
                    continue;
                };
                let gas = sim.gas_snapshot().unwrap();
                let at = sim.artificers()[1].pos;
                let i = (at.y as usize / 8) * usize::from(GAS_W) + at.x as usize / 8;
                assert!(gas.steam[i] >= 1100 && gas.flame[i] == 0);
                let mut feed = GasFeed::default();
                feed.pack(&gas, t);
                assert_ne!(feed.dens_bytes[4 * i + 2], 0, "missing GPU steam density");
                let tone = flavor::Flavor::field(t, &gas)[i];
                assert_eq!(tone, flavor::Flavor::Water);
                let color = tone.shade([0.77, 0.64, 0.56], 1., Vec2::ZERO, Vec2::ZERO, 0.68, 0.);
                return (amount, color);
            }
            panic!("no scald on the target (cast={cast})");
        };
        let reaction = sample(false);
        assert_eq!(reaction.0, sim::CLOUD_DAMAGE[1].1, "a tick of steam");
        assert_eq!(reaction, sample(true));
    }

    /// Drive the real CA path as well as the spell compiler. Only the test
    /// table varies the Metal by-product, so every form can be checked while
    /// the shipped content still has only three physical vapor products.
    #[test]
    fn every_reaction_plume_uses_the_emitter_channel_color_and_motif() {
        use sim::tables::VaporChannel;
        use sim::{Act, Level, MatchInit, MatchMode, Sim, TickInput, WindPreset};
        use std::sync::Arc;
        let files = content::builtin::files();
        let set = content::load(&files).unwrap();
        let original = Arc::new(content::compile(&set).unwrap());
        let element = |key: &str| {
            sim::MatId(
                original
                    .materials
                    .iter()
                    .position(|m| m.name == key)
                    .unwrap() as u8,
            )
        };
        let sample = |tables: &Arc<sim::Tables>, form: &content::elements::Vapor, cast: bool| {
            let name = form.element.as_deref().unwrap_or("Air");
            let mut init = MatchInit::duel(51, tables);
            init.config.mode = MatchMode::Sandbox;
            init.config.wind = WindPreset::Calm;
            init.seats.truncate(1);
            init.level = Level::flat(256, 144);
            init.level.spawns = vec![(24, 115)];
            init.level.cells[116 * 256..].fill(element("Bedrock"));
            let book = &mut init.seats[0].spellbook;
            for s in book.spells.iter_mut().chain(&mut book.ultimates) {
                s.0.clear()
            }
            let recipe = if form.element.is_some() {
                format!("gas element:{name}")
            } else {
                "gas".into()
            };
            book.spells[0] = content::starter::recipe(tables, 0, &recipe).unwrap();
            if !cast {
                for (y, material) in [(114, "Acid"), (115, "Metal")] {
                    init.level.cells[y * 256 + 96..y * 256 + 160].fill(element(material));
                }
            }
            let mut sim = Sim::new(tables.clone(), &init).unwrap();
            for i in 0..10 {
                sim.tick(
                    TickInput {
                        act: (cast && i == 0).then_some(Act::Cast {
                            slot: 0,
                            power: 100,
                        }),
                        ..Default::default()
                    },
                    &mut Vec::new(),
                );
            }
            let gas = sim.gas_snapshot().expect("active product");
            let mut feed = GasFeed::default();
            feed.pack(&gas, tables);
            let channel = match form.channel {
                VaporChannel::Fuel => &gas.miasma,
                VaporChannel::Flame => &gas.flame,
                VaporChannel::Neutral => &gas.neutral,
                VaporChannel::Steam => &gas.steam,
                VaporChannel::Heavy => &gas.brine,
                VaporChannel::Buoyant => &gas.ether,
            };
            let i = (0..channel.len())
                .filter(|&i| gas.flavor[i] == element(name).0 && channel[i] > 0)
                .max_by_key(|&i| channel[i])
                .unwrap_or_else(|| panic!("missing {name} cast={cast}"));
            let density = match form.channel {
                VaporChannel::Fuel => feed.dens_bytes[4 * i],
                VaporChannel::Flame => feed.dens_bytes[4 * i + 1],
                VaporChannel::Steam => feed.dens_bytes[4 * i + 2],
                VaporChannel::Heavy => feed.vel_bytes[4 * i + 2],
                VaporChannel::Buoyant => feed.vel_bytes[4 * i + 3],
                VaporChannel::Neutral => feed.neutral_bytes[2 * i],
            };
            assert_ne!(density, 0, "{name} not visible on GPU");
            let tone = flavor::Flavor::field(tables, &gas)[i];
            assert_eq!(tone, flavor::Flavor::named(name));
            assert_eq!(feed.neutral_bytes[2 * i + 1] & tone.bits(), tone.bits());
            let marks = [0.15, 0.45, 0.5, 0.68, 0.78].map(|u| {
                tone.shade(
                    [0.6, 0.5, 0.3],
                    1.,
                    Vec2::new(u, 0.5),
                    Vec2::new(u, 0.5),
                    u,
                    0.,
                )
            });
            let mut restored = Sim::restore(tables.clone(), &sim.snapshot()).unwrap();
            assert_eq!(gas.flavor, restored.gas_snapshot().unwrap().flavor);
            for _ in 0..5 {
                sim.tick(TickInput::default(), &mut Vec::new());
                restored.tick(TickInput::default(), &mut Vec::new());
            }
            assert_eq!(sim.state_hash(), restored.state_hash());
            (tone, marks)
        };
        let mut seen = std::collections::BTreeSet::new();
        for form in &set.vapors {
            let emitted = sample(&original, form, true);
            assert!(seen.insert(emitted.0 as u8));
            let direct = format!("Vapor_{}", form.element.as_deref().unwrap_or("Neutral"));
            for product in std::iter::once(&direct).chain(&form.products) {
                let mut f = files.clone();
                let raw = f.get_mut("element-families.ron").unwrap();
                *raw = raw.replacen("into: ToxicGas", &format!("into: {product}"), 1);
                let t = Arc::new(content::compile(&content::load(&f).unwrap()).unwrap());
                if product == "ToxicGas" {
                    assert_eq!(t.content_hash, original.content_hash);
                }
                assert_eq!(sample(&t, form, false), emitted, "{product}");
            }
        }
        assert_eq!(seen.len(), 14);
    }

    #[test]
    fn a_cell_that_harms_on_contact_is_visible_and_outlined() {
        type Field = fn(&mut sim::GasSnapshot) -> &mut Vec<u16>;
        let channels: [(&str, Field); 6] = [
            ("flame", |g| &mut g.flame),
            ("steam", |g| &mut g.steam),
            ("brine", |g| &mut g.brine),
            ("ether", |g| &mut g.ether),
            ("neutral", |g| &mut g.neutral),
            ("miasma", |g| &mut g.miasma),
        ];
        let mut harmful = 0;
        for (name, field) in channels {
            let mut gas = empty_gas();
            let Some(least) = (1..=GAS_DENS_MAX).find(|&density| {
                field(&mut gas)[1] = density;
                gas.cloud_contact(1).1
            }) else {
                continue;
            };
            harmful += 1;
            // Below this the cloud is too faint to see, outline or not.
            assert!(least >= GAS_DENS_MAX / 10, "{name} harms at {least}");
            let mut marks = 0;
            crate::phenomena::boundary::cloud(&gas, (513, 289), false, &mut |_, _, _, _, _| {
                marks += 1;
            });
            assert!(marks > 0, "{name} harms at {least} with no outline");
        }
        assert_eq!(harmful, 3);
    }

    #[test]
    fn cloud_marks_are_scattered_and_go_when_the_cloud_goes() {
        use flavor::Flavor;
        let base = [0.4; 3];
        for tone in [
            Flavor::Slime,
            Flavor::Hex,
            Flavor::Ice,
            Flavor::Snow,
            Flavor::Flux,
        ] {
            let marked = |alpha: f32, x: f32, y: f32| {
                let at = |a| tone.shade(base, a, Vec2::ZERO, Vec2::new(x, y), 0., 0.);
                at(alpha) != at(0.)
            };
            // Each place holds one mark or none, and no two rows line up.
            let (mut empty, mut rows) = (0, std::collections::BTreeSet::new());
            for row in 0..20 {
                let mut spans = Vec::new();
                for place in 0..20 {
                    let hits: Vec<_> = (0..400)
                        .filter(|k| {
                            let (u, v) = ((k % 20) as f32, (k / 20) as f32);
                            let x = place as f32 + (u + 0.5) / 20. - row as f32 * 0.38;
                            marked(1., x, row as f32 + (v + 0.5) / 20.)
                        })
                        .collect();
                    empty += usize::from(hits.is_empty());
                    spans.push(hits.first().copied());
                }
                assert!(rows.insert(spans));
            }
            assert!((90..180).contains(&empty), "{empty} of 400 places empty");
            assert!((0..400).all(|k| !marked(0.15, k as f32 * 0.13, k as f32 * 0.31)));
        }
    }

    fn empty_gas() -> sim::GasSnapshot {
        let n = usize::from(GAS_W) * usize::from(GAS_H);
        sim::GasSnapshot {
            w: GAS_W,
            h: GAS_H,
            tick: 0,
            vx: vec![0; n],
            vy: vec![0; n],
            neutral: vec![0; n],
            mist: vec![],
            flavor: vec![0; n],
            miasma: vec![0; n],
            brine: vec![0; n],
            ether: vec![0; n],
            steam: vec![0; n],
            flame: vec![0; n],
            gust: vec![0; n],
        }
    }

    #[test]
    fn gas_boundaries_follow_whole_cells_and_the_damage_threshold_on_a_nonstandard_map() {
        let mut gas = empty_gas();
        let draw = |gas: &sim::GasSnapshot| {
            let mut pixels = Vec::new();
            crate::phenomena::boundary::cloud(gas, (513, 289), false, &mut |x, y, _, _, rgb| {
                pixels.push((x, y, rgb))
            });
            pixels
        };
        gas.steam[1] = 199;
        assert!(draw(&gas).is_empty());
        // Detectable, yet too thin to see: no outline around clear air.
        gas.steam[1] = 380;
        assert!(gas.cloud_contact(1).0);
        assert!(draw(&gas).is_empty());
        gas.steam[1] = 1099;
        let faint = draw(&gas);
        assert_eq!(faint.len(), 4);
        assert!(faint.contains(&(9, 4, [191, 211, 231])));
        assert!(faint.contains(&(16, 4, [191, 211, 231])));
        gas.steam[1] = 1100;
        let hot = draw(&gas);
        assert_eq!(hot.len(), 8);
        assert!(hot.contains(&(9, 4, [255, 175, 93])));
        gas.steam[2] = 1100;
        assert!(!draw(&gas).contains(&(16, 4, [255, 175, 93])));
    }

    #[test]
    fn hot_mist_changes_identity_only_after_the_product_overtakes_its_source() {
        use flavor::Flavor;
        let data = crate::scene::GameData::load().unwrap();
        let mut gas = empty_gas();
        for i in 1..=3 {
            gas.flavor[i] = data.mat("Acid").0;
            gas.brine[i] = 900;
            gas.steam[i] = 898 + i as u16;
            gas.flavor[i + 3] = data.mat("Brimstone").0;
            gas.miasma[i + 3] = 900;
            gas.flame[i + 3] = 898 + i as u16;
        }
        let colors = Flavor::field(&data.tables, &gas);
        assert_eq!(
            &colors[1..7],
            &[
                Flavor::Acid,
                Flavor::Acid,
                Flavor::Water,
                Flavor::Brimstone,
                Flavor::Brimstone,
                Flavor::Fire
            ]
        );
    }

    #[test]
    fn a_drifting_cloud_keeps_its_own_look_to_the_edge() {
        use flavor::Flavor;
        let data = crate::scene::GameData::load().unwrap();
        let w = usize::from(GAS_W);
        let row = 10 * w;
        for (name, look) in [
            ("Slime", Flavor::Slime),
            ("HexOoze", Flavor::Hex),
            ("Electricity", Flavor::Electricity),
            ("Gunpowder", Flavor::Powder),
            ("Brimstone", Flavor::Brimstone),
            ("Ice", Flavor::Ice),
            ("Snow", Flavor::Snow),
            ("Lava", Flavor::Lava),
        ] {
            let mut gas = empty_gas();
            let field = match name {
                "Slime" | "HexOoze" | "Electricity" => &mut gas.brine,
                "Ice" | "Snow" => &mut gas.neutral,
                "Lava" => &mut gas.flame,
                _ => &mut gas.miasma,
            };
            // One labelled cell, a plume that ran on ahead, then a gap.
            field[row + 2..row + 12].fill(900);
            field[row + 20] = 900;
            gas.flavor[row + 2] = data.mat(name).0;
            let tones = Flavor::field(&data.tables, &gas);
            assert!(
                tones[row + 1..=row + 12].iter().all(|t| *t == look),
                "{name}"
            );
            assert!(tones[row + 5 - w] == look && tones[row + 5 + w] == look);
            assert_ne!(tones[row + 20], look, "{name} crossed clear air");
        }
        // A plain cast stays white where it merely touches a frost cloud.
        let mut gas = empty_gas();
        gas.neutral[row..row + 40].fill(900);
        gas.flavor[row] = data.mat("Ice").0;
        let tones = Flavor::field(&data.tables, &gas);
        assert_eq!(
            (tones[row + 12], tones[row + 13]),
            (Flavor::Ice, Flavor::Plain)
        );
    }

    #[test]
    fn every_gas_in_a_shared_cell_has_its_own_look() {
        use flavor::Flavor;
        let data = crate::scene::GameData::load().unwrap();
        let row = 10 * usize::from(GAS_W);
        // Electricity runs through Gunpowder, then through plain white smoke.
        let mut gas = empty_gas();
        gas.brine[row + 2..row + 16].fill(900);
        gas.miasma[row + 5..row + 9].fill(2000);
        gas.neutral[row + 9..row + 20].fill(2000);
        gas.flavor[row + 2..row + 5].fill(data.mat("Electricity").0);
        gas.flavor[row + 5..row + 9].fill(data.mat("Gunpowder").0);
        let layers = Flavor::layers(&data.tables, &gas);
        for (i, [white, heavy, oil, _]) in layers.iter().enumerate().take(row + 20).skip(row + 2) {
            let step = i - row;
            assert!(*white == Flavor::Plain, "smoke is tinted at {step}");
            if step < 16 {
                assert!(*heavy == Flavor::Electricity, "{step}");
            }
            if (5..9).contains(&step) {
                assert!(*oil == Flavor::Powder, "{step}");
            }
        }
        // Two Elements of one channel cannot share a cell. Each keeps its side.
        let mut gas = empty_gas();
        gas.brine[row + 2..row + 12].fill(900);
        gas.flavor[row + 2..row + 7].fill(data.mat("Slime").0);
        gas.flavor[row + 7..row + 12].fill(data.mat("Electricity").0);
        let layers = Flavor::layers(&data.tables, &gas);
        assert!(
            layers[row + 2..row + 7]
                .iter()
                .all(|l| l[1] == Flavor::Slime)
        );
        assert!(
            layers[row + 7..row + 12]
                .iter()
                .all(|l| l[1] == Flavor::Electricity)
        );
    }

    #[test]
    fn neutral_fuel_flame_and_steam_pack_into_independent_channels() {
        let n = usize::from(GAS_W) * usize::from(GAS_H);
        let mut snap = empty_gas();
        let mut feed = GasFeed::default();
        let data = crate::scene::GameData::load().unwrap();
        snap.flavor[2] = data.mat("Slime").0;
        snap.flavor[3] = data.mat("HexOoze").0;
        snap.neutral[1] = GAS_DENS_MAX;
        feed.pack(&snap, &data.tables);
        assert_eq!(feed.neutral_bytes.len(), n * 2);
        assert_eq!(&feed.neutral_bytes[2..8], &[255, 0, 0, 2, 0, 3]);
        assert!(feed.dens_bytes.iter().all(|&b| b == 0));
        snap.neutral[1] = 0;
        snap.miasma[1] = GAS_DENS_MAX;
        snap.flame[1] = GAS_DENS_MAX / 2;
        snap.steam[1] = GAS_DENS_MAX / 4;
        snap.brine[1] = GAS_DENS_MAX / 8;
        snap.ether[1] = GAS_DENS_MAX / 16;
        feed.pack(&snap, &data.tables);
        assert_eq!(feed.neutral_bytes[2], 0);
        assert_eq!(&feed.dens_bytes[4..8], &[255, 127, 63, 0]);
        assert_eq!(&feed.vel_bytes[6..8], &[31, 15]);
        let image = empty_gas_image(&[0; 2], TextureFormat::Rg8Unorm);
        assert_eq!(image.data.unwrap().len(), n * 2);
    }
}
