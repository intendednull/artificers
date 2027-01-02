//! The world camera (CD §5.2 Action-Director framing; UA §3.9 integer scaling).
//!
//! **Two-stage pixel pipeline.** The world (cells, sprites) renders once per *cell* into a
//! small offscreen target ([`WorldCamera`], 1 target pixel = 1 cell), which a second camera
//! ([`ScreenCamera`]) blits to the window, scaled by `ppc` screen pixels per cell with nearest
//! sampling. Every per-cell shader cost is paid once per cell instead of once per screen pixel
//! (4–9× fewer fragments at 2–3×); smooth scrolling comes from offsetting the blit by the
//! sub-cell remainder of the camera position. C3's light pass can share the cell-res target.
//!
//! Framing:
//! - **Action:** critically damped spring follow of the active artificer, looking ahead along the
//!   aim. Right-drag pans (and releases the follow until the active artificer changes or `F`).
//! - **Retreat / Chaos (basic):** frame the centroid of the live bodies and the active artificer.
//! - **Zoom:** mouse wheel, 1×–3× of the "whole arena fits" scale.
//! - **Integer scaling** (`?intscale=1`, default): whole screen pixels per cell, and the camera
//!   snaps to screen pixels, so cells never shimmer. Off: fractional scale, still nearest.
//!
//! `Msaa::Off` and no tonemapping on both cameras: cells are hard-edged pixels.

#[cfg(not(target_arch = "wasm32"))]
use std::time::Duration;

#[cfg(not(target_arch = "wasm32"))]
use bevy::app::ScheduleRunnerPlugin;
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget, ScalingMode};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::ImageSampler;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::sprite::Anchor;
use bevy::sprite_render::SpriteMeshMaterial;
use bevy::window::PrimaryWindow;
#[cfg(not(target_arch = "wasm32"))]
use bevy::{window::ExitCondition, winit::WinitPlugin};
use sim::TurnPhase;

use crate::config::{BlitMode, Config};
use crate::fonts::Fonts;
use crate::game::{Actors, GameSet, cell_to_world, world_to_cell};
use crate::input::{InputGate, LocalInput};
use crate::pointer::Pointer;
use crate::render_order::retarget;

/// Native headless render target size (3× the canonical grid).
pub const HEADLESS_SIZE: (u32, u32) = (1536, 864);
/// Spring stiffness (rad/s); critically damped.
const OMEGA: f32 = 6.0;
/// Directional camera-kick spring natural frequency (rad/s; chunky lunge + clean return).
const KICK_OMEGA: f32 = 13.5;
/// Maximum directional camera kick displacement (sim cells).
const MAX_KICK_CELLS: f32 = 22.0;
/// Look-ahead along the aim at 1× zoom, in cells.
const LOOK_AHEAD: f32 = 40.0;
/// Render layer of the blit sprite (the world uses the default layer 0).
pub const SCREEN_LAYER: usize = 31;

/// The cell-resolution world camera.
#[derive(Component)]
pub struct WorldCamera;

/// What a phone's HUD covers at the top and at the bottom of the window, in logical px. Nothing on a desktop.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Room {
    pub top: f32,
    pub bottom: f32,
}

impl Room {
    /// How high the camera's centre may stand, lowest and highest: the arena's floor comes down to the edge of the
    /// spell bar, and its ceiling to the edge of the turn display. `half` is half the arena with its border.
    fn heights(self, half: f32, view: f32, ppc: f32) -> (f32, f32) {
        let spare = half - view / (2. * ppc);
        let lo = (-spare - self.bottom / ppc).min(0.);
        let hi = (spare + self.top / ppc).max(0.);
        (lo, hi)
    }

    /// Where an arena that fits the window stands: on the bar, and only as far below the turn display as somebody up
    /// there needs. If the window is too low for the highest and the lowest player, whoever acts is in sight.
    /// `players` are the middle of each living player, y up, and whether they act.
    fn stand(
        self,
        (lo, hi): (f32, f32),
        view: f32,
        ppc: f32,
        players: impl Iterator<Item = (f32, bool)>,
    ) -> f32 {
        let above = (view / 2. - self.top) / ppc;
        let below = (view / 2. - self.bottom) / ppc;
        let (mut all, mut acting, mut lowest) = (lo, lo, hi);
        for (y, acts) in players {
            let high = y + HEAD - above;
            all = all.max(high);
            lowest = lowest.min(y - FEET + below);
            if acts {
                acting = acting.max(high);
            }
        }
        all.min(lowest).max(acting).clamp(lo, hi)
    }
}

/// From the middle of a player to over the hat, and to the ground.
const HEAD: f32 = 16.;
const FEET: f32 = 8.;

/// The camera that blits the world target to the window.
#[derive(Component)]
pub struct ScreenCamera;

/// The blit sprite (or mesh, under `?blit=mesh`).
#[derive(Component)]
pub struct WorldBlit;

/// Half-index (`0` = left, `1` = right) on the two `WorldBlit` sprites under `?blit=split`.
#[derive(Component, Clone, Copy)]
pub struct WorldBlitHalf(pub u8);

/// Root entity of the `?probe=sprites` 1-instance vs 2-instance batch probe on `SCREEN_LAYER`.
#[derive(Component)]
struct SpriteProbeRoot;

/// Texel rectangle for one half of a `?blit=split` image.
pub fn half_rect(half: u8, size: UVec2) -> Rect {
    let (w, h) = (size.x as f32, size.y as f32);
    if half == 0 {
        Rect::new(0.0, 0.0, w * 0.5, h)
    } else {
        Rect::new(w * 0.5, 0.0, w, h)
    }
}

/// The offscreen target in native headless mode (screenshots read it).
#[derive(Resource)]
pub struct HeadlessTarget(pub Handle<Image>);

/// Spring-damped directional camera kick on big blasts, Ultimates and KOs (Juice-1).
/// Strictly respects `Config::fx.shake` (zero when shake is off) and `reduced_flash`.
#[derive(Resource, Debug, Default, Clone, Copy)]
pub struct CameraKick {
    /// Current screen-camera kick displacement in sim cells (world space, y up).
    pub offset: Vec2,
    vel: Vec2,
}

