//! Floating left-thumb virtual analog joystick overlay for `CompactTouch` (Mob-Joystick).
//!
//! Renders as a lightweight persistent `bevy_ui` overlay at `GlobalZIndex(9)` (above the 2D
//! arena and cleanly below `UiRoot`'s `GlobalZIndex(10)` HUD/modals/toasts) so thumb drags
//! update at 60 fps in place with zero `UiRoot` tree rebuilds, zero camera-shake jitter, exact
//! 1:1 CSS pixel alignment at `UiScale(1.0)`, and zero interference with `UI-8` hit-testing.

use bevy::asset::RenderAssetUsages;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use ui::{LayoutMode, TouchControlMode};

use crate::pointer::{JOYSTICK_NUB_RADIUS_PX, JOYSTICK_RADIUS_PX, Pointer, joystick_rest_center};

use super::core;
use super::theme::Theme;

/// Outer ring texture dimension in CSS px (radius 46 px + 6 px margin for ink rim & glow).
const RING_TEX_PX: usize = 104;
const RING_HALF_PX: f32 = RING_TEX_PX as f32 * 0.5;
/// Inner thumb nub texture dimension in CSS px (radius 18 px + 2 px ink rim).
const NUB_TEX_PX: usize = 40;
const NUB_HALF_PX: f32 = NUB_TEX_PX as f32 * 0.5;

/// Exponential snap-back rate (1/s) when returning to the resting ring after release.
const RETURN_SNAP_RATE: f32 = 18.0;

/// The ring, for what is drawn in the arena and must stay readable beside it.
#[derive(Component)]
pub(crate) struct Ring;

#[derive(Resource)]
pub struct JoystickOverlay {
    pub(super) root: Entity,
    ring_group: Entity,
    ring_base: Entity,
    arc_hover: Entity,
    arc_left: Entity,
    arc_right: Entity,
    nub_group: Entity,
    nub_base: Entity,
    nub_glow: Entity,
    display_anchor: Option<Vec2>,
    display_nub: Option<Vec2>,
}

