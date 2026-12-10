//! The Bevy client (tech §1, §2.8): a view over the plain-Rust `sim`, the `ui` model and the
//! transports. Builds natively (dev window) and for `wasm32-unknown-unknown` via `trunk`.
//!
//! # Status (C1 render spike)
//!
//! Renders a synthetic 512×288 cell grid ([`churn`]) through the tech §2.8 upload path
//! ([`world_render`]): an `Rgba8Uint` cell texture updated by dirty sub-rectangle, a material
//! LUT and the world shader, nearest-upscaled to the window. [`bench`] measures frame times.

mod bench;
mod churn;
mod palette;
mod ui_view;
mod world_render;

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;

use bench::{BenchPlugin, Config, HeadlessTarget, Source};
use churn::Grid;
use world_render::{CellFeed, CellMaterial, CellTexture, Probe, ProbeData, WorldRenderPlugin};

/// Background: `noir.void` (UA §1.2 A) until `theme.ron` exists.
const BACKDROP: Color = Color::srgb_u8(0x09, 0x0a, 0x0f);
/// UA §1.3 auto-shading: +18 % top rim, −22 % under-shadow (`render.ron` in the real client).
const RIM: f32 = 0.18;
const UNDER_SHADOW: f32 = 0.22;
/// Native headless render target: 3× the grid.
const HEADLESS_SIZE: (u32, u32) = (1536, 864);

fn main() {
    let cfg = Config::load();
    let probe = Probe::default();
    if let Ok(mut p) = probe.0.lock() {
        *p = ProbeData {
            gpu_wait: cfg.headless,
            ..default()
        };
    }
    let mut app = App::new();
    app.insert_resource(ClearColor(BACKDROP))
        .insert_resource(cfg.clone())
        .insert_resource(probe);
    if cfg.headless {
        app.add_plugins((
            DefaultPlugins
                .set(WindowPlugin {
                    primary_window: None,
                    exit_condition: ExitCondition::DontExit,
                    ..default()
                })
                .disable::<WinitPlugin>(),
            ScheduleRunnerPlugin::run_loop(Duration::ZERO),
        ));
    } else {
        app.add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Brimstroke".into(),
                // web/index.html provides this canvas; ignored natively.
                canvas: Some("#brimstroke".into()),
                fit_canvas_to_parent: true,
                ..default()
            }),
            ..default()
        }));
    }
    if !cfg.headless && !cfg.bench {
        app.add_plugins(ui_view::UiViewPlugin);
    }
    app.add_plugins((WorldRenderPlugin, BenchPlugin))
        .add_systems(Startup, setup)
        .run();
}

fn setup(
    mut commands: Commands,
    cfg: Res<Config>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<CellMaterial>>,
) {
    let (mut grid, cells) = Grid::new(bench::seed());
    let (w, h) = (churn::W, churn::H);
    let cell_tex = images.add(world_render::cell_image(w, h, &cells));
    // The texture starts with the full grid; discard the matching first full drain.
    let mut initial = Vec::new();
    grid.drain_render_dirty(&mut initial);
    commands.insert_resource(CellFeed {
        w,
        h,
        chunks: grid.chunk_count(),
        cells,
        dirty: Vec::new(),
    });
    commands.insert_resource(Source {
        grid,
        churn: cfg.churn,
        churn_ns: 0,
    });
    commands.insert_resource(cfg.upload);
    commands.insert_resource(CellTexture(cell_tex.clone()));

    let material = materials.add(CellMaterial {
        cells: cell_tex,
        lut: images.add(palette::lut_image()),
        shading: Vec4::new(RIM, UNDER_SHADOW, if cfg.shading { 1.0 } else { 0.0 }, 0.0),
    });
    commands.spawn((
        Mesh2d(meshes.add(Rectangle::new(f32::from(w), f32::from(h)))),
        MeshMaterial2d(material),
    ));

    // Fit the whole grid in the window, nearest by construction (the shader picks one cell per
    // fragment). Integer scaling is a Settings toggle for C2.
    let projection = Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::AutoMin {
            min_width: f32::from(w),
            min_height: f32::from(h),
        },
        ..OrthographicProjection::default_2d()
    });
    // No MSAA: cells are hard-edged pixels, and 4× MSAA (Bevy's default) quadruples fill cost,
    // which dominates on software WebGL.
    let mut camera = commands.spawn((Camera2d, projection, Tonemapping::None, Msaa::Off));
    if cfg.headless {
        let target = images.add(Image::new_target_texture(
            HEADLESS_SIZE.0,
            HEADLESS_SIZE.1,
            TextureFormat::Rgba8UnormSrgb,
            None,
        ));
        camera.insert(RenderTarget::Image(target.clone().into()));
        commands.insert_resource(HeadlessTarget(target));
    }
}
