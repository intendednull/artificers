//! Browser shell for compact touch play (mobile spec §1, §4, §7):
//! - Layout detection (`?layout=compact_touch|desktop`, bridge `cmd({"layout": ...})`,
//!   `(pointer: coarse) && min(vw, vh) <= 520` or `vw <= 960 && vh <= 480`) → `UiModel::set_layout`.
//! - Safe-area insets (`SafeAreaInsets`, clamped to `0..=64` CSS px from `env(safe-area-inset-*)`).
//! - DOM `#runebreak-kb-bar` virtual keyboard proxy: publishes visible `Role::TextInput` rects
//!   each frame so `shell.js` focuses synchronously inside touch `pointerup` in either layout;
//!   drains queued text/key/blur events into `UiAction`s each frame (CLIP's queue pattern).
//! - `?room=CODE` deep-link auto-fill on boot and Web Share (`navigator.share`) shim with
//!   clipboard fallback.

use bevy::prelude::*;
use ui::LayoutMode;

/// Safe-area insets in logical CSS pixels, clamped to `0.0..=64.0` (mobile spec §1.1, §7.1).
#[derive(Resource, Default, Clone, Copy, Debug, PartialEq)]
pub struct SafeAreaInsets {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl SafeAreaInsets {
    pub fn clamped(self) -> Self {
        let c = |v: f32| {
            if v.is_finite() {
                v.clamp(0.0, 64.0)
            } else {
                0.0
            }
        };
        Self {
            top: c(self.top),
            right: c(self.right),
            bottom: c(self.bottom),
            left: c(self.left),
        }
    }

    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    pub fn from_json(v: &serde_json::Value) -> Result<Self, String> {
        let obj = v.as_object().ok_or_else(|| "expected object".to_string())?;
        let get = |k: &str| -> Result<f32, String> {
            match obj.get(k) {
                None | Some(serde_json::Value::Null) => Ok(0.0),
                Some(n) => n
                    .as_f64()
                    .map(|x| x as f32)
                    .ok_or_else(|| format!("bad safe_area.{k}")),
            }
        };
        Ok(Self {
            top: get("top")?,
            right: get("right")?,
            bottom: get("bottom")?,
            left: get("left")?,
        }
        .clamped())
    }

    #[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
    pub fn to_json(self) -> serde_json::Value {
        serde_json::json!({
            "top": self.top,
            "right": self.right,
            "bottom": self.bottom,
            "left": self.left,
        })
    }
}

/// Explicit layout override from `?layout=` or bridge `cmd({"layout": ...})`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LayoutOverride {
    #[default]
    Auto,
    Force(LayoutMode),
}

/// Parses `?layout=compact_touch|desktop` from a URL query string.
#[cfg_attr(not(test), allow(dead_code))]
pub fn parse_layout_param(search: &str) -> LayoutOverride {
    let body = search.trim_start_matches(['?', '#']);
    for kv in body.split('&') {
        if let Some((k, v)) = kv.split_once('=')
            && k == "layout"
        {
            match v.trim() {
                "compact_touch" => return LayoutOverride::Force(LayoutMode::CompactTouch),
                "desktop" => return LayoutOverride::Force(LayoutMode::Desktop),
                _ => {}
            }
        }
    }
    LayoutOverride::Auto
}

/// Evaluates `LayoutMode` per mobile spec §1.3 & §7.1:
/// 1. Explicit override wins.
/// 2. Auto: `(pointer: coarse) && min(vw, vh) <= 520`, OR `vw <= 960 && vh <= 480` (CSS px).
/// 3. Otherwise `Desktop`.
pub fn detect_layout(
    override_mode: LayoutOverride,
    coarse_pointer: bool,
    vw: f32,
    vh: f32,
) -> LayoutMode {
    if let LayoutOverride::Force(m) = override_mode {
        return m;
    }
    if vw > 0.0 && vh > 0.0 {
        if coarse_pointer && vw.min(vh) <= 520.0 {
            return LayoutMode::CompactTouch;
        }
        if vw <= 960.0 && vh <= 480.0 {
            return LayoutMode::CompactTouch;
        }
    }
    LayoutMode::Desktop
}