fn rgba_image(dim: usize, px: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d {
            width: dim as u32,
            height: dim as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        px,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.sampler = ImageSampler::nearest();
    img
}

/// Checks if `(dx, dy)` (origin at ring center, y down) lies inside a crisp pixel-art chevron.
fn in_up_chevron(dx: f32, dy: f32) -> bool {
    // Tip at (0, -40), base at y = -34, half-width grows with distance from tip.
    let rel_y = dy - (-40.0);
    if !(0.0..=6.5).contains(&rel_y) {
        return false;
    }
    let ax = dx.abs();
    ax <= rel_y + 1.0 && ax >= (rel_y - 2.2).max(0.0)
}

fn in_left_chevron(dx: f32, dy: f32) -> bool {
    let rel_x = -dx - 34.0;
    if !(0.0..=5.5).contains(&rel_x) {
        return false;
    }
    let ay = dy.abs();
    let dist_from_tip = 5.5 - rel_x;
    ay <= dist_from_tip + 0.8 && ay >= (dist_from_tip - 2.0).max(0.0)
}

fn in_right_chevron(dx: f32, dy: f32) -> bool {
    let rel_x = dx - 34.0;
    if !(0.0..=5.5).contains(&rel_x) {
        return false;
    }
    let ay = dy.abs();
    let dist_from_tip = 5.5 - rel_x;
    ay <= dist_from_tip + 0.8 && ay >= (dist_from_tip - 2.0).max(0.0)
}

/// Runic Artifice outer ring (`104×104`): translucent obsidian disc, crisp salvaged-bronze ring
/// with 1 px ink rim, subtle inner deadzone compass ring, and etched Left/Right/Up-Hover chevrons.
fn ring_base_image() -> Image {
    let center = (RING_TEX_PX as f32 - 1.0) * 0.5;
    let r = JOYSTICK_RADIUS_PX;
    let obsidian_fill = [10u8, 12, 16, 118];
    let ink = [10u8, 12, 16, 235];
    let bronze = [196u8, 154, 84, 245];
    let bronze_hi = [242u8, 208, 134, 245];
    let deadzone_dot = [149u8, 166, 179, 95];
    let chevron_col = [237u8, 229, 210, 215];
    let clear = [0u8, 0, 0, 0];

    let mut px = Vec::with_capacity(RING_TEX_PX * RING_TEX_PX * 4);
    for y in 0..RING_TEX_PX {
        for x in 0..RING_TEX_PX {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let d = (dx * dx + dy * dy).sqrt();
            let c = if (d - r).abs() <= 1.15 {
                // Carved metallic top-left highlight on outer bronze rim.
                if dy < -12.0 { bronze_hi } else { bronze }
            } else if (d - r).abs() <= 2.2 {
                ink
            } else if d < r - 2.2 {
                if in_up_chevron(dx, dy) || in_left_chevron(dx, dy) || in_right_chevron(dx, dy) {
                    chevron_col
                } else if (d - (r * 0.22)).abs() <= 0.65 && ((x + y) % 3 == 0) {
                    deadzone_dot
                } else {
                    obsidian_fill
                }
            } else {
                clear
            };
            px.extend_from_slice(&c);
        }
    }
    rgba_image(RING_TEX_PX, px)
}

#[derive(Clone, Copy)]
enum ArcSector {
    Hover,
    Left,
    Right,
}

/// Pure white glowing directional/hover arc + chevron texture, tinted at draw time.
fn directional_arc_image(sector: ArcSector) -> Image {
    let center = (RING_TEX_PX as f32 - 1.0) * 0.5;
    let r = JOYSTICK_RADIUS_PX;
    let mut px = Vec::with_capacity(RING_TEX_PX * RING_TEX_PX * 4);
    for y in 0..RING_TEX_PX {
        for x in 0..RING_TEX_PX {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let d = (dx * dx + dy * dy).sqrt();
            let deg = dy.atan2(dx).to_degrees(); // 0 = right, -90 = up, +-180 = left
            let in_angle = match sector {
                ArcSector::Hover => (-138.0..=-42.0).contains(&deg),
                ArcSector::Left => deg <= -140.0 || deg >= 140.0,
                ArcSector::Right => (-40.0..=40.0).contains(&deg),
            };
            let in_chev = match sector {
                ArcSector::Hover => in_up_chevron(dx, dy),
                ArcSector::Left => in_left_chevron(dx, dy),
                ArcSector::Right => in_right_chevron(dx, dy),
            };
            let alpha = if in_chev {
                255u8
            } else if in_angle && (d - r).abs() <= 2.3 {
                245u8
            } else if in_angle && d >= r - 6.0 && d <= r + 4.2 {
                let falloff = (1.0 - ((d - r).abs() - 2.3).max(0.0) / 3.8).clamp(0.0, 1.0);
                (falloff * 135.0) as u8
            } else {
                0u8
            };
            if alpha > 0 {
                px.extend_from_slice(&[255, 255, 255, alpha]);
            } else {
                px.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    rgba_image(RING_TEX_PX, px)
}

/// Carved Runic Artifice inner thumb nub (`40×40`): obsidian rim, salvaged-bronze bevel,
/// dark carved slate medallion, and crisp parchment center diamond.
fn nub_base_image() -> Image {
    let center = (NUB_TEX_PX as f32 - 1.0) * 0.5;
    let r = JOYSTICK_NUB_RADIUS_PX;
    let ink = [10u8, 12, 16, 245];
    let bronze = [196u8, 154, 84, 255];
    let bronze_hi = [242u8, 208, 134, 255];
    let slate = [28u8, 35, 44, 242];
    let groove = [16u8, 20, 26, 242];
    let rune_core = [237u8, 229, 210, 245];
    let clear = [0u8, 0, 0, 0];

    let mut px = Vec::with_capacity(NUB_TEX_PX * NUB_TEX_PX * 4);
    for y in 0..NUB_TEX_PX {
        for x in 0..NUB_TEX_PX {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let d = (dx * dx + dy * dy).sqrt();
            let manhattan = dx.abs() + dy.abs();
            let c = if d > r + 1.0 {
                clear
            } else if d > r - 0.5 {
                ink
            } else if d > r - 2.6 {
                if dx + dy < -2.0 { bronze_hi } else { bronze }
            } else if (d - (r - 5.8)).abs() <= 0.65 {
                groove
            } else if manhattan <= 3.2 {
                rune_core
            } else {
                slate
            };
            px.extend_from_slice(&c);
        }
    }
    rgba_image(NUB_TEX_PX, px)
}

/// Pure white active glow overlay for the thumb nub rim & central rune diamond.
fn nub_glow_image() -> Image {
    let center = (NUB_TEX_PX as f32 - 1.0) * 0.5;
    let r = JOYSTICK_NUB_RADIUS_PX;
    let mut px = Vec::with_capacity(NUB_TEX_PX * NUB_TEX_PX * 4);
    for y in 0..NUB_TEX_PX {
        for x in 0..NUB_TEX_PX {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let d = (dx * dx + dy * dy).sqrt();
            let manhattan = dx.abs() + dy.abs();
            let alpha = if manhattan <= 3.6 {
                255u8
            } else if (d - (r - 1.5)).abs() <= 1.35 {
                220u8
            } else {
                0u8
            };
            if alpha > 0 {
                px.extend_from_slice(&[255, 255, 255, alpha]);
            } else {
                px.extend_from_slice(&[0, 0, 0, 0]);
            }
        }
    }
    rgba_image(NUB_TEX_PX, px)
}

/// Spawns the persistent hidden joystick overlay entities once at startup.
pub fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let ring_base_img = images.add(ring_base_image());
    let arc_hover_img = images.add(directional_arc_image(ArcSector::Hover));
    let arc_left_img = images.add(directional_arc_image(ArcSector::Left));
    let arc_right_img = images.add(directional_arc_image(ArcSector::Right));
    let nub_base_img = images.add(nub_base_image());
    let nub_glow_img = images.add(nub_glow_image());

    let root = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                width: Val::Percent(100.0),
                height: Val::Percent(100.0),
                ..default()
            },
            GlobalZIndex(9),
            Visibility::Hidden,
        ))
        .id();

    let ring_group = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(RING_TEX_PX as f32),
                height: Val::Px(RING_TEX_PX as f32),
                ..default()
            },
            Visibility::Inherited,
            Ring,
            ChildOf(root),
        ))
        .id();

    let full_child = || Node {
        position_type: PositionType::Absolute,
        left: Val::Px(0.0),
        top: Val::Px(0.0),
        width: Val::Percent(100.0),
        height: Val::Percent(100.0),
        ..default()
    };

    let ring_base = commands
        .spawn((
            full_child(),
            ImageNode::new(ring_base_img),
            Visibility::Inherited,
            ChildOf(ring_group),
        ))
        .id();
    let arc_hover = commands
        .spawn((
            full_child(),
            ImageNode::new(arc_hover_img),
            Visibility::Hidden,
            ChildOf(ring_group),
        ))
        .id();
    let arc_left = commands
        .spawn((
            full_child(),
            ImageNode::new(arc_left_img),
            Visibility::Hidden,
            ChildOf(ring_group),
        ))
        .id();
    let arc_right = commands
        .spawn((
            full_child(),
            ImageNode::new(arc_right_img),
            Visibility::Hidden,
            ChildOf(ring_group),
        ))
        .id();

    let nub_group = commands
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(0.0),
                top: Val::Px(0.0),
                width: Val::Px(NUB_TEX_PX as f32),
                height: Val::Px(NUB_TEX_PX as f32),
                ..default()
            },
            Visibility::Inherited,
            ChildOf(root),
        ))
        .id();

    let nub_base = commands
        .spawn((
            full_child(),
            ImageNode::new(nub_base_img),
            Visibility::Inherited,
            ChildOf(nub_group),
        ))
        .id();
    let nub_glow = commands
        .spawn((
            full_child(),
            ImageNode::new(nub_glow_img),
            Visibility::Hidden,
            ChildOf(nub_group),
        ))
        .id();

    commands.insert_resource(JoystickOverlay {
        root,
        ring_group,
        ring_base,
        arc_hover,
        arc_left,
        arc_right,
        nub_group,
        nub_base,
        nub_glow,
        display_anchor: None,
        display_nub: None,
    });
}

