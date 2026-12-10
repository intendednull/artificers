//! The world camera (CD §5.2 Action-Director framing; UA §3.9 integer scaling).
//!
//! - **Action:** critically damped spring follow of the active wizard, looking ahead along the
//!   aim. Right-drag pans (and releases the follow until the active wizard changes or `F`).
//! - **Retreat / Chaos (basic):** frame the centroid of the live bodies and the active wizard.
//! - **Zoom:** mouse wheel, 1×–3× of the "whole arena fits" scale.
//! - **Integer scaling** (`?intscale=1`, the default): whole screen pixels per cell, and the
//!   camera position snaps to screen pixels, so cells never shimmer.
//!
//! `Msaa::Off` and no tonemapping: cells are hard-edged pixels (C1 measured 4× MSAA as 3×
//! slower on software WebGL).

use std::time::Duration;

use bevy::app::ScheduleRunnerPlugin;
use bevy::camera::{RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::TextureFormat;
use bevy::window::ExitCondition;
use bevy::winit::WinitPlugin;
use sim::TurnPhase;

use crate::config::Config;
use crate::game::{Actors, GameSet, cell_to_world, world_to_cell};
use crate::input::{InputGate, LocalInput};

/// Native headless render target size (3× the canonical grid).
pub const HEADLESS_SIZE: (u32, u32) = (1536, 864);
/// Spring stiffness (rad/s); critically damped.
const OMEGA: f32 = 6.0;
/// Look-ahead along the aim at 1× zoom, in cells.
const LOOK_AHEAD: f32 = 40.0;

/// Marks the world camera.
#[derive(Component)]
pub struct WorldCamera;

/// The offscreen target in native headless mode.
#[derive(Resource)]
pub struct HeadlessTarget(pub Handle<Image>);

#[derive(Resource, Debug)]
pub struct CameraRig {
    /// World-space centre.
    pub center: Vec2,
    vel: Vec2,
    /// 1–3, relative to the fit-the-arena scale.
    pub zoom: f32,
    pub follow: bool,
    last_active: Option<sim::WizardId>,
    /// Screen pixels per cell this frame.
    pub ppc: f32,
}

/// Window and runner plugins: a real window, or (native `--headless`) none plus a loop runner.
pub fn add_platform_plugins(app: &mut App, cfg: &Config) {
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
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        let zoom = app.world().resource::<Config>().zoom;
        app.insert_resource(CameraRig {
            center: Vec2::ZERO,
            vel: Vec2::ZERO,
            zoom,
            follow: true,
            last_active: None,
            ppc: 1.0,
        })
        .add_systems(Startup, spawn_camera)
        .add_systems(Update, drive_camera.in_set(GameSet::Camera));
    }
}

