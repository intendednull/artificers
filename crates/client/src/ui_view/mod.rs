//! The `bevy_ui` view of the `ui` model (tech §10, track D2).
//!
//! - [`core`]: the `ui` shell (stub services for now), what walkers can see, and the
//!   `window.__brimstroke_ui` bridge's JSON surface.
//! - [`layout`]: per-screen regions and id rules (data); [`view`]: the generic by-role renderer;
//!   [`input`]: pointer and keyboard → `UiAction`; [`canvas`]: editor canvas images;
//!   [`theme`]: `theme.ron` tokens and the OFL fonts.
//!
//! Frame order: `PreUpdate` input (against last frame's measured rects) → `Update` clock, then
//! sync the entity tree to the snapshot → `PostUpdate` (after layout) measure rects into the
//! core for `bounds`, hit-testing and the bridge.

pub mod canvas;
pub mod core;
pub mod input;
pub mod layout;
pub mod theme;
pub mod view;

use std::collections::BTreeMap;

use bevy::camera::ClearColorConfig;
use bevy::input::InputSystems;
use bevy::prelude::*;
use bevy::ui::{ComputedNode, UiGlobalTransform, UiScale, UiSystems};
use bevy::window::PrimaryWindow;
use ui::{QaId, Role, UiAction};

pub use self::core::{SafeAreaInsets, TextInputRect, TextInputRects};

use self::canvas::CanvasImages;
use self::input::HitList;
use self::theme::Theme;
use self::view::{BaseBorder, Bind, BuildCtx, Hit, Layer, QaTag, ScrollClip, UiRoot};

/// Logical design size: the view is laid out for 1280×720 and scaled to the window.
pub const DESIGN: Vec2 = Vec2::new(1280.0, 720.0);

/// Auto-detection rule for `LayoutMode` (mobile spec §1.3, §7.1):
/// `CompactTouch` when `(pointer: coarse) && min(vw, vh) <= 520` OR `vw <= 960 && vh <= 480` CSS px.
pub fn detect_layout(viewport: Vec2, coarse: bool) -> ui::LayoutMode {
    if (coarse && viewport.x.min(viewport.y) <= 520.0)
        || (viewport.x <= 960.0 && viewport.y <= 480.0)
    {
        ui::LayoutMode::CompactTouch
    } else {
        ui::LayoutMode::Desktop
    }
}

fn coarse_pointer() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web_sys::window()
            .and_then(|w| w.match_media("(pointer: coarse)").ok().flatten())
            .is_some_and(|m| m.matches())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

/// Parses `?layout=compact_touch|desktop` from a URL query string (mobile spec §7.1, §7.7).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn parse_layout_query(search: &str) -> Option<ui::LayoutMode> {
    let q = search.strip_prefix('?').unwrap_or(search);
    for pair in q.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k == "layout" {
            return match v {
                "compact_touch" => Some(ui::LayoutMode::CompactTouch),
                "desktop" => Some(ui::LayoutMode::Desktop),
                _ => None,
            };
        }
    }
    None
}

pub struct UiViewPlugin;

impl Plugin for UiViewPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<HitList>()
            .init_resource::<SafeAreaInsets>()
            .init_resource::<TextInputRects>()
            .insert_resource(crate::juice::HudOwnsCallouts)
            .init_resource::<crate::input::InputGate>()
            .init_resource::<CanvasImages>()
            .init_resource::<Synced>()
            .add_systems(Startup, setup)
            .add_systems(PreUpdate, input::pointer_and_keys.after(InputSystems))
            .add_systems(
                Update,
                (scale_to_window, drain_clipboard, clock, sync, audio_out)
                    .chain()
                    .after(crate::play::ForwardInput)
                    .before(crate::game::GameSet::Tick),
            )
            .add_systems(
                PostUpdate,
                (measure, hover_style).chain().after(UiSystems::PostLayout),
            );
    }
}

/// A render layer nothing in the world uses: the UI camera's (UI nodes ignore render layers).
const UI_ONLY_LAYER: usize = 26;

/// What the current tree was built from.
#[derive(Resource, Default)]
struct Synced {
    key: String,
    /// The last modal-free snapshot of the current screen, drawn dimmed behind modals.
    behind: Option<ui::UiSnapshot>,
    /// Real milliseconds not yet ticked.
    carry_ms: f32,
}