/// Returns `true` if `id` is a code-entry text input (uppercase + inline Paste button on `#runebreak-kb-bar`).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn is_code_input(id: &str) -> bool {
    id == "input.join.room_code"
        || id == "input.import.code"
        || id == "input.party.code"
        || id.starts_with("input.p2p.")
}

/// True while the DOM virtual keyboard bar `#runebreak-kb-bar` is open (so `ui_view/input.rs`
/// avoids double-processing keys from Bevy's `KeyboardInput`).
pub fn kb_bar_active() -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        web::kb_bar_active()
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        false
    }
}

/// Device-local `localStorage` key for mobile touch movement mode (`joystick` | `buttons`).
/// Never synced in profiles or wire protocol (Mob-Joystick).
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const TOUCH_CONTROLS_STORAGE_KEY: &str = "runebreak.touch_controls.v1";

#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn format_touch_controls(mode: ui::TouchControlMode) -> &'static str {
    match mode {
        ui::TouchControlMode::Joystick => "joystick",
        ui::TouchControlMode::Buttons => "buttons",
    }
}

#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub fn parse_touch_controls(raw: &str) -> Option<ui::TouchControlMode> {
    match raw.trim() {
        "joystick" => Some(ui::TouchControlMode::Joystick),
        "buttons" => Some(ui::TouchControlMode::Buttons),
        _ => None,
    }
}

/// Loads device-local touch control preference from `localStorage` (`runebreak.touch_controls.v1`).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn load_touch_controls() -> Option<ui::TouchControlMode> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()?.local_storage().ok()??;
        let raw = storage.get_item(TOUCH_CONTROLS_STORAGE_KEY).ok()??;
        parse_touch_controls(&raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// Saves device-local touch control preference to `localStorage` (`runebreak.touch_controls.v1`).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn save_touch_controls(mode: ui::TouchControlMode) {
    #[cfg(target_arch = "wasm32")]
    {
        if let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten()) {
            let _ = storage.set_item(TOUCH_CONTROLS_STORAGE_KEY, format_touch_controls(mode));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = mode;
    }
}

/// Device-local `localStorage` key for user keybind overrides (seats-and-keys-spec §2.1).
/// Never synced in profiles or wire protocol.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const KEYS_STORAGE_KEY: &str = ui::keys::STORAGE_KEY;

/// Loads device-local keybind overrides JSON from `localStorage` (`runebreak.keys.v1`).
/// Enforces the 8 KiB cap and never fails.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn load_keybinds_json() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()?.local_storage().ok()??;
        let raw = storage.get_item(KEYS_STORAGE_KEY).ok()??;
        (raw.len() <= ui::keys::MAX_STORAGE_BYTES).then_some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// Saves device-local keybind overrides JSON to `localStorage` (`runebreak.keys.v1`, <= 8 KiB).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn save_keybinds_json(raw: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if raw.len() <= ui::keys::MAX_STORAGE_BYTES
            && let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten())
        {
            let _ = storage.set_item(KEYS_STORAGE_KEY, raw);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = raw;
    }
}

/// Device-local `localStorage` key for persisted audio mixer preferences (`runebreak.audio.v1`).
/// Never synced in profiles or wire protocol.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const AUDIO_STORAGE_KEY: &str = ui::docs::AUDIO_STORAGE_KEY;

/// Loads device-local audio settings JSON from `localStorage` (`runebreak.audio.v1`).
/// Enforces the 2 KiB cap and never fails.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn load_audio_json() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()?.local_storage().ok()??;
        let raw = storage.get_item(AUDIO_STORAGE_KEY).ok()??;
        (raw.len() <= ui::docs::MAX_AUDIO_STORAGE_BYTES).then_some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// Saves device-local audio settings JSON to `localStorage` (`runebreak.audio.v1`, <= 2 KiB).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn save_audio_json(raw: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if raw.len() <= ui::docs::MAX_AUDIO_STORAGE_BYTES
            && let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten())
        {
            let _ = storage.set_item(AUDIO_STORAGE_KEY, raw);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = raw;
    }
}

/// Device-local `localStorage` key for persisted visuals & accessibility preferences (`runebreak.visuals.v1`).
/// Never synced in profiles or wire protocol.
#[cfg_attr(not(any(target_arch = "wasm32", test)), allow(dead_code))]
pub const VISUALS_STORAGE_KEY: &str = ui::docs::VISUALS_STORAGE_KEY;