fn spawn_camera(mut commands: Commands, cfg: Res<Config>, mut images: ResMut<Assets<Image>>) {
    let projection = Projection::Orthographic(OrthographicProjection {
        scaling_mode: ScalingMode::WindowSize,
        ..OrthographicProjection::default_2d()
    });
    let mut camera = commands.spawn((
        Camera2d,
        WorldCamera,
        projection,
        Tonemapping::None,
        Msaa::Off,
    ));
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

#[allow(clippy::too_many_arguments)]
fn drive_camera(
    time: Res<Time<Real>>,
    cfg: Res<Config>,
    gate: Res<InputGate>,
    keys: Res<ButtonInput<KeyCode>>,
    mouse: Res<ButtonInput<MouseButton>>,
    scroll: Res<AccumulatedMouseScroll>,
    motion: Res<AccumulatedMouseMotion>,
    actors: Res<Actors>,
    input: Res<LocalInput>,
    mut rig: ResMut<CameraRig>,
    mut camera: Query<(&Camera, &mut Transform, &mut Projection), With<WorldCamera>>,
) {
    let Ok((cam, mut tf, mut proj)) = camera.single_mut() else {
        return;
    };
    let Some(view) = cam.logical_viewport_size() else {
        return;
    };
    let (gw, gh) = (f32::from(actors.size.0), f32::from(actors.size.1));
    if gw == 0.0 {
        return;
    }
    let dt = time.delta_secs().min(0.1);

    if !gate.pointer_captured {
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        if lines != 0.0 {
            rig.zoom = (rig.zoom * 1.15f32.powf(lines)).clamp(1.0, 3.0);
        }
        if mouse.pressed(MouseButton::Right) && motion.delta != Vec2::ZERO {
            rig.follow = false;
            let d = motion.delta / rig.ppc.max(0.01);
            rig.center += Vec2::new(-d.x, d.y);
            rig.vel = Vec2::ZERO;
        }
    }
    if !gate.keys_captured && keys.just_pressed(KeyCode::KeyF) {
        rig.follow = true;
    }
    let active = actors.active();
    if active.map(|w| w.id) != rig.last_active {
        rig.last_active = active.map(|w| w.id);
        rig.follow = true;
    }

    // Pixels per cell: fit the whole arena (plus border) at 1×, then zoom.
    let fit = (view.x / (gw + 2.0)).min(view.y / (gh + 2.0));
    let mut ppc = fit * rig.zoom;
    if cfg.int_scale {
        ppc = ppc.round().max(1.0);
    }
    rig.ppc = ppc;

    if rig.follow {
        let wpos = |p: sim::Px| cell_to_world(Vec2::new(p.x as f32, p.y as f32), actors.size);
        let phase = actors.turn.map(|t| t.phase);
        let target = if !actors.bodies.is_empty()
            && matches!(phase, Some(TurnPhase::Retreat | TurnPhase::Chaos))
        {
            let mut sum: Vec2 = actors.bodies.iter().map(|b| wpos(b.pos)).sum();
            let mut n = actors.bodies.len() as f32;
            if let Some(w) = active {
                sum += wpos(w.pos);
                n += 1.0;
            }
            sum / n
        } else if let Some(w) = active {
            wpos(w.pos) + input.aim_dir * LOOK_AHEAD / rig.zoom
        } else {
            Vec2::ZERO
        };
        let accel = (target - rig.center) * OMEGA * OMEGA - rig.vel * 2.0 * OMEGA;
        rig.vel += accel * dt;
        let v = rig.vel;
        rig.center += v * dt;
    }

    // Keep the view on the arena: centre an axis that fits, clamp one that doesn't.
    let half = view / (2.0 * ppc);
    let (ax, ay) = ((gw + 2.0) / 2.0, (gh + 2.0) / 2.0);
    rig.center.x = if half.x >= ax {
        0.0
    } else {
        rig.center.x.clamp(-ax + half.x, ax - half.x)
    };
    rig.center.y = if half.y >= ay {
        0.0
    } else {
        rig.center.y.clamp(-ay + half.y, ay - half.y)
    };

    let mut pos = rig.center;
    if cfg.int_scale {
        pos = (pos * ppc).round() / ppc;
    }
    tf.translation = pos.extend(tf.translation.z);
    if let Projection::Orthographic(o) = &mut *proj {
        o.scaling_mode = ScalingMode::WindowSize;
        o.scale = 1.0 / ppc;
    }
}

/// Screen (logical px, viewport-relative) → sim cell, for the HUD world canvas (D2). `None`
/// outside the arena.
#[allow(dead_code)] // consumed by the D2 world canvas at integration
pub fn screen_to_cell(
    camera: &Camera,
    camera_tf: &GlobalTransform,
    screen: Vec2,
    size: (u16, u16),
) -> Option<IVec2> {
    let world = camera.viewport_to_world_2d(camera_tf, screen).ok()?;
    let c = world_to_cell(world, size).floor();
    let inside = c.x >= 0.0 && c.y >= 0.0 && c.x < f32::from(size.0) && c.y < f32::from(size.1);
    inside.then(|| IVec2::new(c.x as i32, c.y as i32))
}