impl CameraKick {
    /// Applies a directional kick impulse along `dir` (world space, y up).
    pub fn impulse(
        &mut self,
        dir: Vec2,
        strength_cells: f32,
        shake_scale: f32,
        reduced_flash: bool,
    ) {
        if shake_scale <= 0.0 || strength_cells <= 0.0 {
            self.clear();
            return;
        }
        let unit = dir.normalize_or_zero();
        if unit == Vec2::ZERO {
            return;
        }
        let flash_cap = if reduced_flash { 0.35 } else { 1.0 };
        let mag = (strength_cells * shake_scale.clamp(0.0, 1.0) * flash_cap).min(MAX_KICK_CELLS);
        // Immediate punch displacement + outward impulse so the lunge feels massive and instant.
        self.offset = (self.offset + unit * (mag * 0.58)).clamp_length_max(MAX_KICK_CELLS);
        self.vel += unit * (mag * KICK_OMEGA * 1.05);
    }

    /// Advances the critically-damped return spring back to `Vec2::ZERO`.
    pub fn step(&mut self, dt: f32, shake_scale: f32) {
        if shake_scale <= 0.0 {
            self.clear();
            return;
        }
        let dt = dt.clamp(0.0, 0.05);
        let accel = -self.offset * (KICK_OMEGA * KICK_OMEGA) - self.vel * (2.0 * KICK_OMEGA);
        self.vel += accel * dt;
        self.offset = (self.offset + self.vel * dt).clamp_length_max(MAX_KICK_CELLS);
        if self.offset.length_squared() < 1e-4 && self.vel.length_squared() < 1e-2 {
            self.clear();
        }
    }

    pub fn clear(&mut self) {
        self.offset = Vec2::ZERO;
        self.vel = Vec2::ZERO;
    }
}

#[derive(Resource, Debug)]
pub struct CameraRig {
    /// World-space centre (cells, y up, arena centred).
    pub center: Vec2,
    vel: Vec2,
    /// 1–3, relative to the fit-the-arena scale.
    pub zoom: f32,
    pub follow: bool,
    last_active: Option<sim::ArtificerId>,
    last_phase: Option<TurnPhase>,
    /// Screen pixels per cell this frame.
    pub ppc: f32,
    /// Logical viewport size in screen pixels.
    pub view: Vec2,
    /// Current world target size in cells.
    pub target_size: UVec2,
    /// The local player is choosing a Live Trial respawn: the whole arena is in view.
    picking: bool,
    /// Height of a picture that does not scroll, and the match, scale and window it was for.
    rest: Option<(f32, (u64, f32, Vec2))>,
}

impl CameraRig {
    /// Screen position (logical px, viewport-relative, y down) → world (cells, y up).
    pub fn screen_to_world(&self, screen: Vec2) -> Vec2 {
        let d = (screen - self.view / 2.0) / self.ppc.max(0.01);
        self.center + Vec2::new(d.x, -d.y)
    }

    /// Screen position → sim cell, for the HUD world canvas (D2). `None` outside the arena.
    pub fn screen_to_cell(&self, screen: Vec2, size: (u16, u16)) -> Option<IVec2> {
        let c = world_to_cell(self.screen_to_world(screen), size).floor();
        let inside = c.x >= 0.0 && c.y >= 0.0 && c.x < f32::from(size.0) && c.y < f32::from(size.1);
        inside.then(|| IVec2::new(c.x as i32, c.y as i32))
    }

    #[cfg(test)]
    pub(crate) fn for_test(center: Vec2, ppc: f32, view: Vec2) -> Self {
        Self::from_view(center, ppc, view)
    }

    /// A still rig showing `center` at `ppc` in a `view`-sized viewport: the transform of a
    /// frame already drawn (`early_input.rs` maps clicks between frames through it).
    pub(crate) fn from_view(center: Vec2, ppc: f32, view: Vec2) -> Self {
        Self {
            center,
            vel: Vec2::ZERO,
            zoom: 1.0,
            follow: true,
            last_active: None,
            last_phase: None,
            ppc,
            view,
            target_size: UVec2::ZERO,
            picking: false,
            rest: None,
        }
    }
}

/// Window and runner plugins: a real window, or (native `--headless`) none plus a loop runner.
/// Bevy's `DefaultPlugins` for this build's features, one by one: the group itself would bring its
/// log plugin and with it a regular-expression engine (`console.rs` prints the messages instead).
/// A new Bevy version can add to the group: compare with `bevy_internal/src/default_plugins.rs`.
#[cfg(target_arch = "wasm32")]
pub fn add_platform_plugins(app: &mut App, _: &Config) {
    app.add_plugins((
        bevy::app::PanicHandlerPlugin,
        bevy::app::TaskPoolPlugin::default(),
        bevy::diagnostic::FrameCountPlugin,
        bevy::time::TimePlugin,
        bevy::transform::TransformPlugin,
        bevy::diagnostic::DiagnosticsPlugin,
        bevy::input::InputPlugin,
        WindowPlugin {
            primary_window: Some(main_window()),
            ..default()
        },
        bevy::a11y::AccessibilityPlugin,
        // The browser serves finished assets. Probing for sidecar metadata
        // would add a failing request on every visit to the Lab.
        AssetPlugin {
            meta_check: bevy::asset::AssetMetaCheck::Never,
            ..default()
        },
    ));
    app.add_plugins((
        bevy::winit::WinitPlugin::default(),
        bevy::render::RenderPlugin::default(),
        ImagePlugin::default(),
        bevy::mesh::MeshPlugin,
        bevy::camera::CameraPlugin,
        bevy::core_pipeline::CorePipelinePlugin,
        bevy::sprite::SpritePlugin,
        bevy::sprite_render::SpriteRenderPlugin,
        bevy::text::TextPlugin,
        bevy::ui::UiPlugin,
        bevy::ui_render::UiRenderPlugin,
    ));
}

