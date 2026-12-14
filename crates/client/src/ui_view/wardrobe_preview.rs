//! The assembled-Artificer preview in the Pixel Wardrobe (`canvas.wardrobe.preview`, UA §3.7
//! "Live animated preview"): hat, robe and Focus together on a small arena backdrop, redrawn as
//! you paint, shown enlarged and at match scale, looping idle → idle → cast. Tap it to turn.
//!
//! The pose geometry (which layer goes where, frame by frame) is the pure
//! [`ui::docs::SkinDoc::preview_frame`]; this module only colours it and draws the backdrop.

use bevy::ecs::system::EntityCommands;
use bevy::prelude::*;
use ui::docs::{
    PREVIEW_GROUND, PREVIEW_H, PREVIEW_SPARK_CORE, PREVIEW_SPARK_GLOW, PREVIEW_W, PreviewFrame,
    SkinDoc,
};
use ui::{LayoutMode, QaId, UiModel, UiNode, UiSnapshot};

use super::canvas::CanvasImages;
use super::theme::Theme;
use super::view::{BuildCtx, Hit, Layer, QaTag};

/// Loop timing (seconds): two breaths, then a cast; idle frames match the match sprite's 0.55 s.
const IDLE_S: f32 = 0.55;
const CAST_S: f32 = 0.30;
const LOOP_S: f32 = IDLE_S * 4.0 + CAST_S;

/// What the preview frames currently show.
type Key = (SkinDoc, bool, u8);

/// One image per [`PreviewFrame`], updated in place as the skin changes.
#[derive(Default)]
pub struct PreviewImages {
    frames: [Option<Handle<Image>>; 3],
    key: Option<Key>,
}

impl PreviewImages {
    pub fn frame(&self, i: usize) -> Option<Handle<Image>> {
        self.frames.get(i).cloned().flatten()
    }

    /// Redraws the frames when the skin, facing or backdrop changed. Returns `true` when a handle
    /// was created (the tree must be rebuilt to show it).
    pub fn update(
        &mut self,
        model: &UiModel,
        snap: &UiSnapshot,
        theme: &Theme,
        images: &mut Assets<Image>,
    ) -> bool {
        let Some(node) = snap.nodes.get(&ui::ids::CANVAS_WARDROBE_PREVIEW.id()) else {
            return false;
        };
        let facing_left = node.value.as_deref() == Some("facing left");
        let bg = match snap
            .nodes
            .get(&ui::ids::TOGGLE_WARDROBE_PREVIEW_BG.id())
            .and_then(|n| n.value.as_deref())
        {
            Some("Glowing Lava") => 1,
            Some("Bright Ice") => 2,
            _ => 0,
        };
        let doc = model.skin_doc();
        if self
            .key
            .as_ref()
            .is_some_and(|k| k.1 == facing_left && k.2 == bg && &k.0 == doc)
        {
            return false;
        }
        self.key = Some((doc.clone(), facing_left, bg));
        let backdrop = backdrop(theme, bg, facing_left);
        let mut created = false;
        for (slot, frame) in self.frames.iter_mut().zip(PreviewFrame::ALL) {
            let px = render(theme, &backdrop, doc, frame, facing_left);
            created |=
                super::canvas::put(slot, images, u32::from(PREVIEW_W), u32::from(PREVIEW_H), px);
        }
        created
    }
}

/// Which frame shows `t` seconds into the loop.
fn frame_at(t: f32) -> usize {
    let t = t.rem_euclid(LOOP_S);
    if t >= IDLE_S * 4.0 {
        2
    } else {
        ((t / IDLE_S) as usize) % 2
    }
}

/// Marks a preview image node; [`animate`] swaps its frame.
#[derive(Component)]
pub struct PreviewAnim;

/// Plays the idle/cast loop on every preview image node.
pub fn animate(
    time: Res<Time>,
    canvases: Res<CanvasImages>,
    mut nodes: Query<&mut ImageNode, With<PreviewAnim>>,
) {
    let Some(want) = canvases.preview_frame(frame_at(time.elapsed_secs())) else {
        return;
    };
    for mut img in &mut nodes {
        if img.image != want {
            img.image = want.clone();
        }
    }
}