/// Updates the floating joystick overlay position, opacity, and directional/hover arc feedback
/// every frame without respawning any UI nodes.
#[allow(clippy::too_many_arguments)]
pub fn update(
    window: Single<&Window, With<PrimaryWindow>>,
    time: Res<Time<Real>>,
    theme: Res<Theme>,
    pointer: Res<Pointer>,
    mut overlay: ResMut<JoystickOverlay>,
    mut nodes: Query<&mut Node>,
    mut images: Query<&mut ImageNode>,
    mut vis_q: Query<&mut Visibility>,
) {
    let viewport = Vec2::new(window.width(), window.height());
    let (visible, can_move, safe_area, local_seat) = core::with(|c| {
        let m = &c.shell.model;
        let lab = m.screen() == ui::model::Screen::Title && c.hub.active;
        let show = m.layout() == LayoutMode::CompactTouch
            && m.modals().is_empty()
            && ((lab && pointer.joystick.is_some())
                || (m.touch_controls() == TouchControlMode::Joystick
                    && matches!(m.screen(), ui::model::Screen::Match { .. })
                    && !m.watching()
                    // A Live Trial player who is down has nothing to move; the arena under
                    // the ring takes respawn-pick taps.
                    && !m.touch_pick_through()));
        (show, lab || m.can_move(), c.safe_area, m.hud_seat())
    });

    if !visible {
        if let Ok(mut v) = vis_q.get_mut(overlay.root) {
            *v = Visibility::Hidden;
        }
        overlay.display_anchor = None;
        overlay.display_nub = None;
        return;
    }

    if let Ok(mut v) = vis_q.get_mut(overlay.root) {
        *v = Visibility::Inherited;
    }

    let local_color = local_seat.map_or(theme.cyan, |seat| theme.player_color(usize::from(seat.0)));
    let rest = joystick_rest_center(viewport, safe_area);
    let dt = time.delta_secs().min(0.05);

    let (anchor, nub, ring_alpha, nub_alpha, active_bits, is_active) =
        if let Some(stick) = pointer.joystick {
            overlay.display_anchor = Some(stick.anchor);
            overlay.display_nub = Some(stick.nub);
            (stick.anchor, stick.nub, 0.94, 0.98, stick.buttons, true)
        } else {
            let k = 1.0 - (-RETURN_SNAP_RATE * dt).exp();
            let cur_a = overlay.display_anchor.unwrap_or(rest);
            let cur_n = overlay.display_nub.unwrap_or(rest);
            let next_a = if cur_a.distance_squared(rest) < 0.25 {
                rest
            } else {
                cur_a.lerp(rest, k)
            };
            let next_n = if cur_n.distance_squared(rest) < 0.25 {
                rest
            } else {
                cur_n.lerp(rest, k)
            };
            overlay.display_anchor = Some(next_a);
            overlay.display_nub = Some(next_n);
            let (ra, na) = if can_move { (0.44, 0.48) } else { (0.18, 0.20) };
            (next_a, next_n, ra, na, 0u8, false)
        };

    if let Ok(mut n) = nodes.get_mut(overlay.ring_group) {
        n.left = Val::Px((anchor.x - RING_HALF_PX).round());
        n.top = Val::Px((anchor.y - RING_HALF_PX).round());
    }
    if let Ok(mut n) = nodes.get_mut(overlay.nub_group) {
        n.left = Val::Px((nub.x - NUB_HALF_PX).round());
        n.top = Val::Px((nub.y - NUB_HALF_PX).round());
    }
    if let Ok(mut img) = images.get_mut(overlay.ring_base) {
        img.color = Color::WHITE.with_alpha(ring_alpha);
    }
    if let Ok(mut img) = images.get_mut(overlay.nub_base) {
        img.color = Color::WHITE.with_alpha(nub_alpha);
    }

    let hover_on = active_bits & sim::buttons::HOVER != 0;
    let left_on = active_bits & sim::buttons::LEFT != 0;
    let right_on = active_bits & sim::buttons::RIGHT != 0;

    let hover_tint = theme.amber.mix(&theme.brass_bright, 0.30).with_alpha(0.95);
    let move_tint = local_color.with_alpha(0.92);

    let set_arc = |e: Entity,
                   on: bool,
                   color: Color,
                   vis_q: &mut Query<&mut Visibility>,
                   images: &mut Query<&mut ImageNode>| {
        if let Ok(mut v) = vis_q.get_mut(e) {
            *v = if on {
                Visibility::Inherited
            } else {
                Visibility::Hidden
            };
        }
        if on && let Ok(mut img) = images.get_mut(e) {
            img.color = color;
        }
    };

    set_arc(
        overlay.arc_hover,
        hover_on,
        hover_tint,
        &mut vis_q,
        &mut images,
    );
    set_arc(
        overlay.arc_left,
        left_on,
        move_tint,
        &mut vis_q,
        &mut images,
    );
    set_arc(
        overlay.arc_right,
        right_on,
        move_tint,
        &mut vis_q,
        &mut images,
    );

    if let Ok(mut v) = vis_q.get_mut(overlay.nub_glow) {
        *v = if is_active {
            Visibility::Inherited
        } else {
            Visibility::Hidden
        };
    }
    if is_active && let Ok(mut img) = images.get_mut(overlay.nub_glow) {
        img.color = if hover_on && (left_on || right_on) {
            local_color.mix(&theme.amber, 0.5).with_alpha(0.95)
        } else if hover_on {
            hover_tint
        } else if left_on || right_on {
            move_tint
        } else {
            theme.brass_bright.with_alpha(0.45)
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_joystick_textures_have_expected_dimensions_and_pixels() {
        let ring = ring_base_image();
        let ring_bytes = ring.data.as_ref().expect("ring bytes");
        assert_eq!(ring_bytes.len(), RING_TEX_PX * RING_TEX_PX * 4);
        assert!(ring_bytes.chunks_exact(4).any(|p| p[3] > 200));

        for sector in [ArcSector::Hover, ArcSector::Left, ArcSector::Right] {
            let arc = directional_arc_image(sector);
            let bytes = arc.data.as_ref().expect("arc bytes");
            assert_eq!(bytes.len(), RING_TEX_PX * RING_TEX_PX * 4);
            let lit = bytes.chunks_exact(4).filter(|p| p[3] > 200).count();
            assert!(
                lit > 100,
                "expected visible directional arc pixels, got {lit}"
            );
        }

        let nub = nub_base_image();
        let nub_bytes = nub.data.as_ref().expect("nub bytes");
        assert_eq!(nub_bytes.len(), NUB_TEX_PX * NUB_TEX_PX * 4);
        assert!(nub_bytes.chunks_exact(4).any(|p| p[3] > 200));

        let glow = nub_glow_image();
        let glow_bytes = glow.data.as_ref().expect("glow bytes");
        assert_eq!(glow_bytes.len(), NUB_TEX_PX * NUB_TEX_PX * 4);
        assert!(glow_bytes.chunks_exact(4).any(|p| p[3] > 200));
    }
}