#[cfg(not(target_arch = "wasm32"))]
pub fn add_platform_plugins(app: &mut App, cfg: &Config) {
    if cfg.headless {
        let plugins = DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .disable::<WinitPlugin>()
            .disable::<bevy::audio::AudioPlugin>();
        app.add_plugins((plugins, ScheduleRunnerPlugin::run_loop(Duration::ZERO)));
    } else {
        let plugins = DefaultPlugins.set(WindowPlugin {
            primary_window: Some(main_window()),
            ..default()
        });
        // Speaker safety (native-spec §3.1): `DefaultPlugins` must never open an audio device
        // implicitly; `audio::AudioPlugin` adds `bevy::audio::AudioPlugin` only outside silent mode.
        app.add_plugins(plugins.disable::<bevy::audio::AudioPlugin>());
    }
}

fn main_window() -> Window {
    Window {
        title: "Artificers".into(),
        // web/index.html provides this canvas; ignored natively.
        canvas: Some("#artificers".into()),
        fit_canvas_to_parent: true,
        // The first render precedes the canvas resize observer. Avoid allocating the
        // default 1280×720 targets at phone DPR alongside the actual phone targets.
        // Winit applies the scale factor to these CSS pixels.
        #[cfg(target_arch = "wasm32")]
        resolution: web_sys::window()
            .and_then(|w| {
                let width = w.inner_width().ok()?.as_f64()? as u32;
                let height = w.inner_height().ok()?.as_f64()? as u32;
                (width > 0 && height > 0).then_some((width, height).into())
            })
            .unwrap_or_default(),
        ..default()
    }
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        let zoom = app.world().resource::<Config>().zoom;
        // The blit: a `ColorMaterial` under `?blit=mesh`, else a sprite, which Bevy also draws
        // through a material.
        crate::render_order::after_images::<ColorMaterial>(app);
        crate::render_order::after_images::<SpriteMeshMaterial>(app);
        app.init_resource::<CameraKick>()
            .insert_resource(CameraRig {
                center: Vec2::ZERO,
                vel: Vec2::ZERO,
                zoom,
                follow: true,
                last_active: None,
                last_phase: None,
                ppc: 1.0,
                view: Vec2::ONE,
                target_size: UVec2::ZERO,
                picking: false,
                rest: None,
            })
            .add_systems(Startup, spawn_cameras)
            .add_systems(
                Update,
                (drive_camera, place_world).chain().in_set(GameSet::Camera),
            );
    }
}

fn world_target(images: &mut Assets<Image>, size: UVec2, int_scale: bool) -> Handle<Image> {
    let mut img = Image::new_target_texture(size.x, size.y, TextureFormat::Rgba8UnormSrgb, None);
    img.sampler = if int_scale {
        ImageSampler::nearest()
    } else {
        ImageSampler::linear()
    };
    images.add(img)
}