fn setup(
    mut commands: Commands,
    fonts: Res<crate::fonts::Fonts>,
    mut images: ResMut<Assets<Image>>,
) {
    commands.insert_resource(Theme::load(&fonts, &mut images));
    // The UI draws over the world camera (C2 owns order 0) without clearing it.
    commands.spawn((
        Camera2d,
        Camera {
            order: 10,
            clear_color: ClearColorConfig::None,
            ..default()
        },
        IsDefaultUiCamera,
        // UI only: as a `Camera2d` it would also draw the world's 2D meshes and sprites at
        // 1:1 (Neon D2 must-fix: a picture-in-picture arena copy at the screen centre).
        bevy::camera::visibility::RenderLayers::layer(UI_ONLY_LAYER),
        // Must match C2's cameras on the same window target (sample counts must agree).
        Msaa::Off,
    ));
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(mode) = web_sys::window()
            .and_then(|w| w.location().search().ok())
            .and_then(|s| parse_layout_query(&s))
        {
            core::with(|c| {
                c.layout_override = Some(mode);
                c.shell.set_layout(mode);
            });
        }
        bridge::install_bridge();
        crate::clipboard::install_listeners();
        // Auto-fill `modal.p2p_join` when opened from a `#p2p=...` or `?p2p=...` invite link
        // (UA §3.4 C, handoff i2b §Phase 2); otherwise auto-rejoin a stored relay seat if present.
        if let Some(invite) = crate::p2p_link::url_p2p_invite() {
            core::with(|c| {
                c.act(UiAction::Click(ui::ids::BTN_TITLE_JOIN_ROOM.id()));
                c.act(UiAction::Click(ui::ids::BTN_JOIN_P2P_JOIN.id()));
                c.act(UiAction::Type {
                    id: ui::ids::INPUT_P2P_INVITE_CODE.id(),
                    text: invite,
                });
            });
        } else if let Some((room, token)) = crate::seat_storage::load() {
            core::with(|c| c.rejoin_stored(&room, token));
        }
    }
    core::with(|c| c.synced = false);
}

/// The match HUD's selected wand (`btn.hud.wand.N` with `selected`), if a match is shown.
pub fn selected_wand() -> Option<u8> {
    core::with(|c| {
        let snap = c.shell.snapshot();
        (0..4u8).find(|&i| {
            ui::ids::BTN_HUD_WAND
                .at(u16::from(i))
                .and_then(|id| snap.nodes.get(&id))
                .is_some_and(|n| n.selected)
        })
    })
}

/// A world click at a cell (C2's released charge in a local match): the model validates it and
/// sends the cast.
pub fn world_click(x: i32, y: i32) {
    core::with(|c| {
        c.act(UiAction::Canvas {
            id: ui::ids::CANVAS_HUD_WORLD.id(),
            op: ui::CanvasOp::ClickAt { x, y },
        })
    });
}

/// Syncs `LayoutMode` (override or auto-detect), `UiScale`, `SafeAreaInsets`, and cancel-cast.
/// Desktop uses quarter-step scaling from 1280×720; `CompactTouch` uses `UiScale(1.0)` against
/// the real viewport CSS px (mobile spec §1.3, §7.1).
fn scale_to_window(
    window: Single<&Window, With<PrimaryWindow>>,
    mut scale: ResMut<UiScale>,
    mut safe_area: ResMut<SafeAreaInsets>,
    mut local_input: Option<ResMut<crate::input::LocalInput>>,
) {
    let size = Vec2::new(window.width(), window.height());
    let coarse = coarse_pointer();
    let layout = core::with(|c| {
        if safe_area.is_changed() {
            c.safe_area = safe_area.clamped();
        } else if *safe_area != c.safe_area {
            *safe_area = c.safe_area;
        }
        if c.cancel_cast_pending {
            c.cancel_cast_pending = false;
            if let Some(local) = local_input.as_deref_mut() {
                local.charging = None;
                local.buttons &= !sim::buttons::CHARGE;
            }
        }
        let want = c
            .layout_override
            .unwrap_or_else(|| detect_layout(size, coarse));
        if c.shell.model.layout() != want {
            c.shell.set_layout(want);
            c.synced = false;
        }
        want
    });
    let s = match layout {
        ui::LayoutMode::CompactTouch => 1.0,
        ui::LayoutMode::Desktop => {
            let raw = (size / DESIGN).min_element().max(0.5);
            // Quarter steps keep the pixel fonts crisp.
            (raw * 4.0).floor() / 4.0
        }
    };
    if (scale.0 - s).abs() > f32::EPSILON {
        scale.0 = s;
    }
}

/// Delivers asynchronous browser clipboard results before layout sync (runs even under manual clock).
fn drain_clipboard(_main: bevy::ecs::system::NonSendMarker) {
    let replies = crate::clipboard::drain_replies();
    if !replies.is_empty() {
        core::with(|c| c.apply_clipboard_replies(replies));
    }
}