/// Pixels per arena cell in a match at 1× zoom on this viewport (the camera's integer
/// "whole arena fits" scale for a standard 512×288 arena).
fn match_ppc(viewport: Vec2) -> f32 {
    let fit = (viewport.x / (f32::from(ui::docs::LEVEL_W) + 2.0))
        .min(viewport.y / (f32::from(ui::docs::LEVEL_H) + 2.0));
    fit.round().max(1.0)
}

/// The UI root's `UiScale` for this viewport (mirrors `ui_view::scale_to_window`): node px are
/// design px, CSS px = design px × scale.
pub(super) fn ui_scale(viewport: Vec2, layout: LayoutMode) -> f32 {
    match layout {
        LayoutMode::CompactTouch => 1.0,
        LayoutMode::Desktop => {
            let raw = (viewport / super::DESIGN).min_element().max(0.5);
            (raw * 4.0).floor() / 4.0
        }
    }
}

/// Fits the Wardrobe layer grid (`w×h` cells) inside its column in design px, so tall layers
/// (the 12×14 tombstone) never spill onto the tabs or the preview beside it.
pub(super) fn fit_grid(img: &mut Node, ctx: &BuildCtx, w: f32, h: f32) {
    let s = ui_scale(ctx.viewport, ctx.layout);
    let (vw, vh) = (ctx.viewport.x / s, ctx.viewport.y / s);
    // Region `grid` is 26 % × 72 % of the screen; leave room for the border and caption.
    let (aw, ah) = (vw * 0.26 - 8.0, vh * 0.72 - 40.0);
    let k = (aw / w).min(ah / h).max(1.0);
    img.width = Val::Px((w * k).floor());
    img.height = Val::Px((h * k).floor());
}

/// The preview widget: the big tappable portrait, then the match-scale copy with its caption.
pub fn spawn<'a>(
    p: &'a mut ChildSpawnerCommands,
    ctx: &BuildCtx,
    id: &QaId,
    n: &UiNode,
    live: Option<Layer>,
) -> EntityCommands<'a> {
    let t = ctx.theme;
    let compact = ctx.layout == LayoutMode::CompactTouch;
    let vp = ctx.viewport;
    let s = ui_scale(vp, ctx.layout);
    // Whole CSS pixels per preview pixel, so the art stays crisp; sized in design px (the
    // desktop column is at least 250 design px wide at any window size).
    let big = if compact {
        4.0
    } else {
        (7.0 * s).floor().max(1.0) / s
    };
    let (w, h) = (f32::from(PREVIEW_W), f32::from(PREVIEW_H));
    let image = ctx.canvases.handle(id);
    let mut outer = p.spawn(Node {
        flex_direction: FlexDirection::Column,
        align_items: AlignItems::Center,
        row_gap: Val::Px(if compact { 4.0 } else { 8.0 }),
        flex_shrink: 0.0,
        ..default()
    });
    let tag = id.clone();
    let enabled = n.enabled;
    let label = n.label.clone();
    outer.with_children(|c| {
        if !compact {
            c.spawn((
                Text::new(label),
                t.header_font_px(18.0),
                TextColor(t.brass_bright),
            ));
        }
        // The big portrait: brass frame, the image itself carries the QA tag and the tap.
        let mut e = c.spawn((
            Node {
                width: Val::Px(w * big),
                height: Val::Px(h * big),
                border: UiRect::all(Val::Px(2.0)),
                box_sizing: BoxSizing::ContentBox,
                ..default()
            },
            BorderColor::all(t.brass_bright),
            BackgroundColor(t.void),
            PreviewAnim,
        ));
        if let Some(h) = image.clone() {
            e.insert(ImageNode::new(h));
        }
        if let Some(layer) = live {
            e.insert((QaTag(tag.clone()), layer));
            if enabled {
                e.insert(Hit::Node(tag.clone()));
            }
        }
        // Match scale: the same frame at the arena's pixels-per-cell, beside a caption.
        let ppc = match_ppc(vp) / s;
        c.spawn(Node {
            flex_direction: FlexDirection::Row,
            align_items: AlignItems::Center,
            column_gap: Val::Px(8.0),
            ..default()
        })
        .with_children(|row| {
            let mut small = row.spawn((
                Node {
                    width: Val::Px(w * ppc),
                    height: Val::Px(h * ppc),
                    border: UiRect::all(Val::Px(1.0)),
                    box_sizing: BoxSizing::ContentBox,
                    ..default()
                },
                BorderColor::all(t.ink_border),
                BackgroundColor(t.void),
                PreviewAnim,
            ));
            if let Some(h) = image {
                small.insert(ImageNode::new(h));
            }
            row.spawn((
                Text::new(if compact {
                    "In a match\nTap to turn"
                } else {
                    "In a match\nClick to turn"
                }),
                t.body_font_px(12.0),
                TextColor(t.ash),
            ));
        });
        if !compact {
            c.spawn((
                Node {
                    max_width: Val::Px(220.0),
                    ..default()
                },
                Text::new("Joining a room shares saved art with its players and their replays."),
                TextLayout::justify(Justify::Center),
                t.body_font_px(13.0),
                TextColor(t.parchment),
            ));
        }
    });
    outer
}