/// A 2×2 four-colour swatch (red, green / blue, yellow). Healthy UVs show four crisp quadrants;
/// broken UVs (the Adreno 650 P0) collapse to one flat colour. A standing real-device smoke check.
fn probe_swatch_image(images: &mut Assets<Image>) -> Handle<Image> {
    let mut img = Image::new(
        Extent3d {
            width: 2,
            height: 2,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        vec![
            255, 40, 40, 255, 40, 220, 60, 255, //
            50, 90, 255, 255, 255, 230, 40, 255,
        ],
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    images.add(img)
}

fn spawn_cameras(
    mut commands: Commands,
    cfg: Res<Config>,
    mut images: ResMut<Assets<Image>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut color_mats: ResMut<Assets<ColorMaterial>>,
    fonts: Option<Res<Fonts>>,
) {
    let world_rt = world_target(&mut images, UVec2::new(2, 2), cfg.int_scale);
    commands.spawn((
        Camera2d,
        Camera {
            // C3's post passes use −6..−4 (light) and −1 (composite into the blit's image).
            order: -2,
            ..default()
        },
        WorldCamera,
        RenderTarget::Image(world_rt.clone().into()),
        Projection::Orthographic(OrthographicProjection {
            scaling_mode: ScalingMode::WindowSize,
            ..OrthographicProjection::default_2d()
        }),
        Tonemapping::None,
        Msaa::Off,
    ));
    match cfg.blit {
        BlitMode::Sprite => {
            commands.spawn((
                WorldBlit,
                Sprite::from_image(world_rt),
                Transform::default(),
                RenderLayers::layer(SCREEN_LAYER),
            ));
        }
        BlitMode::Split => {
            for half in [0u8, 1] {
                commands.spawn((
                    WorldBlit,
                    WorldBlitHalf(half),
                    Sprite::from_image(world_rt.clone()),
                    Transform::from_xyz(0.0, 0.0, if half == 0 { 0.0 } else { 0.001 }),
                    RenderLayers::layer(SCREEN_LAYER),
                ));
            }
        }
        BlitMode::Mesh => {
            let mesh = meshes.add(Rectangle::new(1.0, 1.0));
            let mat = color_mats.add(ColorMaterial {
                color: Color::WHITE,
                texture: Some(world_rt),
                ..default()
            });
            commands.spawn((
                WorldBlit,
                Mesh2d(mesh),
                MeshMaterial2d(mat),
                Transform::default(),
                RenderLayers::layer(SCREEN_LAYER),
            ));
        }
    }
    if cfg.probe_sprites {
        // Two distinct images: one lone sprite (1-instance batch) beside two sprites sharing one
        // image (2-instance batch) at adjacent Z above `juice::Z_TEXT` (50.0).
        let img_lone = probe_swatch_image(&mut images);
        let img_pair = probe_swatch_image(&mut images);
        let text_font = match fonts {
            Some(f) => TextFont::from_font_size(12.0).with_font(f.body.clone()),
            None => TextFont::from_font_size(12.0),
        };
        let root = commands
            .spawn((
                SpriteProbeRoot,
                Transform::default(),
                Visibility::Visible,
                RenderLayers::layer(SCREEN_LAYER),
            ))
            .id();
        let sw = Some(Vec2::splat(28.0));
        commands.spawn((
            Sprite {
                image: img_lone,
                color: Color::WHITE,
                custom_size: sw,
                ..default()
            },
            Transform::from_xyz(20.0, -20.0, 80.0),
            RenderLayers::layer(SCREEN_LAYER),
            ChildOf(root),
        ));
        commands.spawn((
            Sprite {
                image: img_pair.clone(),
                color: Color::WHITE,
                custom_size: sw,
                ..default()
            },
            Transform::from_xyz(72.0, -20.0, 80.1),
            RenderLayers::layer(SCREEN_LAYER),
            ChildOf(root),
        ));
        commands.spawn((
            Sprite {
                image: img_pair,
                color: Color::WHITE,
                custom_size: sw,
                ..default()
            },
            Transform::from_xyz(106.0, -20.0, 80.2),
            RenderLayers::layer(SCREEN_LAYER),
            ChildOf(root),
        ));
        for (label, x) in [("1x", 20.0), ("2x PAIR", 89.0)] {
            commands.spawn((
                Text2d::new(label),
                text_font.clone(),
                TextColor(Color::WHITE),
                Anchor::CENTER,
                Transform::from_xyz(x, -42.0, 81.0),
                RenderLayers::layer(SCREEN_LAYER),
                ChildOf(root),
            ));
        }
    }
    let mut screen = commands.spawn((
        Camera2d,
        Camera {
            order: 0,
            clear_color: ClearColorConfig::Default,
            ..default()
        },
        ScreenCamera,
        RenderLayers::layer(SCREEN_LAYER),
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
        screen.insert(RenderTarget::Image(target.clone().into()));
        commands.insert_resource(HeadlessTarget(target));
    }
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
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
    (has_ui, lab): (
        Option<Res<crate::ui_view::input::HitList>>,
        Option<Res<crate::hub::Lab>>,
    ),
    time_scale: Option<Res<crate::juice::PresentationTimeScale>>,
    mut pointer: ResMut<Pointer>,
    mut rig: ResMut<CameraRig>,
    mut kick: ResMut<CameraKick>,
    (window, screen): (
        Query<&Window, With<PrimaryWindow>>,
        Query<&Camera, With<ScreenCamera>>,
    ),
    _main: bevy::ecs::system::NonSendMarker,
) {
    // The window has its new size already; the camera's is last frame's, which would leave bare
    // sides for a frame after a resize or a rotation. Headless has no window.
    let view = match window.single() {
        Ok(w) => Some(w.size()).filter(|s| s.x > 0.0 && s.y > 0.0),
        Err(_) => screen.single().ok().and_then(Camera::logical_viewport_size),
    };
    let Some(view) = view else {
        return;
    };
    rig.view = view;
    let (gw, gh) = (f32::from(actors.size.0), f32::from(actors.size.1));
    if gw == 0.0 {
        return;
    }
    if lab.as_deref().is_some_and(|l| l.visible) {
        rig.zoom = 1.;
        rig.center = Vec2::ZERO;
        rig.vel = Vec2::ZERO;
        rig.ppc = crate::hub::fit(view);
        rig.last_active = None;
        rig.last_phase = None;
        kick.step(time.delta_secs().min(0.1), 0.);
        return;
    }
    let raw_dt = time.delta_secs().min(0.1);
    kick.step(raw_dt, cfg.fx.shake);
    let slow_k = time_scale
        .as_deref()
        .map_or(1.0, |ts| ts.scale.clamp(0.60, 1.0));
    let dt = raw_dt * slow_k;
    let ui_present = has_ui.is_some();
    let (pan_held, center_just_pressed) = crate::input::with_keybinds(ui_present, |binds| {
        (
            crate::input::action_pressed(binds, ui::KeyAction::CancelOrPan, &keys, &mouse)
                || pointer.mouse.right_pressed,
            !gate.keys_captured
                && crate::input::action_just_pressed(
                    binds,
                    ui::KeyAction::CenterCamera,
                    &keys,
                    &mouse,
                ),
        )
    });

    let (watching, free, room) = if ui_present {
        crate::ui_view::core::try_with(|c| {
            let m = &c.shell.model;
            (m.watching(), m.camera_free(), phone_room(c, view))
        })
        .unwrap_or_default()
    } else {
        (false, false, Room::default())
    };
    if watching {
        rig.follow = !free;
    }
    // Two-finger pinch-zoom and pan on `canvas.hud.world` (mobile spec §3.4).
    if pointer.pinch.active {
        apply_pinch_to_rig(&mut rig, pointer.pinch);
    } else if !gate.pointer_captured && !pointer.touch_active() {
        let lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        if lines != 0.0 {
            rig.zoom = (rig.zoom * 1.15f32.powf(lines)).clamp(1.0, 3.0);
        }
        if (pan_held || watching && pointer.mouse.left_pressed) && motion.delta != Vec2::ZERO {
            rig.follow = false;
            let d = motion.delta / rig.ppc.max(0.01);
            rig.center += Vec2::new(-d.x, d.y);
            rig.vel = Vec2::ZERO;
        }
    }
    if center_just_pressed || pointer.take_refollow_camera() {
        rig.follow = true;
    }
    if watching && !gate.keys_captured {
        let d = Vec2::new(
            f32::from(u8::from(keys.pressed(KeyCode::ArrowRight)))
                - f32::from(u8::from(keys.pressed(KeyCode::ArrowLeft))),
            f32::from(u8::from(keys.pressed(KeyCode::ArrowUp)))
                - f32::from(u8::from(keys.pressed(KeyCode::ArrowDown))),
        );
        if d != Vec2::ZERO {
            rig.follow = false;
            rig.center += d * dt * 150.;
            rig.vel = Vec2::ZERO;
        }
    }
    let active = actors.active();
    if active.map(|w| w.id) != rig.last_active {
        rig.last_active = active.map(|w| w.id);
        if !watching {
            rig.follow = true;
        }
    }
    // Live Trial respawn pick (`lives-spec.md` §6): the whole arena fits while the window is
    // open, so any spot can be picked. Dropping in returns the camera to the Artificer; the
    // player's own zoom is kept for then.
    let picking = actors.match_generation > 0
        && crate::play::with_net(|n| n.local_pick().is_some()).unwrap_or(false);
    if picking != rig.picking {
        rig.picking = picking;
        rig.follow = true;
    }
    // Re-engage follow automatically on TurnIntro or projectile launch / Chaos (mobile spec §3.4).
    let phase = actors.turn.map(|t| t.phase);
    if phase != rig.last_phase {
        let re_follow = matches!(phase, Some(TurnPhase::TurnIntro | TurnPhase::Chaos))
            || (rig.last_phase == Some(TurnPhase::Action) && phase == Some(TurnPhase::Retreat));
        if re_follow && !watching {
            rig.follow = true;
        }
        rig.last_phase = phase;
    }

    // The phone dock used to hide the whole sand bed while the tools
    // covered the pool. Frame the static room at fit, leaving manual
    // zoom, combat cameras and the player’s aim alone.
    if rig.zoom == 1.0
        && ui_present
        && crate::play::in_practice()
        && let Some(safe) = crate::ui_view::core::with(|c| {
            (c.shell.model.layout() == ui::LayoutMode::CompactTouch).then_some(c.safe_area)
        })
    {
        let (centre, scale) = practice_fit(view, safe);
        rig.center = centre;
        rig.vel = Vec2::ZERO;
        rig.ppc = scale;
        rig.last_phase = actors.turn.map(|t| t.phase);
        rig.last_active = actors.active().map(|a| a.id);
        return;
    }

    // Pixels per cell: fit the whole arena (plus border) at 1×, then zoom.
    // The overview for a respawn stands above a phone's spell bar: what lies behind it takes no tap.
    let high = if picking {
        view.y - room.bottom
    } else {
        view.y
    };
    let fit = (view.x / (gw + 2.0)).min(high / (gh + 2.0));
    let mut ppc = fit * if rig.picking { 1.0 } else { rig.zoom };
    // Whole pixels per cell keep the art crisp, but a Large map on a phone needs less than
    // one pixel per cell to fit: the pick overview takes the exact fit.
    if cfg.int_scale && !rig.picking {
        ppc = ppc.round().max(1.0);
    }
    rig.ppc = ppc;

    let half = (Vec2::new(gw, gh) + 2.) * 0.5;
    let side = (half.x - view.x / (2. * ppc)).max(0.);
    let mut heights = room.heights(half.y, view.y, ppc);
    let fits = half.y * 2. * ppc <= view.y;
    if fits && room != Room::default() {
        let acting = active.map(|w| w.id);
        let players = (actors.artificers.iter())
            .filter(|a| a.alive && !rig.picking)
            .map(|a| (gh * 0.5 - a.pos.y as f32, Some(a.id) == acting));
        let want = room.stand(heights, view.y, ppc, players);
        let key = (actors.match_generation, ppc, view);
        let now = match rig.rest {
            Some((now, of)) if of == key && (want - now).abs() * ppc > 0.5 => {
                now + (want - now) * (1. - (-OMEGA * dt).exp())
            }
            _ => want,
        };
        rig.rest = Some((now, key));
        heights = (now, now);
    }
    let (lo, hi) = (Vec2::new(-side, heights.0), Vec2::new(side, heights.1));
    if rig.follow || watching {
        let wpos = |p: sim::Px| cell_to_world(Vec2::new(p.x as f32, p.y as f32), actors.size);
        let phase = actors.turn.map(|t| t.phase);
        let target = if rig.picking {
            Vec2::ZERO
        } else if !actors.bodies.is_empty()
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
            let live_human = if actors.match_generation > 0 {
                crate::play::with_net(|n| n.human_turn()).unwrap_or(false)
            } else {
                true
            };
            if crate::sprites::is_local_human_turn(&actors, live_human) {
                wpos(w.pos) + input.aim_dir * LOOK_AHEAD / rig.zoom
            } else {
                wpos(w.pos)
            }
        } else {
            Vec2::ZERO
        };
        if watching {
            rig.update_watcher_follow(free, target, (lo, hi));
            if free == rig.follow {
                crate::ui_view::core::with(|c| c.act(ui::UiAction::CameraFree(!rig.follow)));
            }
        }
        if rig.follow {
            let accel = (target - rig.center) * OMEGA * OMEGA - rig.vel * 2.0 * OMEGA;
            rig.vel += accel * dt;
            let v = rig.vel;
            rig.center += v * dt;
        }
    }

    // Keep the view on the arena: centre an axis that fits, clamp one that doesn't.
    rig.center = rig.center.clamp(lo, hi);
    if cfg.int_scale {
        rig.center = (rig.center * ppc).round() / ppc;
    }
}

impl CameraRig {
    fn update_watcher_follow(&mut self, was_free: bool, target: Vec2, range: (Vec2, Vec2)) {
        // A swipe that cannot move the picture leaves follow on. Once the
        // watcher has moved away, a player arriving there cannot take it back.
        let unmoved = !was_free && same_view(self.center, target, range, self.ppc);
        if range.0 == range.1 || unmoved {
            self.follow = true;
        }
    }
}

fn same_view(center: Vec2, target: Vec2, (lo, hi): (Vec2, Vec2), ppc: f32) -> bool {
    let shown = |p: Vec2| (p.clamp(lo, hi) * ppc).round();
    shown(center) == shown(target)
}

/// What covers the arena on this screen. The same numbers place the controls (`ui_view/view.rs`, `ui_view/replay.rs`).
pub(crate) fn phone_room(c: &crate::ui_view::core::Core, view: Vec2) -> Room {
    use ui::model::Screen;
    let m = &c.shell.model;
    if m.layout() != ui::LayoutMode::CompactTouch {
        return Room::default();
    }
    let safe = c.safe_area;
    let (top, bottom) = match m.screen() {
        // Whoever watches has no spells.
        Screen::Match { .. } if m.watching() => (TURN_DISPLAY, 0.),
        Screen::Match { .. } => (TURN_DISPLAY, SPELL_BAR + safe.bottom),
        Screen::Replay if view.x - safe.left - safe.right < 600. => (80., 114. + safe.bottom),
        Screen::Replay => (58., 66. + safe.bottom),
        _ => return Room::default(),
    };
    Room {
        top: top + safe.top,
        bottom,
    }
}

/// Lower edge of a phone's turn display and upper edge of its spell bar, from their side of the safe area.
const TURN_DISPLAY: f32 = 42.;
const SPELL_BAR: f32 = 66.;

/// Keep both basins clear of the tools at right and the charge strip
/// above the dock. The last 36 rows are decorative foundation stone.
fn practice_fit(view: Vec2, safe: crate::shell::SafeAreaInsets) -> (Vec2, f32) {
    let left = safe.left + 4.0;
    let right = view.x - safe.right - crate::ui_view::view::PRACTICE_TOOLS_WIDTH - 10.0;
    let bottom = view.y - safe.bottom - 92.0;
    let h = 252.0;
    let fit = ((right - left) / crate::hub::WIDTH)
        .min((bottom - safe.top) / h)
        .max(0.25);
    let scale = if (1.0..1.10).contains(&fit) { 1.0 } else { fit };
    let centre_x = (left + right) * 0.5;
    let top = safe.top + (bottom - safe.top - h * scale) * 0.5;
    let shift = Vec2::new(
        view.x * 0.5 - centre_x,
        top + crate::hub::HEIGHT * 0.5 * scale - view.y * 0.5,
    );
    (shift.round() / scale, scale)
}

/// Applies one frame of two-finger pinch-zoom and midpoint pan to [`CameraRig`] (mobile spec §3.4).
fn apply_pinch_to_rig(rig: &mut CameraRig, pinch: crate::pointer::PinchDelta) {
    rig.follow = false;
    rig.vel = Vec2::ZERO;
    if (pinch.zoom_ratio - 1.0).abs() > 1e-4 {
        rig.zoom = (rig.zoom * pinch.zoom_ratio).clamp(1.0, 3.0);
    }
    if pinch.pan_px != Vec2::ZERO {
        let d = pinch.pan_px / rig.ppc.max(0.01);
        rig.center += Vec2::new(-d.x, d.y);
    }
}

/// Sizes the cell-res target to the view (+2 cells of margin, even), puts the world camera on
/// whole cells and offsets the blit by the sub-cell remainder.
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn place_world(
    cfg: Res<Config>,
    mut rig: ResMut<CameraRig>,
    mut images: ResMut<Assets<Image>>,
    mut color_mats: ResMut<Assets<ColorMaterial>>,
    mut world_cam: Query<(&mut Transform, &mut RenderTarget, &mut Projection), With<WorldCamera>>,
    mut blit_sprites: Query<
        (&mut Transform, &mut Sprite, Option<&WorldBlitHalf>),
        (
            With<WorldBlit>,
            Without<WorldCamera>,
            Without<SpriteProbeRoot>,
        ),
    >,
    mut blit_meshes: Query<
        (&mut Transform, &MeshMaterial2d<ColorMaterial>),
        (
            With<WorldBlit>,
            Without<Sprite>,
            Without<WorldCamera>,
            Without<SpriteProbeRoot>,
        ),
    >,
    mut probe_root: Query<
        &mut Transform,
        (
            With<SpriteProbeRoot>,
            Without<WorldCamera>,
            Without<WorldBlit>,
        ),
    >,
) {
    let Ok((mut cam_tf, mut target, mut projection)) = world_cam.single_mut() else {
        return;
    };
    let ppc = rig.ppc.max(0.01);
    let even = |v: f32| ((v.ceil() as u32 + 2).div_ceil(2) * 2).max(2);
    let size = UVec2::new(even(rig.view.x / ppc), even(rig.view.y / ppc));
    let mut new_rt = None;
    if size != rig.target_size {
        rig.target_size = size;
        let rt = world_target(&mut images, size, cfg.int_scale);
        retarget(&mut target, &mut projection, rt.clone());
        new_rt = Some(rt);
    } else if let RenderTarget::Image(rt) = &*target
        && let Some(mut img) = images.get_mut(&rt.handle)
    {
        let want = if cfg.int_scale {
            ImageSampler::nearest()
        } else {
            ImageSampler::linear()
        };
        if img.sampler != want {
            img.sampler = want;
        }
    }
    let whole = rig.center.floor();
    cam_tf.translation = whole.extend(cam_tf.translation.z);
    let frac = rig.center - whole;
    let total = size.as_vec2() * ppc;
    let offset = -frac * ppc;

    for (mut blit_tf, mut sprite, half) in &mut blit_sprites {
        if let Some(rt) = &new_rt {
            sprite.image = rt.clone();
        }
        if let Some(half) = half {
            let img_size = images.get(&sprite.image).map_or(size, Image::size);
            sprite.rect = Some(half_rect(half.0, img_size));
            sprite.custom_size = Some(Vec2::new(total.x * 0.5, total.y));
            let sign = if half.0 == 0 { -0.25 } else { 0.25 };
            let z = if half.0 == 0 { 0.0 } else { 0.001 };
            blit_tf.translation = Vec3::new(offset.x + total.x * sign, offset.y, z);
        } else {
            sprite.custom_size = Some(total);
            blit_tf.translation = offset.extend(0.0);
        }
    }
    for (mut blit_tf, mat_h) in &mut blit_meshes {
        if let Some(rt) = &new_rt
            && let Some(mut mat) = color_mats.get_mut(&mat_h.0)
        {
            mat.texture = Some(rt.clone());
        }
        blit_tf.scale = total.extend(1.0);
        blit_tf.translation = offset.extend(0.0);
    }
    if let Ok(mut root_tf) = probe_root.single_mut() {
        root_tf.translation = Vec3::new(-rig.view.x * 0.5 + 16.0, rig.view.y * 0.5 - 8.0, 0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_pool_and_sand_are_clear_of_phone_tools_and_hit_test_at_the_same_cells() {
        for (w, h) in [(800., 360.), (844., 390.), (960., 412.)] {
            let view = Vec2::new(w, h);
            let safe = crate::shell::SafeAreaInsets {
                left: 44.,
                right: 44.,
                top: 0.,
                bottom: 16.,
            };
            let (center, ppc) = practice_fit(view, safe);
            let rig = rig(center, ppc, view);
            for cell in [
                IVec2::new(452, 170),
                IVec2::new(490, 192),
                IVec2::new(218, 236),
                IVec2::new(192, 251),
                IVec2::new(59, 171),
            ] {
                let delta = cell_to_world(cell.as_vec2() + Vec2::splat(0.5), (512, 288)) - center;
                let screen = view * 0.5 + Vec2::new(delta.x, -delta.y) * ppc;
                assert!(
                    screen.x > safe.left
                        && screen.x
                            < w - safe.right - crate::ui_view::view::PRACTICE_TOOLS_WIDTH - 6.
                );
                assert!(screen.y < h - safe.bottom - 89.);
                assert_eq!(rig.screen_to_cell(screen, (512, 288)), Some(cell));
            }
        }
    }

    /// Phones from the smallest to the largest, and what their HUD covers.
    fn phones() -> impl Iterator<Item = (Vec2, Room)> {
        [
            (568., 320., 0.),
            (640., 360., 21.),
            (667., 375., 21.),
            (800., 360., 0.),
            (844., 390., 21.),
            (915., 412., 0.),
            (932., 430., 21.),
        ]
        .into_iter()
        .map(|(w, h, below)| {
            let room = Room {
                top: TURN_DISPLAY,
                bottom: SPELL_BAR + below,
            };
            (Vec2::new(w, h), room)
        })
    }

    /// Height of the centre once the camera has come to rest on whoever acts.
    fn rests_at(room: Room, gh: f32, view: f32, ppc: f32, players: &[(f32, bool)]) -> f32 {
        let half = (gh + 2.) * 0.5;
        let range = room.heights(half, view, ppc);
        if half * 2. * ppc <= view {
            room.stand(range, view, ppc, players.iter().copied())
        } else {
            let acts = players.iter().find(|p| p.1).map_or(0., |p| p.0);
            acts.clamp(range.0, range.1)
        }
    }

    /// Nobody on a desktop sees a difference.
    #[test]
    fn without_a_phones_hud_the_arena_is_framed_as_ever() {
        for (gh, view, ppc) in [(288f32, 720f32, 2f32), (576., 720., 2.), (288., 600., 2.)] {
            let half = (gh + 2.) * 0.5;
            let extent = (half - view / (2. * ppc)).max(0.);
            let (lo, hi) = Room::default().heights(half, view, ppc);
            assert_eq!((lo.abs(), hi), (extent, extent));
        }
    }

    /// A player who fell to the floor of the cave stood behind the spell bar. Now the floor lies on the bar, on every
    /// arena and every phone, and a finger there means the cell that is drawn there.
    #[test]
    fn a_phone_shows_the_floor_above_the_spell_bar_and_a_tap_there_hits_it() {
        for (view, room) in phones() {
            for gh in [288u16, 384, 576] {
                let size = (512, gh);
                let feet = gh - 2;
                let y = f32::from(gh) * 0.5 - f32::from(feet) + 8.;
                let center = Vec2::new(0., rests_at(room, f32::from(gh), view.y, 1., &[(y, true)]));
                let rig = rig(center, 1., view);
                for row in [feet - 20, feet] {
                    let cell = IVec2::new(256, i32::from(row));
                    let d = cell_to_world(cell.as_vec2() + 0.5, size) - center;
                    let screen = view * 0.5 + Vec2::new(d.x, -d.y);
                    let at = format!("row {row} of {gh} on {view}: {screen}");
                    assert!(screen.y <= view.y - room.bottom, "{at}");
                    assert!(screen.y >= room.top, "{at}");
                    assert_eq!(rig.screen_to_cell(screen, size), Some(cell), "{at}");
                }
            }
        }
    }

    /// The overview in which a player picks the next landing place shows all of it above the bar.
    #[test]
    fn the_respawn_overview_keeps_every_cell_out_of_the_spell_bar() {
        for (view, room) in phones() {
            for size in [(512u16, 288u16), (1024, 576)] {
                let (gw, gh) = (f32::from(size.0), f32::from(size.1));
                let ppc = (view.x / (gw + 2.)).min((view.y - room.bottom) / (gh + 2.));
                let center = Vec2::new(0., rests_at(room, gh, view.y, ppc, &[]));
                let rig = rig(center, ppc, view);
                for cell in [
                    IVec2::ZERO,
                    IVec2::new(size.0 as i32 - 1, size.1 as i32 - 1),
                ] {
                    let d = (cell_to_world(cell.as_vec2() + 0.5, size) - center) * ppc;
                    let screen = view * 0.5 + Vec2::new(d.x, -d.y);
                    let at = format!("{cell} of {size:?} on {view}: {screen}");
                    assert!(screen.y >= 0. && screen.y <= view.y - room.bottom, "{at}");
                    assert_eq!(rig.screen_to_cell(screen, size), Some(cell), "{at}");
                }
            }
        }
    }

    /// Lifting the arena must not push whoever stands on the highest ledge behind the turn display. Every ready-made
    /// arena, its highest and its lowest place to stand, whoever of the two acts.
    #[test]
    fn nobody_on_the_highest_ledge_is_behind_a_phones_turn_display() {
        let cat = crate::play::real_catalog();
        let mut table = Vec::new();
        for (name, doc) in &cat.arenas {
            let stands = |y: &u16| {
                (16..doc.w - 16).step_by(4).any(|x| {
                    doc.has_clear_headroom(x, *y) && doc.has_safe_footing(x, *y, &cat.tables)
                })
            };
            let Some(top) = (0..doc.h - 1).find(stands) else {
                continue;
            };
            let floor = (0..doc.h - 1).rev().find(stands).unwrap();
            let gh = f32::from(doc.h);
            let middle = |feet: u16| gh * 0.5 - f32::from(feet) + 6.;
            let mut hidden = 0f32;
            for (view, room) in phones() {
                let ppc = (view.x / (f32::from(doc.w) + 2.))
                    .min(view.y / (gh + 2.))
                    .round()
                    .max(1.);
                for up in [true, false] {
                    let players = [(middle(top), up), (middle(floor), !up)];
                    let centre = rests_at(room, gh, view.y, ppc, &players);
                    let on_screen = |y: f32| view.y * 0.5 - (y - centre) * ppc;
                    let at = format!("{name} on {view}, the upper one acts: {up}");
                    if up {
                        let hat = on_screen(middle(top) + HEAD);
                        assert!(hat >= room.top - 1., "{at}: hat at {hat}");
                    } else {
                        let feet = on_screen(middle(floor) - FEET);
                        assert!(feet <= view.y - room.bottom + 1., "{at}: feet at {feet}");
                        // How far the one who waits up there is covered meanwhile.
                        hidden = hidden.max(room.top - on_screen(middle(top) + HEAD));
                    }
                }
            }
            table.push((top, name.clone(), floor, doc.h, hidden));
        }
        table.sort_by_key(|row| row.0);
        for (top, name, floor, h, hidden) in &table {
            println!(
                "{name}: highest {top}, lowest {floor} of {h}; waiting up there, at most {hidden:.0} px covered"
            );
        }
        assert!(table.len() >= 10, "{table:?}");
    }

    fn rig(center: Vec2, ppc: f32, view: Vec2) -> CameraRig {
        CameraRig {
            center,
            vel: Vec2::ZERO,
            zoom: 1.0,
            follow: true,
            last_active: None,
            last_phase: None,
            ppc,
            view,
            target_size: UVec2::ZERO,
            picking: false,
            rest: None,
        }
    }

    #[test]
    fn a_watcher_can_only_leave_follow_if_the_picture_changes() {
        let actor = Vec2::new(-220., 34.);
        let swipe = Vec2::new(60., -30.);
        let big = (Vec2::splat(-250.), Vec2::splat(250.));
        assert!(same_view(swipe, actor, (Vec2::ZERO, Vec2::ZERO), 1.));
        let wide = (Vec2::new(-80., 0.), Vec2::new(80., 0.));
        assert!(same_view(Vec2::new(-100., -42.), actor, wide, 2.));
        assert!(!same_view(swipe, actor, wide, 2.));
        assert!(same_view(actor + Vec2::splat(0.1), actor, big, 2.));
        assert!(!same_view(actor + Vec2::Y, actor, big, 2.));
    }

    #[test]
    fn a_turn_at_the_same_corner_does_not_take_back_a_free_camera() {
        let extent = Vec2::new(91., 94.);
        let mut camera = rig(-extent, 1., Vec2::new(844., 390.));
        camera.follow = false;
        camera.update_watcher_follow(false, Vec2::splat(240.), (-extent, extent));
        assert!(!camera.follow);
        for target in [Vec2::splat(-240.), Vec2::splat(240.)] {
            camera.update_watcher_follow(true, target, (-extent, extent));
            assert!(!camera.follow);
            assert_eq!(camera.center, -extent);
        }
        camera.update_watcher_follow(true, Vec2::splat(240.), (Vec2::ZERO, Vec2::ZERO));
        assert!(camera.follow);
    }

    #[test]
    fn pinch_scales_zoom_clamped_and_pans_center() {
        let mut r = rig(Vec2::ZERO, 2.0, Vec2::new(844.0, 390.0));
        apply_pinch_to_rig(
            &mut r,
            crate::pointer::PinchDelta {
                zoom_ratio: 1.5,
                pan_px: Vec2::new(20.0, -10.0),
                active: true,
            },
        );
        assert!(!r.follow);
        assert!((r.zoom - 1.5).abs() < 1e-4);
        // Dragging fingers right (+20 px) moves camera center left (-10 cells); up (-10 px) moves center down (-5 cells).
        assert_eq!(r.center, Vec2::new(-10.0, -5.0));

        // Zoom clamps at 3.0 max and 1.0 min.
        apply_pinch_to_rig(
            &mut r,
            crate::pointer::PinchDelta {
                zoom_ratio: 5.0,
                pan_px: Vec2::ZERO,
                active: true,
            },
        );
        assert_eq!(r.zoom, 3.0);
        apply_pinch_to_rig(
            &mut r,
            crate::pointer::PinchDelta {
                zoom_ratio: 0.1,
                pan_px: Vec2::ZERO,
                active: true,
            },
        );
        assert_eq!(r.zoom, 1.0);
    }

    #[test]
    fn screen_maps_through_the_rig() {
        let r = rig(Vec2::new(10.0, 5.0), 2.0, Vec2::new(1000.0, 500.0));
        assert_eq!(
            r.screen_to_world(Vec2::new(500.0, 250.0)),
            Vec2::new(10.0, 5.0)
        );
        // 20 px right and 20 px down on screen = 10 cells right, 10 cells down in the world.
        assert_eq!(
            r.screen_to_world(Vec2::new(520.0, 270.0)),
            Vec2::new(20.0, -5.0)
        );
        // Centre of a 512×288 arena at the screen centre → cell (266, 139); off-arena → None.
        let size = (512, 288);
        assert_eq!(
            r.screen_to_cell(Vec2::new(500.0, 250.0), size),
            Some(IVec2::new(266, 139))
        );
        assert_eq!(
            r.screen_to_cell(Vec2::new(0.0, 0.0), size),
            Some(IVec2::new(16, 14))
        );
        assert_eq!(r.screen_to_cell(Vec2::new(-100.0, 0.0), size), None);
    }

    #[test]
    fn camera_kick_lunges_and_springs_back_to_zero() {
        let mut kick = CameraKick::default();
        kick.impulse(Vec2::new(1.0, 0.0), 8.0, 1.0, false);
        assert!(kick.offset.x > 2.0, "expected immediate directional lunge");
        let peak = kick.offset.x;
        // Advance ~0.6 s in 60 Hz steps; spring should return cleanly to zero.
        for _ in 0..40 {
            kick.step(1.0 / 60.0, 1.0);
        }
        assert!(
            kick.offset.length() < 0.15,
            "expected kick to settle near zero, got {:?}",
            kick.offset
        );
        // Zero shake disables kick completely even if previously displaced.
        kick.impulse(Vec2::new(0.0, 1.0), 10.0, 0.0, false);
        assert_eq!(kick.offset, Vec2::ZERO);
        // Reduced flash clamps peak kick well below normal.
        let mut reduced = CameraKick::default();
        reduced.impulse(Vec2::new(1.0, 0.0), 8.0, 1.0, true);
        assert!(reduced.offset.x < peak * 0.5);
    }
}