/// Real time drives the model unless a walker took the clock (`cmd({manual_clock: true})`).
fn clock(
    time: Res<Time>,
    mut synced: ResMut<Synced>,
    // Ticking reaches the local match in `crate::play`'s thread-local.
    _main: bevy::ecs::system::NonSendMarker,
) {
    let dt = time.delta_secs() * 1000.0;
    core::with(|c| {
        if c.manual_clock {
            synced.carry_ms = 0.0;
            return;
        }
        let total = (synced.carry_ms + dt).min(100.0);
        let whole = total.floor();
        synced.carry_ms = total - whole;
        if whole >= 1.0 {
            c.tick(whole as u32);
        }
    });
}

#[allow(clippy::too_many_arguments)]
fn sync(
    mut commands: Commands,
    window: Single<&Window, With<PrimaryWindow>>,
    theme: Res<Theme>,
    mut synced: ResMut<Synced>,
    mut canvases: ResMut<CanvasImages>,
    mut images: ResMut<Assets<Image>>,
    roots: Query<Entity, With<UiRoot>>,
    tags: Query<(&QaTag, &ComputedNode, &UiGlobalTransform)>,
    mut texts: Query<(&Bind, &mut Text)>,
    mut fills: Query<(&Bind, &mut Node), Without<Text>>,
    scale: Res<UiScale>,
) {
    let viewport = Vec2::new(window.width(), window.height());
    core::with(|c| {
        let snap = c.shell.snapshot();
        if snap.open_modals.is_empty() {
            synced.behind = Some(snap.clone());
        } else if synced
            .behind
            .as_ref()
            .is_some_and(|b| b.active_screen != snap.active_screen)
        {
            synced.behind = None;
        }
        let behind = if snap.open_modals.is_empty() {
            None
        } else {
            synced.behind.as_ref()
        };
        let new_image = canvases.update(&c.shell.model, &snap, &theme, &mut images);
        let model = &c.shell.model;
        let hud = model.hud_facts();
        let my_turn = model.my_turn();
        let local_seat = model.hud_seat();
        let max_hp = model.room().map_or(120, |r| r.lobby.config.hp).max(1);
        let retreat_ticks = model
            .room()
            .map_or(180, |r| r.lobby.config.phase_ticks.retreat)
            .max(1);
        let hud_book = model
            .room()
            .and_then(|r| local_seat.and_then(|s| r.lobby.seats.get(usize::from(s.0))))
            .and_then(|s| s.spellbook.as_ref())
            .unwrap_or(&model.custom_books()[0]);
        let wand_tips: [[u8; 3]; 4] = std::array::from_fn(|i| {
            crate::elements::wand_element(&model.catalog().tables, hud_book, i as u8).tip
        });
        let wand_colors: [Color; 4] = wand_tips.map(|[r, g, b]| Color::srgb_u8(r, g, b));
        let key = view::structure_key(
            &snap,
            behind,
            c.focus.as_ref(),
            c.open_select.as_ref(),
            c.generation,
            hud,
            max_hp,
            my_turn,
            local_seat,
            wand_tips,
            viewport,
            c.safe_area,
            c.inspected_module.as_ref(),
        );
        if key == synced.key && !new_image && !roots.is_empty() {
            view::refresh(
                &snap,
                c.focus.as_ref(),
                hud,
                max_hp,
                retreat_ticks,
                &mut texts,
                &mut fills,
            );
            return;
        }
        // Rects of the last layout, in UI logical px (anchor for the dropdown).
        let mut ui_rects = BTreeMap::new();
        for (tag, node, xf) in &tags {
            let r = rect_of(node, xf);
            let k = node.inverse_scale_factor;
            ui_rects.insert(tag.0.clone(), Rect::from_corners(r.min * k, r.max * k));
        }
        for e in &roots {
            commands.entity(e).despawn();
        }
        let options = |id: &QaId| model.options(id);
        let ctx = BuildCtx {
            theme: &theme,
            layout: snap.layout,
            focus: c.focus.as_ref(),
            open_select: c.open_select.as_ref(),
            ui_rects: &ui_rects,
            canvases: &canvases,
            options: &options,
            hud,
            max_hp,
            retreat_ticks,
            my_turn,
            local_seat,
            wand_colors,
            viewport,
            safe_area: c.safe_area,
            inspected_module: c.inspected_module.as_ref(),
        };
        view::build(&mut commands, &ctx, &snap, behind.cloned().as_ref());
        // The dropdown anchors on last frame's rect; rebuild once more after layout if it was
        // missing.
        let anchored = c
            .open_select
            .as_ref()
            .is_none_or(|s| ui_rects.contains_key(s));
        synced.key = if anchored { key } else { String::new() };
        c.synced = false;
        let _ = scale;
    });
}