fn rgba(c: Color) -> [u8; 4] {
    c.to_srgba().to_u8_array()
}

fn mix(a: [u8; 4], b: [u8; 4], k: f32) -> [u8; 4] {
    let k = k.clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * k).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), 255]
}

/// Cheap per-cell noise in `0..4` (fixed, so the ground never shimmers).
fn grain(x: u16, y: u16) -> u32 {
    let h = (u32::from(x) * 73_856_093) ^ (u32::from(y) * 19_349_663);
    (h ^ (h >> 13)) % 4
}

/// The arena slice behind the Artificer: sky, a rune footlight, and the ground strip, picked by
/// `toggle.wardrobe.preview_bg` (0 Dark Slate cavern, 1 Glowing Lava, 2 Bright Ice).
fn backdrop(theme: &Theme, bg: u8, facing_left: bool) -> Vec<[u8; 4]> {
    let (sky_top, sky_low, ground, accent) = match bg {
        1 => (
            rgba(theme.void),
            mix(rgba(theme.void), rgba(theme.material("Lava")), 0.45),
            rgba(theme.material("Stone")),
            rgba(theme.material("Lava")),
        ),
        2 => (
            mix(rgba(theme.material("Ice")), rgba(theme.parchment), 0.35),
            mix(rgba(theme.material("Ice")), rgba(theme.slate_bg), 0.25),
            rgba(theme.material("Snow")),
            rgba(theme.material("Ice")),
        ),
        _ => (
            rgba(theme.void),
            rgba(theme.slate_bg),
            rgba(theme.material("Stone")),
            rgba(theme.material("Bedrock")),
        ),
    };
    let glow = rgba(theme.cyan);
    // Footlight centre: under the Artificer (composite x 6..22, so x 14), mirrored when turned.
    let cx = if facing_left { 17.0 } else { 14.0 };
    let cy = f32::from(PREVIEW_GROUND) - 6.0;
    let mut out = Vec::with_capacity(usize::from(PREVIEW_W) * usize::from(PREVIEW_H));
    for y in 0..PREVIEW_H {
        for x in 0..PREVIEW_W {
            let g = grain(x, y);
            let c = if y >= PREVIEW_GROUND {
                let depth = y - PREVIEW_GROUND;
                let base = if depth == 0 {
                    mix(ground, rgba(theme.parchment), 0.18)
                } else {
                    mix(
                        ground,
                        rgba(theme.void),
                        0.12 * f32::from(depth) + 0.06 * g as f32,
                    )
                };
                match bg {
                    // Lava seeps through the ledge's bottom rows.
                    1 if depth >= 2 && g != 0 => mix(accent, rgba(theme.amber), 0.2 * g as f32),
                    _ if depth >= 1 && g == 3 => mix(base, accent, 0.5),
                    _ => base,
                }
            } else {
                let k = f32::from(y) / f32::from(PREVIEW_GROUND);
                let mut c = mix(sky_top, sky_low, k * k);
                let (dx, dy) = ((f32::from(x) - cx) / 13.0, (f32::from(y) - cy) / 10.0);
                let d = (dx * dx + dy * dy).sqrt();
                if d < 1.0 {
                    c = mix(c, glow, 0.22 * (1.0 - d) * (1.0 - d));
                }
                // Faint drifting motes (fixed positions).
                if g == 0 && (u32::from(x) * 7 + u32::from(y) * 11) % 37 == 0 {
                    c = mix(c, if bg == 1 { accent } else { glow }, 0.45);
                }
                c
            };
            out.push(c);
        }
    }
    out
}

