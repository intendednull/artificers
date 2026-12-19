//! Decoupled gas/fluid presentation plugin (`gas.wesl`).
//!
//! Packs the tiny `64×36` integer [`sim::GasSnapshot`] into two `Rgba8Unorm` GPU textures
//! (`gas_dens` + `gas_vel`, 9 KB each) and renders a smooth shader overlay clipped strictly
//! against the live `cells` + `lut` solid mask.

use bevy::asset::{AssetPath, RenderAssetUsages, embedded_asset, embedded_path};
use bevy::image::Image;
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

#[derive(ShaderType, Clone, Copy, Debug)]
pub struct GasParams {
    /// x = time, y = mode (0.0 enhanced, 1.0 raw), z = grid_w, w = grid_h
    pub cfg: Vec4,
    /// x = intensity, y = active (0/1), z = unused, w = unused
    pub extra: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct GasMaterial {
    #[texture(0, sample_type = "float", filterable = false)]
    pub dens: Handle<Image>,
    #[texture(1, sample_type = "float", filterable = false)]
    pub vel: Handle<Image>,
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
    pub mat_handle: Option<Handle<GasMaterial>>,
    pub mesh_entity: Option<Entity>,
    pub size: (u16, u16),
    pub active: bool,
    pub dirty: bool,
    pub dens_bytes: Vec<u8>,
    pub vel_bytes: Vec<u8>,
    pub last_uploaded_tick: Option<u32>,
    pub last_logged_tick: u32,
}

#[derive(Resource, Default)]
struct GasUpload {
    dens_id: Option<AssetId<Image>>,
    vel_id: Option<AssetId<Image>>,
    dens_bytes: Vec<u8>,
    vel_bytes: Vec<u8>,
}

pub struct GasRenderPlugin;

impl Plugin for GasRenderPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "gas.wesl");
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

fn empty_gas_image(init_byte: u8) -> Image {
    let n = usize::from(GAS_W) * usize::from(GAS_H) * 4;
    let mut img = Image::new(
        Extent3d {
            width: u32::from(GAS_W),
            height: u32::from(GAS_H),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![init_byte; n],
        TextureFormat::Rgba8Unorm,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST;
    img
}

#[allow(clippy::too_many_arguments)]
fn sync_gas_overlay(
    mut commands: Commands,
    cfg: Res<Config>,
    time: Res<Time>,
    source: Res<WorldSource>,
    refs: Option<Res<GasWorldRefs>>,
    mut feed: ResMut<GasFeed>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<GasMaterial>>,
) {
    let Some(refs) = refs else {
        return;
    };
    let (w, h) = source.size();
    let dens_h = feed.dens_handle.clone().unwrap_or_else(|| {
        let dh = images.add(empty_gas_image(0));
        let vh = images.add(empty_gas_image(128));
        feed.dens_handle = Some(dh.clone());
        feed.vel_handle = Some(vh);
        dh
    });
    let vel_h = feed.vel_handle.clone().expect("vel handle");

    let mat_h = feed.mat_handle.clone().unwrap_or_else(|| {
        let mh = materials.add(GasMaterial {
            dens: dens_h.clone(),
            vel: vel_h.clone(),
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
            ))
            .id();
        feed.mat_handle = Some(mh.clone());
        feed.mesh_entity = Some(e);
        feed.size = (w, h);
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

    let snap = match &*source {
        WorldSource::Sim { sim, .. } => sim.gas_snapshot(),
        WorldSource::Match(m) => m.gas.clone(),
        WorldSource::Synthetic { .. } => None,
    };

    if let Some(mut mat) = materials.get_mut(&mat_h) {
        mat.cells = refs.cells.clone();
        mat.lut = refs.lut.clone();
        mat.params.cfg = Vec4::new(
            time.elapsed_secs(),
            if cfg.gas_raw { 1.0 } else { 0.0 },
            f32::from(GAS_W),
            f32::from(GAS_H),
        );
        mat.params.extra.y = if snap.is_some() { 1.0 } else { 0.0 };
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
    let n = usize::from(snap.w) * usize::from(snap.h);
    feed.dens_bytes.resize(n * 4, 0);
    feed.vel_bytes.resize(n * 4, 128);
    let inv_d = 255.0 / f32::from(GAS_DENS_MAX);
    // Velocity stored in FX_ONE=256 units, clamp range ±4.0 cells/tick -> 0..=255.
    for i in 0..n {
        let o = i * 4;
        feed.dens_bytes[o] = (f32::from(snap.miasma[i]) * inv_d).clamp(0.0, 255.0) as u8;
        feed.dens_bytes[o + 1] = (f32::from(snap.flame[i]) * inv_d).clamp(0.0, 255.0) as u8;
        feed.dens_bytes[o + 2] = (f32::from(snap.steam[i]) * inv_d).clamp(0.0, 255.0) as u8;
        feed.dens_bytes[o + 3] = (f32::from(snap.gust[i]) * inv_d).clamp(0.0, 255.0) as u8;

        let vx = (f32::from(snap.vx[i]) / 256.0 * 0.125 + 0.5).clamp(0.0, 1.0);
        let vy = (f32::from(snap.vy[i]) / 256.0 * 0.125 + 0.5).clamp(0.0, 1.0);
        feed.vel_bytes[o] = (vx * 255.0) as u8;
        feed.vel_bytes[o + 1] = (vy * 255.0) as u8;
        feed.vel_bytes[o + 2] = (f32::from(snap.brine[i]) * inv_d).clamp(0.0, 255.0) as u8;
        feed.vel_bytes[o + 3] = (f32::from(snap.ether[i]) * inv_d).clamp(0.0, 255.0) as u8;
    }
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

fn extract_gas(
    mut main: ResMut<MainWorld>,
    gpu_images: Res<RenderAssets<GpuImage>>,
    mut upload: ResMut<GasUpload>,
) {
    upload.dens_id = None;
    upload.vel_id = None;
    let Some(mut feed) = main.get_resource_mut::<GasFeed>() else {
        return;
    };
    if !feed.dirty || !feed.active {
        return;
    }
    let (Some(dh), Some(vh)) = (feed.dens_handle.clone(), feed.vel_handle.clone()) else {
        return;
    };
    if gpu_images.get(dh.id()).is_none() || gpu_images.get(vh.id()).is_none() {
        return;
    }
    upload.dens_id = Some(dh.id());
    upload.vel_id = Some(vh.id());
    upload.dens_bytes.clear();
    upload.dens_bytes.extend_from_slice(&feed.dens_bytes);
    upload.vel_bytes.clear();
    upload.vel_bytes.extend_from_slice(&feed.vel_bytes);
    feed.dirty = false;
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
    let layout = TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(u32::from(GAS_W) * 4),
        rows_per_image: Some(u32::from(GAS_H)),
    };
    if let (Some(id), bytes) = (upload.dens_id, &upload.dens_bytes)
        && let Some(gpu) = gpu_images.get(id)
    {
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &gpu.texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            bytes,
            layout,
            extent,
        );
    }
    if let (Some(id), bytes) = (upload.vel_id, &upload.vel_bytes)
        && let Some(gpu) = gpu_images.get(id)
    {
        queue.write_texture(
            TexelCopyTextureInfo {
                texture: &gpu.texture,
                mip_level: 0,
                origin: Origin3d::ZERO,
                aspect: TextureAspect::All,
            },
            bytes,
            layout,
            extent,
        );
    }
}