/// Loads device-local visuals/a11y settings JSON from `localStorage` (`runebreak.visuals.v1`).
/// Enforces the 2 KiB cap and never fails.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn load_visuals_json() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let storage = web_sys::window()?.local_storage().ok()??;
        let raw = storage.get_item(VISUALS_STORAGE_KEY).ok()??;
        (raw.len() <= ui::docs::MAX_VISUALS_STORAGE_BYTES).then_some(raw)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

/// Saves device-local visuals/a11y settings JSON to `localStorage` (`runebreak.visuals.v1`, <= 2 KiB).
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn save_visuals_json(raw: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        if raw.len() <= ui::docs::MAX_VISUALS_STORAGE_BYTES
            && let Some(storage) = web_sys::window().and_then(|w| w.local_storage().ok().flatten())
        {
            let _ = storage.set_item(VISUALS_STORAGE_KEY, raw);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = raw;
    }
}

/// Invokes Web Share (`navigator.share`) for a relay room link, falling back to writing the full
/// `{origin}/?room={code}` URL to the browser clipboard.
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
pub fn share_room_link(code: &str) {
    #[cfg(target_arch = "wasm32")]
    {
        let url = crate::p2p_link::room_link(code);
        web::share_room_link(code, &url);
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let _ = code;
    }
}

pub struct ShellPlugin;