/// One frame: the backdrop, a 1 px ink rim around the Artificer (as match sprites have), then
/// the skin pixels and the cast spark.
fn render(
    theme: &Theme,
    backdrop: &[[u8; 4]],
    doc: &SkinDoc,
    frame: PreviewFrame,
    facing_left: bool,
) -> Vec<u8> {
    let (w, h) = (usize::from(PREVIEW_W), usize::from(PREVIEW_H));
    let pal = theme.wardrobe_palette();
    // Validate at rest. While repairing an outfit, keep the target stationary
    // and show the exact area whose opacity counts in a match.
    let repair = !doc.is_valid();
    let fig = doc.preview_frame(
        if repair { PreviewFrame::Idle0 } else { frame },
        facing_left,
    );
    let rim = [0x0B, 0x0D, 0x14, 255];
    let opaque = |v: u8| doc.opaque(v);
    let solid = |x: isize, y: isize| {
        (0..w as isize).contains(&x)
            && (0..h as isize).contains(&y)
            && fig
                .get(y as usize * w + x as usize)
                .is_some_and(|&v| v < PREVIEW_SPARK_GLOW && opaque(v))
    };
    let mut px = Vec::with_capacity(w * h * 4);
    for (i, &v) in fig.iter().enumerate() {
        let (x, y) = ((i % w) as isize, (i / w) as isize);
        let under = backdrop.get(i).copied().unwrap_or([0, 0, 0, 255]);
        let c = match v {
            PREVIEW_SPARK_CORE => rgba(theme.parchment),
            PREVIEW_SPARK_GLOW => mix(under, rgba(theme.cyan), 0.85),
            v if opaque(v) => {
                if v == ui::docs::CUSTOM_COLOUR {
                    let [r, g, b, _] = doc.custom;
                    [r, g, b, 255]
                } else {
                    rgba(pal[usize::from(v - 1) % pal.len()])
                }
            }
            _ if [(-1, 0), (1, 0), (0, -1), (0, 1)]
                .iter()
                .any(|(dx, dy)| solid(x + dx, y + dy)) =>
            {
                rim
            }
            _ => under,
        };
        let c = if repair && core_corner(x, y, facing_left) {
            [255, 208, 89, 255]
        } else {
            c
        };
        px.extend_from_slice(&c);
    }
    px
}