/// UI cues and settings to G2's audio director (`docs/handoff/g2-webaudio.md`).
fn audio_out(
    mut cues: MessageWriter<crate::audio::AudioCue>,
    mut settings: ResMut<crate::audio::AudioSettings>,
    mut last_screen: Local<Option<QaId>>,
) {
    use ::audio::{Cue, Settings};
    core::with(|c| {
        for name in c.cues.drain(..) {
            cues.write(crate::audio::AudioCue(Cue::Ui(name.to_owned())));
        }
        let snap_screen = c.shell.model.screen().id().id();
        if last_screen.as_ref() != Some(&snap_screen) {
            // Menu music outside a match; the match start cue comes from the game plugin.
            if snap_screen.as_str() != "screen.match_hud" {
                cues.write(crate::audio::AudioCue(Cue::Menu));
            }
            *last_screen = Some(snap_screen);
        }
        let s = c.shell.model.settings();
        let want = Settings {
            master: s.master,
            sfx: s.sfx,
            ambience: s.ambience,
            muted: s.muted,
        };
        if settings.0 != want {
            settings.0 = want;
        }
    });
}

/// Physical-pixel rect of a laid-out node.
fn rect_of(node: &ComputedNode, xf: &UiGlobalTransform) -> Rect {
    let (_, _, center) = xf.to_scale_angle_translation();
    Rect::from_center_size(center, node.size)
}

fn to_qa_rect(r: Rect) -> ui::Rect {
    ui::Rect {
        x: r.min.x.round() as i32,
        y: r.min.y.round() as i32,
        w: r.width().round() as i32,
        h: r.height().round() as i32,
    }
}

fn is_code_input(id: &QaId) -> bool {
    matches!(
        id.as_str(),
        "input.join.room_code"
            | "input.p2p.answer_code"
            | "input.p2p.invite_code"
            | "input.import.code"
    )
}

/// After layout: node bounds (viewport px), published text-input rects, canvas sizes, and hit list.
#[allow(clippy::too_many_arguments)]
fn measure(
    window: Single<&Window, With<PrimaryWindow>>,
    tags: Query<(
        Entity,
        &QaTag,
        &ComputedNode,
        &UiGlobalTransform,
        &InheritedVisibility,
    )>,
    hits: Query<(&Hit, &ComputedNode, &UiGlobalTransform, Option<&Layer>)>,
    clips: Query<(Entity, &ComputedNode, &UiGlobalTransform), With<ScrollClip>>,
    parents: Query<&ChildOf>,
    stack: Res<bevy::ui::UiStack>,
    mut hit_list: ResMut<HitList>,
    mut text_input_rects: ResMut<TextInputRects>,
) {
    let sf = window.scale_factor();
    let logical = |r: Rect| Rect::from_corners(r.min / sf, r.max / sf);
    let clip_rects: BTreeMap<Entity, Rect> = clips
        .iter()
        .filter(|(_, n, _)| n.size.x > 0.0 && n.size.y > 0.0)
        .map(|(e, n, xf)| (e, logical(rect_of(n, xf))))
        .collect();
    let clipped_out = |mut entity: Entity, r: Rect| -> bool {
        for _ in 0..16 {
            let Ok(child_of) = parents.get(entity) else {
                break;
            };
            let parent = child_of.parent();
            if let Some(clip) = clip_rects.get(&parent)
                && (r.min.y < clip.min.y - 1.0 || r.max.y > clip.max.y + 1.0)
            {
                return true;
            }
            entity = parent;
        }
        false
    };
    core::with(|c| {
        let snap = c.shell.snapshot();
        let mut bounds = BTreeMap::new();
        let mut sizes = BTreeMap::new();
        let mut inputs = Vec::new();
        for (entity, tag, node, xf, vis) in &tags {
            if !vis.get() || node.size.x <= 0.0 {
                continue;
            }
            let r = logical(rect_of(node, xf));
            if clipped_out(entity, r) {
                continue;
            }
            let qa_rect = to_qa_rect(r);
            bounds.insert(tag.0.clone(), qa_rect);
            if let Some(n) = snap.nodes.get(&tag.0) {
                if n.role == Role::Canvas {
                    sizes.insert(tag.0.clone(), core::canvas_size(&tag.0, &n.label));
                } else if n.role == Role::TextInput && n.enabled {
                    inputs.push(TextInputRect {
                        id: tag.0.clone(),
                        label: n.label.clone(),
                        value: n.value.clone().unwrap_or_default(),
                        is_code: is_code_input(&tag.0),
                        rect: qa_rect,
                    });
                }
            }
        }
        // Hit list in paint order (UiStack), so later entries are on top.
        let mut list = Vec::new();
        let mut opts: BTreeMap<QaId, Vec<core::OptionRect>> = BTreeMap::new();
        for &e in &stack.uinodes {
            let Ok((hit, node, xf, layer)) = hits.get(e) else {
                continue;
            };
            if node.size.x <= 0.0 {
                continue;
            }
            let r = logical(rect_of(node, xf));
            if clipped_out(e, r) {
                continue;
            }
            match hit {
                Hit::Option { select, option }
                | Hit::Segment {
                    slider: select,
                    option,
                } => {
                    let enabled = c
                        .shell
                        .model
                        .options(select)
                        .iter()
                        .any(|(o, en)| o == option && *en);
                    opts.entry(select.clone())
                        .or_default()
                        .push(core::OptionRect {
                            label: option.clone(),
                            enabled,
                            rect: Some(to_qa_rect(r)),
                        });
                }
                _ => {}
            }
            list.push((r, layer.map_or(1, |l| l.0), hit.clone()));
        }
        hit_list.0 = list;
        if text_input_rects.0 != inputs {
            text_input_rects.0 = inputs.clone();
        }
        c.text_inputs = inputs;
        c.bounds = bounds;
        c.canvas_sizes = sizes;
        c.options = opts;
        c.frame += 1;
        c.synced = true;
    });
}