impl Plugin for ShellPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<crate::pointer::Pointer>()
            .init_resource::<SafeAreaInsets>();
        #[cfg(target_arch = "wasm32")]
        {
            app.init_resource::<web::ShellCache>()
                .add_systems(Startup, web::setup)
                .add_systems(
                    Update,
                    (web::sync_env_and_layout, web::drain_events)
                        .chain()
                        .before(crate::game::GameSet::Tick),
                )
                .add_systems(Last, web::publish_targets);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use bevy::prelude::*;
    use serde_json::{Value, json};
    use ui::{LayoutMode, QaId, Role, UiAction};
    use wasm_bindgen::prelude::*;

    use super::{LayoutOverride, SafeAreaInsets, detect_layout, is_code_input};

    #[wasm_bindgen(module = "/src/shell.js")]
    extern "C" {
        fn shell_init(global_name: &str, layout_cb: &Closure<dyn FnMut(String)>);
        fn shell_try_wrap_bridge() -> bool;
        fn shell_env_json() -> String;
        fn shell_set_computed_layout(layout: &str);
        fn shell_publish_targets(json: &str);
        fn shell_close_kb_bar();
        fn shell_kb_open() -> bool;
        fn shell_drain_events() -> String;
        fn shell_share_room_link(code: &str, url: &str);
    }

    #[derive(Resource, Default)]
    pub struct ShellCache {
        pub last_targets_json: String,
        pub bridge_wrapped: bool,
    }

    fn layout_str(m: LayoutMode) -> &'static str {
        match m {
            LayoutMode::Desktop => "desktop",
            LayoutMode::CompactTouch => "compact_touch",
        }
    }

    fn parse_layout_str(s: &str) -> LayoutMode {
        if s == "compact_touch" {
            LayoutMode::CompactTouch
        } else {
            LayoutMode::Desktop
        }
    }

    pub fn kb_bar_active() -> bool {
        shell_kb_open()
    }

    pub fn share_room_link(code: &str, url: &str) {
        shell_share_room_link(code, url);
    }

    pub fn setup(
        has_ui: Option<Res<crate::ui_view::input::HitList>>,
        mut insets: ResMut<SafeAreaInsets>,
        mut cache: ResMut<ShellCache>,
        _main: bevy::ecs::system::NonSendMarker,
    ) {
        let on_layout = Closure::<dyn FnMut(String)>::new(|layout_name: String| {
            let mode = parse_layout_str(&layout_name);
            crate::ui_view::core::with(|c| {
                if c.shell.snapshot().layout != mode {
                    c.shell.set_layout(mode);
                    c.synced = false;
                }
            });
        });
        shell_init(crate::ui_view::core::BRIDGE_GLOBAL, &on_layout);
        on_layout.forget();

        cache.bridge_wrapped = shell_try_wrap_bridge();
        apply_env(&mut insets, has_ui.is_some());

        // Auto-fill `modal.lobby_join` when opened from a `?room=<CODE>` or `#room=<CODE>` link
        // (mobile spec §2.3), unless a `#p2p=` invite or stored-seat rejoin already navigated away.
        if has_ui.is_some()
            && crate::p2p_link::url_p2p_invite().is_none()
            && let Some(code) = crate::p2p_link::url_room_code()
        {
            crate::ui_view::core::with(|c| {
                let snap = c.shell.snapshot();
                if snap.active_screen.as_str() == "screen.title" && snap.open_modals.is_empty() {
                    c.act(UiAction::Click(ui::ids::BTN_HUB_SIMULATOR.id()));
                    c.act(UiAction::Click(ui::ids::BTN_TITLE_JOIN_ROOM.id()));
                    c.act(UiAction::Type {
                        id: ui::ids::INPUT_JOIN_ROOM_CODE.id(),
                        text: code,
                    });
                }
            });
        }
    }

    fn apply_env(insets: &mut SafeAreaInsets, has_ui: bool) {
        let Ok(env) = serde_json::from_str::<Value>(&shell_env_json()) else {
            return;
        };
        let sa = &env["safe_area"];
        let f = |v: &Value| v.as_f64().unwrap_or(0.0) as f32;
        let next_insets = SafeAreaInsets {
            top: f(&sa["top"]).clamp(0.0, 64.0),
            right: f(&sa["right"]).clamp(0.0, 64.0),
            bottom: f(&sa["bottom"]).clamp(0.0, 64.0),
            left: f(&sa["left"]).clamp(0.0, 64.0),
        };
        if *insets != next_insets {
            *insets = next_insets;
        }
        let ov = match env["layout_override"].as_str() {
            Some("compact_touch") => LayoutOverride::Force(LayoutMode::CompactTouch),
            Some("desktop") => LayoutOverride::Force(LayoutMode::Desktop),
            _ => LayoutOverride::Auto,
        };
        let coarse = env["coarse"].as_bool().unwrap_or(false);
        let vw = f(&env["vw"]);
        let vh = f(&env["vh"]);
        let kb_open = env["kb_open"].as_bool().unwrap_or(false);
        let mode = detect_layout(ov, coarse, vw, vh);
        shell_set_computed_layout(layout_str(mode));
        if has_ui {
            crate::ui_view::core::with(|c| {
                if c.safe_area != next_insets {
                    c.safe_area = next_insets;
                    c.synced = false;
                }
                if c.shell.snapshot().layout != mode {
                    c.shell.set_layout(mode);
                    c.synced = false;
                }
                // If the keyboard bar is open for an input that is no longer visible, close it.
                if kb_open {
                    let snap = c.shell.snapshot();
                    let still_visible = c.focus.as_ref().is_some_and(|fid| {
                        snap.nodes
                            .get(fid)
                            .is_some_and(|n| n.role == Role::TextInput && n.enabled)
                    });
                    if !still_visible && c.focus.is_some() {
                        c.focus = None;
                        c.select_all = false;
                        c.synced = false;
                        shell_close_kb_bar();
                    }
                }
            });
        }
    }

    pub fn sync_env_and_layout(
        has_ui: Option<Res<crate::ui_view::input::HitList>>,
        mut insets: ResMut<SafeAreaInsets>,
        mut cache: ResMut<ShellCache>,
        _main: bevy::ecs::system::NonSendMarker,
    ) {
        if !cache.bridge_wrapped {
            cache.bridge_wrapped = shell_try_wrap_bridge();
        }
        apply_env(&mut insets, has_ui.is_some());
    }

    pub fn drain_events(
        has_ui: Option<Res<crate::ui_view::input::HitList>>,
        mut pointer: ResMut<crate::pointer::Pointer>,
        _main: bevy::ecs::system::NonSendMarker,
    ) {
        if has_ui.is_none() {
            return;
        }
        let raw = shell_drain_events();
        if raw == "[]" {
            return;
        }
        let Ok(Value::Array(events)) = serde_json::from_str::<Value>(&raw) else {
            return;
        };
        if events.is_empty() {
            return;
        }
        crate::ui_view::core::with(|c| {
            for ev in events {
                match ev["kind"].as_str().unwrap_or("") {
                    "focus" => {
                        if let Some(id) = ev["id"].as_str().and_then(QaId::parse) {
                            c.focus = Some(id);
                            c.select_all = false;
                            c.synced = false;
                        }
                    }
                    "type" => {
                        if let (Some(id), Some(text)) =
                            (ev["id"].as_str().and_then(QaId::parse), ev["text"].as_str())
                        {
                            let clean = crate::clipboard::sanitise_single_line(text);
                            c.select_all = false;
                            c.act(UiAction::Type { id, text: clean });
                        }
                    }
                    "key" => {
                        if let Some(key) = ev["key"].as_str() {
                            c.focus = None;
                            c.select_all = false;
                            c.act(UiAction::Key(key.to_owned()));
                            c.synced = false;
                        }
                    }
                    "blur" => {
                        c.focus = None;
                        c.select_all = false;
                        c.synced = false;
                    }
                    "clipboard_failed" => {
                        c.act(UiAction::ClipboardFailed);
                    }
                    "try_spell" if c.mode == crate::play::Mode::Real => {
                        // The connection and invite paths always take precedence.
                        if crate::seat_storage::load().is_none()
                            && crate::p2p_link::url_room_code().is_none()
                            && crate::p2p_link::url_p2p_invite().is_none()
                            && let Some(code) = ev["fragment"].as_str().filter(|s| s.len() <= 256)
                        {
                            c.act(UiAction::TrySpell(code.to_owned()));
                            c.synced = false;
                        }
                    }
                    "window_blur" => {
                        pointer.abort_slingshot();
                        pointer.release_joystick();
                        c.joystick_state = None;
                        for id in pointer.release_all_holds() {
                            c.act(UiAction::Hold { id, down: false });
                        }
                    }
                    _ => {}
                }
            }
        });
    }

    /// Publishes visible `Role::TextInput` rects (and the lobby `Share Link` button rect) to
    /// `shell.js` after `PostUpdate` layout measurement so touch `pointerup` can hit-test and
    /// focus synchronously inside the browser user gesture (mobile spec §7.4).
    pub fn publish_targets(
        window: Query<&Window, With<bevy::window::PrimaryWindow>>,
        hits: Option<Res<crate::ui_view::input::HitList>>,
        mut cache: ResMut<ShellCache>,
        _main: bevy::ecs::system::NonSendMarker,
    ) {
        let Some(hits) = hits else {
            return;
        };
        let (win_w, win_h) = window
            .single()
            .map_or((0.0, 0.0), |w| (w.width(), w.height()));
        let is_topmost = |id: &QaId, r: ui::Rect| -> bool {
            let p = Vec2::new(r.x as f32 + r.w as f32 * 0.5, r.y as f32 + r.h as f32 * 0.5);
            matches!(
                hits.at(p),
                Some((_, crate::ui_view::view::Hit::Node(hit_id))) if hit_id == id
            )
        };
        let payload = crate::ui_view::core::with(|c| {
            let snap = c.shell.snapshot();
            let mut inputs = Vec::new();
            for (id, node) in &snap.nodes {
                if node.role == Role::TextInput
                    && node.enabled
                    && let Some(&r) = c.bounds.get(id)
                    && is_topmost(id, r)
                {
                    inputs.push(json!({
                        "id": id.as_str(),
                        "label": node.label,
                        "value": node.value.as_deref().unwrap_or(""),
                        "x": r.x,
                        "y": r.y,
                        "w": r.w,
                        "h": r.h,
                        "code": is_code_input(id.as_str()),
                    }));
                }
            }
            let copy_id = ui::ids::BTN_LOBBY_COPY_LINK.id();
            let share = c
                .bounds
                .get(&copy_id)
                .copied()
                .filter(|&r| {
                    snap.nodes.get(&copy_id).is_some_and(|n| n.enabled) && is_topmost(&copy_id, r)
                })
                .and_then(|r| {
                    let room = c.shell.model.room()?;
                    if matches!(room.net, Some(ui::TransportState::P2p { .. }))
                        || room.lobby.room.0 == crate::p2p_link::P2P_ROOM
                    {
                        return None;
                    }
                    let code = room.lobby.room.0.as_str();
                    let url = crate::p2p_link::room_link(code);
                    Some(json!({
                        "x": r.x,
                        "y": r.y,
                        "w": r.w,
                        "h": r.h,
                        "code": code,
                        "url": url,
                    }))
                });
            json!({ "inputs": inputs, "share": share, "win_w": win_w, "win_h": win_h }).to_string()
        });
        if payload != cache.last_targets_json {
            shell_publish_targets(&payload);
            cache.last_targets_json = payload;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_detection_matches_spec_thresholds_and_overrides() {
        // Explicit overrides always win.
        assert_eq!(
            detect_layout(
                LayoutOverride::Force(LayoutMode::CompactTouch),
                false,
                1920.0,
                1080.0
            ),
            LayoutMode::CompactTouch
        );
        assert_eq!(
            detect_layout(
                LayoutOverride::Force(LayoutMode::Desktop),
                true,
                844.0,
                390.0
            ),
            LayoutMode::Desktop
        );

        // Auto: phone landscape (844x390, 800x360) -> CompactTouch regardless of pointer.
        assert_eq!(
            detect_layout(LayoutOverride::Auto, false, 844.0, 390.0),
            LayoutMode::CompactTouch
        );
        assert_eq!(
            detect_layout(LayoutOverride::Auto, true, 800.0, 360.0),
            LayoutMode::CompactTouch
        );
        // Auto: coarse pointer with short side <= 520 (e.g. 1024x500 phone) -> CompactTouch.
        assert_eq!(
            detect_layout(LayoutOverride::Auto, true, 1024.0, 500.0),
            LayoutMode::CompactTouch
        );
        // Auto: large iPad (1180x820, coarse) -> Desktop!
        assert_eq!(
            detect_layout(LayoutOverride::Auto, true, 1180.0, 820.0),
            LayoutMode::Desktop
        );
        // Auto: standard desktop 1280x720 -> Desktop.
        assert_eq!(
            detect_layout(LayoutOverride::Auto, false, 1280.0, 720.0),
            LayoutMode::Desktop
        );
    }

    #[test]
    fn parses_layout_query_param() {
        assert_eq!(
            parse_layout_param("?layout=compact_touch"),
            LayoutOverride::Force(LayoutMode::CompactTouch)
        );
        assert_eq!(
            parse_layout_param("?room=ABC123&layout=desktop"),
            LayoutOverride::Force(LayoutMode::Desktop)
        );
        assert_eq!(parse_layout_param("?layout=unknown"), LayoutOverride::Auto);
        assert_eq!(parse_layout_param(""), LayoutOverride::Auto);
    }

    #[test]
    fn identifies_code_inputs_for_kb_bar() {
        assert!(is_code_input("input.join.room_code"));
        assert!(is_code_input("input.import.code"));
        assert!(is_code_input("input.p2p.invite_code"));
        assert!(is_code_input("input.p2p.answer_code"));
        assert!(!is_code_input("input.join.name"));
        assert!(!is_code_input("input.craft.book_name"));
    }

    #[test]
    fn touch_controls_storage_round_trips() {
        assert_eq!(TOUCH_CONTROLS_STORAGE_KEY, "runebreak.touch_controls.v1");
        assert_eq!(
            parse_touch_controls(format_touch_controls(ui::TouchControlMode::Joystick)),
            Some(ui::TouchControlMode::Joystick)
        );
        assert_eq!(
            parse_touch_controls(format_touch_controls(ui::TouchControlMode::Buttons)),
            Some(ui::TouchControlMode::Buttons)
        );
        assert_eq!(parse_touch_controls("invalid"), None);
    }

    #[test]
    fn keybinds_storage_key_matches_spec() {
        assert_eq!(KEYS_STORAGE_KEY, "runebreak.keys.v1");
        assert_eq!(AUDIO_STORAGE_KEY, "runebreak.audio.v1");
        assert_eq!(VISUALS_STORAGE_KEY, "runebreak.visuals.v1");
        let mut binds = ui::KeyBinds::defaults();
        binds
            .rebind(ui::KeyAction::Swift, 0, "key:KeyV".into())
            .unwrap();
        let json = binds.to_json_overrides();
        assert!(json.len() <= ui::keys::MAX_STORAGE_BYTES);
        let (reloaded, notices) = ui::KeyBinds::from_json_overrides(&json);
        assert!(notices.is_empty());
        assert_eq!(reloaded, binds);
    }
}