/// Outside corners of the resting 8×12 core. Do not cover the pixels that
/// count or change stored art when the user turns the preview around.
fn core_corner(x: isize, y: isize, facing_left: bool) -> bool {
    let (ox, oy) = ui::docs::PREVIEW_ORIGIN;
    let (sx, sy, width, height) = content::skin::CORE;
    let x = (if facing_left {
        PREVIEW_W as isize - 1 - x
    } else {
        x
    }) as i32
        - ox
        - i32::from(sx);
    let y = y as i32 - oy - i32::from(sy);
    let edge_x = (x + 1).min(i32::from(width) - x);
    let edge_y = (y + 1).min(i32::from(height) - y);
    matches!((edge_x, edge_y), (0, 0..=2) | (1..=2, 0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loop_breathes_twice_then_casts() {
        let at = |t: f32| frame_at(t);
        assert_eq!(at(0.1), 0);
        assert_eq!(at(IDLE_S + 0.1), 1);
        assert_eq!(at(IDLE_S * 2.0 + 0.1), 0);
        assert_eq!(at(IDLE_S * 3.0 + 0.1), 1);
        assert_eq!(at(IDLE_S * 4.0 + 0.1), 2);
        assert_eq!(at(LOOP_S + 0.1), 0);
    }

    #[test]
    fn ui_scale_mirrors_scale_to_window() {
        assert_eq!(ui_scale(Vec2::new(1280.0, 720.0), LayoutMode::Desktop), 1.0);
        assert_eq!(
            ui_scale(Vec2::new(1920.0, 1080.0), LayoutMode::Desktop),
            1.5
        );
        assert_eq!(
            ui_scale(Vec2::new(1024.0, 768.0), LayoutMode::Desktop),
            0.75
        );
        assert_eq!(
            ui_scale(Vec2::new(844.0, 390.0), LayoutMode::CompactTouch),
            1.0
        );
    }

    #[test]
    fn match_scale_follows_the_camera_fit() {
        assert_eq!(match_ppc(Vec2::new(1280.0, 720.0)), 2.0);
        assert_eq!(match_ppc(Vec2::new(1920.0, 1080.0)), 4.0);
        assert_eq!(match_ppc(Vec2::new(844.0, 390.0)), 1.0);
    }

    #[test]
    fn wardrobe_repair_brackets_only_surround_the_real_core() {
        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let mut doc = SkinDoc::preset(2);
        for layer in &mut doc.layers {
            layer.fill(0);
        }
        let backup = doc.clone();
        let bg = vec![[1, 2, 3, 255]; usize::from(PREVIEW_W) * usize::from(PREVIEW_H)];
        for left in [false, true] {
            let frame = render(&theme, &bg, &doc, PreviewFrame::Cast, left);
            assert_eq!(frame, render(&theme, &bg, &doc, PreviewFrame::Idle0, left));
            let mut corners = 0;
            for (i, pixel) in frame.chunks_exact(4).enumerate() {
                let (x, y) = (i % 32, i / 32);
                let x = if left { 31 - x } else { x };
                if pixel == [255, 208, 89, 255] {
                    corners += 1;
                    assert!((9..=18).contains(&x) && (13..=26).contains(&y));
                    assert!(!(10..18).contains(&x) || !(14..26).contains(&y));
                }
            }
            assert_eq!(corners, 20);
        }
        assert_eq!(doc, backup);
        doc.layers[1].fill(ui::docs::CUSTOM_COLOUR);
        doc.custom = [10, 55, 99, 1];
        let fixed = render(&theme, &bg, &doc, PreviewFrame::Idle0, false);
        assert!(!fixed.chunks_exact(4).any(|p| p == [255, 208, 89, 255]));
        assert_eq!(
            fixed
                .chunks_exact(4)
                .filter(|&p| p == [10, 55, 99, 255])
                .count(),
            144
        );
    }

    #[test]
    fn frames_draw_skin_colours_rim_and_spark_over_the_backdrop() {
        let mut fonts = Assets::<Font>::default();
        let mut images = Assets::<Image>::default();
        let theme = Theme::load(&crate::fonts::Fonts::add(&mut fonts), &mut images);
        let mut doc = SkinDoc::preset(1);
        doc.layers[1].iter_mut().for_each(|p| *p = 5);
        let bd = backdrop(&theme, 0, false);
        let at = |px: &[u8], x: usize, y: usize| {
            let o = (y * usize::from(PREVIEW_W) + x) * 4;
            [px[o], px[o + 1], px[o + 2], px[o + 3]]
        };
        let idle = render(&theme, &bd, &doc, PreviewFrame::Idle0, false);
        assert_eq!(
            idle.len(),
            usize::from(PREVIEW_W) * usize::from(PREVIEW_H) * 4
        );
        // Robe pixel (scene 8, 18) is palette colour 5.
        assert_eq!(at(&idle, 8, 18), rgba(theme.wardrobe_palette()[4]));
        // Left of the robe's edge at row 22 is the rim; far corner is backdrop.
        assert_eq!(at(&idle, 7, 22), [0x0B, 0x0D, 0x14, 255]);
        assert_eq!(at(&idle, 0, 0), bd[0]);
        let cast = render(&theme, &bd, &doc, PreviewFrame::Cast, false);
        assert_eq!(at(&cast, 29, 17), rgba(theme.parchment));
    }
}