/// Brass-bright border on the hovered actionable widget.
fn hover_style(
    window: Single<&Window, With<PrimaryWindow>>,
    hit_list: Res<HitList>,
    mut q: Query<(&Hit, &BaseBorder, &mut BorderColor)>,
    theme: Res<Theme>,
) {
    let under = window
        .cursor_position()
        .and_then(|p| hit_list.at(p).map(|(_, h)| h.clone()));
    for (hit, base, mut border) in &mut q {
        let hovered = Some(hit) == under.as_ref() && !matches!(hit, Hit::Scrim);
        let want = if hovered {
            theme.brass_bright
        } else {
            base.all
        };
        let left = base.left.unwrap_or(want);
        if border.top != want || border.left != left {
            *border = BorderColor {
                left,
                top: want,
                right: want,
                bottom: want,
            };
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod bridge {
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(inline_js = r#"
export function install(name, call) {
  const c = (m, a) => JSON.parse(call(m, a === undefined ? '' : (typeof a === 'string' ? a : JSON.stringify(a))));
  window[name] = {
    snapshot: () => c('snapshot'),
    view: () => c('view'),
    act: (a) => c('act', a),
    check: (e) => c('check', e),
    settled: () => c('settled'),
    options: (id) => c('options', id),
    coverage: () => c('coverage'),
    cmd: (x) => c('cmd', x),
  };
  console.log('ui bridge: window.' + name + ' ready');
}
"#)]
    extern "C" {
        fn install(name: &str, call: &Closure<dyn FnMut(String, String) -> String>);
    }

    /// Installs `window.__brimstroke_ui` (tech §5.6, §10.2).
    pub fn install_bridge() {
        let call = Closure::<dyn FnMut(String, String) -> String>::new(|m: String, a: String| {
            super::core::with(|c| c.call(&m, &a))
        });
        install(super::core::BRIDGE_GLOBAL, &call);
        call.forget();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ui::LayoutMode;

    #[test]
    fn layout_detection_matches_mobile_spec() {
        assert_eq!(
            detect_layout(Vec2::new(1280.0, 720.0), false),
            LayoutMode::Desktop
        );
        assert_eq!(
            detect_layout(Vec2::new(1024.0, 768.0), true),
            LayoutMode::Desktop
        );
        assert_eq!(
            detect_layout(Vec2::new(844.0, 390.0), false),
            LayoutMode::CompactTouch
        );
        assert_eq!(
            detect_layout(Vec2::new(800.0, 360.0), false),
            LayoutMode::CompactTouch
        );
        assert_eq!(
            detect_layout(Vec2::new(980.0, 420.0), true),
            LayoutMode::CompactTouch
        );
    }

    #[test]
    fn layout_query_param_parses() {
        assert_eq!(
            parse_layout_query("?layout=compact_touch"),
            Some(LayoutMode::CompactTouch)
        );
        assert_eq!(
            parse_layout_query("?room=ABC234&layout=desktop"),
            Some(LayoutMode::Desktop)
        );
        assert_eq!(parse_layout_query("?layout=other"), None);
        assert_eq!(parse_layout_query(""), None);
    }
}
