//! Page lifecycle & mobile perf guardrails (Fable mobile ruling §7.2, §7.3, §7.6).
//!
//! - **WebGL context loss (`webglcontextlost` on `#artificers`):** shows the Runic Artifice DOM
//!   overlay `data-qa="overlay.shell.context_lost"` with one reload button (CLIP's
//!   `artificers.seat.v1` rejoins relay rooms; local/P2P matches note that they do not survive a
//!   reload). The idle Lab and saved relay seats can retry on prompt restoration or return
//!   to the foreground, at most once per two minutes per tab.
//! - **Reconnect:** when the visible page regains its network or returns to the foreground,
//!   [`crate::play`] asks the relay session to reset its backoff and retry immediately.
//! - **Screen wake lock:** requested while in a lobby room or match, re-requested on `visible`,
//!   released on leave (feature-detected, silent failure).
//! - **Perf guardrails:**
//!   1. `?perf=1` on-screen readout (fps, frame CPU ms, max tick ms, wasm memory bytes) +
//!      `window.__artificers_perf`.
//!   2. Auto quality tier: starts at full quality; if the average frame time over the first
//!      seconds of a real match exceeds 20 ms, switches to `light=0` and remembers it in
//!      `localStorage` (`artificers.quality.v1`). `?fx=` and `?light=` override.
//!   3. Backing-store DPR cap: caps device-pixel scale at 2× in `CompactTouch` (`?dpr=` overrides).
//! - **Playtest perf inspector** (docs/perf/2026-12-14-playtest-perf.md): `lifecycle.js` keeps a
//!   rolling ring of real frame intervals (rAF), flags hitches, and ties each to the game events
//!   and context this module feeds it (screen, match/turn changes, casts, blasts, particle and
//!   entity counts). F9 or `?perf=1` shows the overlay with Copy / Save report buttons;
//!   `window.__artificers_perf_report()` returns the same JSON. Nothing leaves the device unless
//!   the player copies or saves it.

use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::camera::CameraRig;
use crate::config::{Config, ShowStage};
use crate::game::{Actors, SimClock};
use crate::juice::FxLoad;
use crate::world_render::Probe;

/// Compact-layout P2P caveat copy (mobile-spec §4.2).
pub const P2P_MOBILE_WARNING: &str = "P2P (Advanced): switching apps on mobile can pause the host connection. Use Relay rooms for phone play.";

/// Returns the compact-layout P2P caveat when in `CompactTouch`.
pub fn p2p_compact_warning(layout: ui::LayoutMode) -> Option<&'static str> {
    (layout == ui::LayoutMode::CompactTouch).then_some(P2P_MOBILE_WARNING)
}

/// Phone backing-store DPR cap (Fable mobile ruling §7.6 item 3).
pub const PHONE_MAX_DPR: f32 = 2.0;
/// Average frame-time threshold above which auto quality switches to `light=0` (ms).
const AUTO_QUALITY_THRESHOLD_MS: f32 = 20.0;
/// Warm-up skipped at match start before measuring frame times (seconds).
const AUTO_QUALITY_WARMUP_S: f32 = 0.5;
/// Measurement window during the opening seconds of a match (seconds).
const AUTO_QUALITY_WINDOW_S: f32 = 3.0;
/// Minimum frames before deciding to downgrade quality (low enough that even a 3–5 fps
/// throttled phone decides within the opening 3.5 s window).
const AUTO_QUALITY_MIN_FRAMES: u32 = 8;
/// Per-frame dt clamp (ms) so a tab switch never falsely trips auto quality.
const AUTO_QUALITY_DT_CAP_MS: f32 = 250.0;
/// Perf HUD / telemetry update cadence (seconds).
const PERF_UPDATE_PERIOD_S: f32 = 0.25;

/// Reads the persisted `light` quality preference (`artificers.quality.v1`), if any.
pub fn stored_quality_light() -> Option<bool> {
    web::quality_load()
}

/// Applies the backing-store DPR cap (2× in compact viewports, or explicit `?dpr=`) before
/// `WinitPlugin` initializes the WebGL canvas, so backing-store pixels, logical layout size,
/// and pointer/touch coordinates all stay 1:1 consistent.
pub fn apply_startup_dpr_cap(explicit_dpr: Option<f32>) {
    let compact = web::is_compact_viewport();
    let native_dpr = web::native_dpr(1.0);
    if let Some(target) = target_dpr_override(explicit_dpr, compact, native_dpr) {
        web::apply_dpr_cap(target);
    }
}

/// Computes the desired `WindowResolution::scale_factor_override` from `?dpr=`, compact mode,
/// and the native device pixel ratio. `None` leaves the platform's native scale factor untouched.
pub fn target_dpr_override(
    explicit_dpr: Option<f32>,
    compact: bool,
    native_dpr: f32,
) -> Option<f32> {
    if let Some(dpr) = explicit_dpr {
        return Some(dpr.clamp(0.5, 4.0));
    }
    if compact && native_dpr > PHONE_MAX_DPR {
        Some(PHONE_MAX_DPR)
    } else {
        None
    }
}

/// Pure state machine for the auto quality tier (Fable mobile ruling §7.6 item 2).
#[derive(Resource, Clone, Debug, Default)]
pub struct AutoQuality {
    /// Match generation currently being evaluated (`0` = none).
    gen_seen: u64,
    elapsed_s: f32,
    sample_dt_ms: f32,
    sample_frames: u32,
    decided: bool,
    /// True if auto quality downgraded `light` to `false` during this session or via `localStorage`.
    pub downgraded_auto: bool,
}

impl AutoQuality {
    /// Feeds one frame of a real match. Returns `Some(avg_ms)` once when the match's opening
    /// window exceeds [`AUTO_QUALITY_THRESHOLD_MS`] and should switch to `light=0`.
    pub fn observe(
        &mut self,
        match_gen: u64,
        dt_s: f32,
        light_on: bool,
        overridden: bool,
    ) -> Option<f32> {
        if overridden || !light_on || match_gen == 0 {
            return None;
        }
        if match_gen != self.gen_seen {
            self.gen_seen = match_gen;
            self.elapsed_s = 0.0;
            self.sample_dt_ms = 0.0;
            self.sample_frames = 0;
            self.decided = false;
            return None;
        }
        if self.decided {
            return None;
        }
        let dt_ms = (dt_s * 1000.0).clamp(0.0, AUTO_QUALITY_DT_CAP_MS);
        let dt_clamped_s = dt_ms / 1000.0;
        self.elapsed_s += dt_clamped_s;
        if self.elapsed_s <= AUTO_QUALITY_WARMUP_S {
            return None;
        }
        self.sample_dt_ms += dt_ms;
        self.sample_frames += 1;
        if self.elapsed_s >= AUTO_QUALITY_WARMUP_S + AUTO_QUALITY_WINDOW_S
            && self.sample_frames >= AUTO_QUALITY_MIN_FRAMES
        {
            self.decided = true;
            let avg = self.sample_dt_ms / self.sample_frames as f32;
            if avg > AUTO_QUALITY_THRESHOLD_MS {
                self.downgraded_auto = true;
                return Some(avg);
            }
        }
        None
    }
}

/// Rolling frame & sim-tick telemetry for `?perf=1` and `window.__artificers_perf`.
#[derive(Resource, Default)]
struct PerfTracker {
    since_emit_s: f32,
    frames: u32,
    dt_ms_sum: f32,
    cpu_ms_sum: f32,
    /// Peak sim tick duration (ms) in the current 1 s window and the previous one.
    tick_window_s: f32,
    tick_cur_max_ms: f32,
    tick_prev_max_ms: f32,
}

/// Last game state reported to the perf inspector; an event is sent only when it changes.
#[derive(Resource, Default)]
struct PerfFeed {
    screen: String,
    match_gen: u64,
    phase: Option<sim::TurnPhase>,
    cast: bool,
    blasts: u32,
    ultimate_blasts: u32,
}

/// Cached last state pushed to `lifecycle.js` to avoid redundant JS calls each frame.
#[derive(Resource, Default)]
struct LifecycleState {
    last_wake_lock: Option<bool>,
    last_overlay_mode: Option<u8>,
    /// When the way back closes, and what the page's script was last told.
    rejoin_end: Option<RejoinEnd>,
    told_rejoin_end: Option<RejoinEnd>,
}

/// When the relay stops letting this page back into one match, named by its room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RejoinEnd {
    of: u64,
    /// Milliseconds since the page began.
    at: i64,
}

impl RejoinEnd {
    /// Within one match the moment only ever moves forward in time, never back: a page that has been away, or
    /// builds its match again, knows less of the room than it did, not more.
    fn next(old: Option<Self>, now: i64, left: Option<(u64, u32)>) -> Option<Self> {
        let (of, ms) = left?;
        let at = now + i64::from(ms);
        let known = old.filter(|o| o.of == of).map_or(at, |o| o.at.min(at));
        Some(Self { of, at: known })
    }
}

/// What a reload would do to this page: 0 nothing is lost, 1 it comes back by its stored seat, 2 it is out of its match,
/// 3 it tries its stored seat again, of which the room has said nothing yet.
fn overlay_mode(info: crate::play::SessionLifecycle, owns_seat: bool, on_match_screen: bool) -> u8 {
    if info.is_relay {
        match info {
            _ if owns_seat && !info.welcomed => 3,
            _ if owns_seat => 1,
            // Another tab took or forgot the seat, or the browser stores nothing.
            _ if info.in_match && !info.watching => 2,
            _ => 0,
        }
    } else if info.in_match || on_match_screen {
        2
    } else {
        0
    }
}

pub struct LifecyclePlugin;

impl Plugin for LifecyclePlugin {
    fn build(&self, app: &mut App) {
        let cfg = app.world().resource::<Config>();
        let started_from_storage =
            !cfg.fx_override && !cfg.light_override && !cfg.fx.light && !cfg.bench && !cfg.headless;
        let auto_quality = AutoQuality {
            downgraded_auto: started_from_storage,
            ..default()
        };
        app.insert_resource(auto_quality)
            .init_resource::<PerfTracker>()
            .init_resource::<LifecycleState>()
            .init_resource::<PerfFeed>()
            .add_systems(Startup, setup)
            .add_systems(
                Update,
                (
                    handle_visibility,
                    sync_lifecycle,
                    update_perf_and_quality,
                    feed_perf_events,
                ),
            );
    }
}

fn setup(cfg: Res<Config>) {
    web::init(cfg.perf, cfg.debug_gpu);
}

fn handle_visibility(_main: bevy::ecs::system::NonSendMarker) {
    if web::take_became_visible() {
        crate::play::on_page_visible();
    }
}

fn sync_lifecycle(
    cfg: Res<Config>,
    time: Res<Time<Real>>,
    mut state: ResMut<LifecycleState>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    if cfg.headless || cfg.bench {
        return;
    }
    let screen_in_room = crate::ui_view::core::with(|c| {
        let s = c.shell.model.screen().id().id();
        matches!(s.as_str(), "screen.lobby_room" | "screen.match_hud")
    });
    let info = crate::play::lifecycle_info();
    let want_wake_lock = info.in_room || screen_in_room;
    let on_match_screen = crate::ui_view::core::with(|c| {
        c.shell.model.screen().id().id().as_str() == "screen.match_hud"
    });
    let overlay_mode = overlay_mode(info, crate::play::owns_saved_relay_seat(), on_match_screen);
    // The page's script keeps the moment, not the time left: no frame may run any more when it is needed.
    let now = time.elapsed().as_millis() as i64;
    let end = RejoinEnd::next(state.rejoin_end, now, info.rejoin);
    state.rejoin_end = end;
    let moved = match (state.told_rejoin_end, end) {
        (Some(a), Some(b)) => a.of != b.of || a.at.abs_diff(b.at) > 1_000,
        (a, b) => a != b,
    };
    if state.last_wake_lock != Some(want_wake_lock)
        || state.last_overlay_mode != Some(overlay_mode)
        || moved
    {
        state.last_wake_lock = Some(want_wake_lock);
        state.last_overlay_mode = Some(overlay_mode);
        state.told_rejoin_end = end;
        let left = end.map(|e| u32::try_from(e.at - now).unwrap_or(0));
        web::set_state(want_wake_lock, overlay_mode, left);
    }
}

#[allow(clippy::too_many_arguments)]
fn update_perf_and_quality(
    time: Res<Time<Real>>,
    mut cfg: ResMut<Config>,
    actors: Res<Actors>,
    clock: Res<SimClock>,
    probe: Res<Probe>,
    rig: Res<CameraRig>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut tracker: ResMut<PerfTracker>,
    mut auto_q: ResMut<AutoQuality>,
    load: Option<Res<FxLoad>>,
    all: Query<()>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let dt_s = time.delta_secs();
    let dt_ms = dt_s * 1000.0;

    // 1. Auto quality tier (during real non-manual matches).
    let manual_clock = if !cfg.headless && !cfg.bench {
        crate::ui_view::core::with(|c| c.manual_clock)
    } else {
        false
    };
    let match_gen = if !manual_clock && crate::play::match_running() {
        actors.match_generation
    } else {
        0
    };
    let overridden = cfg.fx_override
        || cfg.light_override
        || cfg.show == ShowStage::Light
        || cfg.bench
        || cfg.headless;
    if let Some(avg_ms) = auto_q.observe(match_gen, dt_s, cfg.fx.light, overridden) {
        cfg.fx.light = false;
        web::quality_save(false);
        info!(
            "lifecycle: auto quality tier switched to light=0 (avg frame {avg_ms:.1} ms > {AUTO_QUALITY_THRESHOLD_MS:.0} ms)"
        );
    }

    // 2. Perf telemetry & `?perf=1` readout.
    let cpu_ms = probe.0.lock().map_or(0.0, |p| p.frame_cpu_ns as f32 / 1e6);
    let match_tick_ns = crate::play::take_max_tick_ns();
    let tick_ms = if match_tick_ns > 0 {
        match_tick_ns as f32 / 1e6
    } else if clock.ticks_last_frame > 0 {
        (clock.sim_ns_last_frame as f32 / clock.ticks_last_frame as f32) / 1e6
    } else {
        0.0
    };

    tracker.since_emit_s += dt_s;
    tracker.frames += 1;
    tracker.dt_ms_sum += dt_ms;
    tracker.cpu_ms_sum += cpu_ms;
    tracker.tick_window_s += dt_s;
    tracker.tick_cur_max_ms = tracker.tick_cur_max_ms.max(tick_ms);
    if tracker.tick_window_s >= 1.0 {
        tracker.tick_prev_max_ms = tracker.tick_cur_max_ms;
        tracker.tick_cur_max_ms = 0.0;
        tracker.tick_window_s = 0.0;
    }

    if tracker.since_emit_s < PERF_UPDATE_PERIOD_S || tracker.frames == 0 {
        return;
    }
    let avg_dt_ms = tracker.dt_ms_sum / tracker.frames as f32;
    let avg_cpu_ms = tracker.cpu_ms_sum / tracker.frames as f32;
    let fps = if avg_dt_ms > 0.001 {
        1000.0 / avg_dt_ms
    } else {
        0.0
    };
    let max_tick_ms = tracker.tick_cur_max_ms.max(tracker.tick_prev_max_ms);
    tracker.since_emit_s = 0.0;
    tracker.frames = 0;
    tracker.dt_ms_sum = 0.0;
    tracker.cpu_ms_sum = 0.0;

    let quality_src = if cfg.fx_override || cfg.light_override {
        "url"
    } else if auto_q.downgraded_auto {
        "auto"
    } else {
        "full"
    };
    if !cfg.headless && !cfg.bench {
        let screen = crate::ui_view::core::with(|c| c.shell.model.screen().id().id().to_string());
        let info = crate::play::lifecycle_info();
        web::perf_context(
            u32::try_from(all.iter().count()).unwrap_or(u32::MAX),
            load.map_or(0, |l| l.particles),
            &screen,
            info.in_match,
            info.is_relay,
            avg_cpu_ms,
            max_tick_ms,
        );
    }
    let (dpr, cw, ch) = windows.single().ok().map_or((1.0, 0, 0), |w| {
        (w.scale_factor(), w.physical_width(), w.physical_height())
    });
    web::update_perf(
        cfg.perf,
        fps,
        avg_cpu_ms,
        avg_dt_ms,
        max_tick_ms,
        cfg.fx.light,
        quality_src,
        dpr,
        cw,
        ch,
    );
    if cfg.debug_gpu {
        web::update_gpu_debug(
            dpr,
            cw,
            ch,
            rig.target_size.x,
            rig.target_size.y,
            rig.ppc,
            cfg.fx,
            cfg.show.name(),
            cfg.blit.name(),
            quality_src,
        );
    }
}

/// Sends the perf inspector one event per game-state change: screen, match start, turn phase,
/// casts and blasts. Cheap: a few comparisons per frame, a JS call only on change.
fn feed_perf_events(
    cfg: Res<Config>,
    actors: Res<Actors>,
    load: Option<Res<FxLoad>>,
    mut feed: ResMut<PerfFeed>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    if cfg.headless || cfg.bench {
        return;
    }
    let screen_changed = crate::ui_view::core::with(|c| {
        let id = c.shell.model.screen().id().id();
        (feed.screen != id.as_str()).then(|| id.to_string())
    });
    if let Some(screen) = screen_changed {
        web::perf_event("screen", &screen);
        feed.screen = screen;
    }
    if actors.match_generation != feed.match_gen {
        feed.match_gen = actors.match_generation;
        let seats = actors.artificers.len();
        web::perf_event(
            "match",
            &format!("gen {} · {seats} artificers", feed.match_gen),
        );
    }
    let phase = actors.turn.as_ref().map(|t| t.phase);
    if phase != feed.phase {
        feed.phase = phase;
        if let Some(p) = phase {
            web::perf_event("phase", &format!("{p:?}"));
        }
    }
    let cast = actors.turn.as_ref().is_some_and(|t| t.cast_this_turn);
    if cast && !feed.cast {
        let spell = actors
            .active()
            .map_or(String::new(), |w| format!("{:?}", w.id));
        web::perf_event("cast", &spell);
    }
    feed.cast = cast;
    if let Some(l) = load {
        let blasts = l.blasts.wrapping_sub(feed.blasts);
        let ults = l.ultimate_blasts.wrapping_sub(feed.ultimate_blasts);
        if blasts > 0 {
            let detail = if ults > 0 {
                format!("{blasts} ({ults} Ultimate) · {} particles", l.particles)
            } else {
                format!("{blasts} · {} particles", l.particles)
            };
            web::perf_event("blast", &detail);
        }
        feed.blasts = l.blasts;
        feed.ultimate_blasts = l.ultimate_blasts;
    }
}

#[cfg(target_arch = "wasm32")]
mod web {
    use std::cell::Cell;

    use wasm_bindgen::JsCast;
    use wasm_bindgen::prelude::*;

    #[wasm_bindgen(module = "/src/lifecycle.js")]
    extern "C" {
        fn lifecycle_init(
            perf_enabled: bool,
            gpu_debug_enabled: bool,
            on_visible: &Closure<dyn FnMut()>,
            on_context_lost: &Closure<dyn FnMut()>,
            on_copy: &Closure<dyn FnMut(String)>,
            owns_seat: &Closure<dyn Fn() -> bool>,
        );
        fn lifecycle_set_state(wake_lock: bool, overlay_mode: u8, rejoin_ms: f64);
        #[allow(clippy::too_many_arguments)]
        fn lifecycle_update_perf(
            show_overlay: bool,
            fps: f32,
            frame_cpu_ms: f32,
            frame_dt_ms: f32,
            max_tick_ms: f32,
            wasm_mem_bytes: f64,
            light_on: bool,
            quality_src: &str,
            dpr: f32,
            canvas_w: u32,
            canvas_h: u32,
        );
        #[allow(clippy::too_many_arguments)]
        fn lifecycle_update_gpu_debug(
            native_dpr: f32,
            applied_dpr: f32,
            canvas_w: u32,
            canvas_h: u32,
            world_rt_w: u32,
            world_rt_h: u32,
            ppc: f32,
            fx_post: bool,
            fx_light: bool,
            fx_rain: bool,
            fx_vignette: bool,
            fx_grain: bool,
            show_stage: &str,
            blit_mode: &str,
            quality_tier: &str,
        );
        fn lifecycle_perf_event(kind: &str, detail: &str);
        #[allow(clippy::too_many_arguments)]
        fn lifecycle_perf_context(
            entities: u32,
            particles: u32,
            screen: &str,
            in_match: bool,
            relay: bool,
            frame_cpu_ms: f32,
            max_tick_ms: f32,
        );
        fn lifecycle_quality_load() -> i32;
        fn lifecycle_quality_save(light_on: bool);
        fn lifecycle_native_dpr() -> f32;
        fn lifecycle_apply_dpr_cap(target_dpr: f32);
        fn lifecycle_is_compact_viewport() -> bool;
        fn lifecycle_canvas_w() -> u32;
        fn lifecycle_canvas_h() -> u32;
    }

    thread_local! {
        static BECAME_VISIBLE: Cell<bool> = const { Cell::new(false) };
        static CONTEXT_LOST: Cell<bool> = const { Cell::new(false) };
    }

    pub fn init(perf_enabled: bool, gpu_debug_enabled: bool) {
        let on_visible = Closure::<dyn FnMut()>::new(|| {
            BECAME_VISIBLE.with(|f| f.set(true));
        });
        let on_lost = Closure::<dyn FnMut()>::new(|| {
            CONTEXT_LOST.with(|f| f.set(true));
        });
        let on_copy = Closure::<dyn FnMut(String)>::new(|text: String| {
            crate::clipboard::write_text(&text);
        });
        let owns_seat = Closure::<dyn Fn() -> bool>::new(crate::play::owns_saved_relay_seat);
        lifecycle_init(
            perf_enabled,
            gpu_debug_enabled,
            &on_visible,
            &on_lost,
            &on_copy,
            &owns_seat,
        );
        owns_seat.forget();
        on_visible.forget();
        on_lost.forget();
        on_copy.forget();
    }

    pub fn take_became_visible() -> bool {
        BECAME_VISIBLE.with(|f| f.replace(false))
    }

    pub fn perf_event(kind: &str, detail: &str) {
        lifecycle_perf_event(kind, detail);
    }

    pub fn perf_context(
        entities: u32,
        particles: u32,
        screen: &str,
        in_match: bool,
        relay: bool,
        frame_cpu_ms: f32,
        max_tick_ms: f32,
    ) {
        lifecycle_perf_context(
            entities,
            particles,
            screen,
            in_match,
            relay,
            frame_cpu_ms,
            max_tick_ms,
        );
    }

    pub fn set_state(wake_lock: bool, overlay_mode: u8, rejoin_ms: Option<u32>) {
        lifecycle_set_state(wake_lock, overlay_mode, rejoin_ms.map_or(-1., f64::from));
    }

    pub fn quality_load() -> Option<bool> {
        match lifecycle_quality_load() {
            0 => Some(false),
            1 => Some(true),
            _ => None,
        }
    }

    pub fn quality_save(light_on: bool) {
        lifecycle_quality_save(light_on);
    }

    pub fn native_dpr(_fallback: f32) -> f32 {
        lifecycle_native_dpr()
    }

    pub fn apply_dpr_cap(target_dpr: f32) {
        lifecycle_apply_dpr_cap(target_dpr);
    }

    pub fn is_compact_viewport() -> bool {
        lifecycle_is_compact_viewport()
    }

    fn wasm_memory_bytes() -> f64 {
        wasm_bindgen::memory()
            .dyn_into::<js_sys::WebAssembly::Memory>()
            .ok()
            .and_then(|m| m.buffer().dyn_into::<js_sys::ArrayBuffer>().ok())
            .map_or(0.0, |b| f64::from(b.byte_length()))
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_perf(
        show_overlay: bool,
        fps: f32,
        frame_cpu_ms: f32,
        frame_dt_ms: f32,
        max_tick_ms: f32,
        light_on: bool,
        quality_src: &str,
        dpr: f32,
        fallback_w: u32,
        fallback_h: u32,
    ) {
        let cw = lifecycle_canvas_w();
        let ch = lifecycle_canvas_h();
        let (w, h) = if cw > 0 && ch > 0 {
            (cw, ch)
        } else {
            (fallback_w, fallback_h)
        };
        lifecycle_update_perf(
            show_overlay,
            fps,
            frame_cpu_ms,
            frame_dt_ms,
            max_tick_ms,
            wasm_memory_bytes(),
            light_on,
            quality_src,
            dpr,
            w,
            h,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn update_gpu_debug(
        applied_dpr: f32,
        fallback_w: u32,
        fallback_h: u32,
        world_rt_w: u32,
        world_rt_h: u32,
        ppc: f32,
        fx: crate::config::Fx,
        show_stage: &str,
        blit_mode: &str,
        quality_tier: &str,
    ) {
        let cw = lifecycle_canvas_w();
        let ch = lifecycle_canvas_h();
        let (w, h) = if cw > 0 && ch > 0 {
            (cw, ch)
        } else {
            (fallback_w, fallback_h)
        };
        lifecycle_update_gpu_debug(
            lifecycle_native_dpr(),
            applied_dpr,
            w,
            h,
            world_rt_w,
            world_rt_h,
            ppc,
            fx.post(),
            fx.light,
            fx.rain,
            fx.vignette,
            fx.grain,
            show_stage,
            blit_mode,
            quality_tier,
        );
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod web {
    pub fn init(_perf_enabled: bool, _gpu_debug_enabled: bool) {}
    pub fn take_became_visible() -> bool {
        false
    }
    pub fn set_state(_wake_lock: bool, _overlay_mode: u8, _rejoin_ms: Option<u32>) {}
    pub fn perf_event(_kind: &str, _detail: &str) {}
    pub fn perf_context(
        _entities: u32,
        _particles: u32,
        _screen: &str,
        _in_match: bool,
        _relay: bool,
        _frame_cpu_ms: f32,
        _max_tick_ms: f32,
    ) {
    }
    pub fn quality_load() -> Option<bool> {
        None
    }
    pub fn quality_save(_light_on: bool) {}
    pub fn native_dpr(fallback: f32) -> f32 {
        fallback
    }
    pub fn apply_dpr_cap(_target_dpr: f32) {}
    pub fn is_compact_viewport() -> bool {
        false
    }
    #[allow(clippy::too_many_arguments)]
    pub fn update_perf(
        _show_overlay: bool,
        _fps: f32,
        _frame_cpu_ms: f32,
        _frame_dt_ms: f32,
        _max_tick_ms: f32,
        _light_on: bool,
        _quality_src: &str,
        _dpr: f32,
        _fallback_w: u32,
        _fallback_h: u32,
    ) {
    }
    #[allow(clippy::too_many_arguments)]
    pub fn update_gpu_debug(
        _applied_dpr: f32,
        _fallback_w: u32,
        _fallback_h: u32,
        _world_rt_w: u32,
        _world_rt_h: u32,
        _ppc: f32,
        _fx: crate::config::Fx,
        _show_stage: &str,
        _blit_mode: &str,
        _quality_tier: &str,
    ) {
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::play::SessionLifecycle;

    #[test]
    fn the_way_back_into_one_match_never_closes_later_than_once_known() {
        let first = RejoinEnd::next(None, 1_000, Some((7, 120_000)));
        assert_eq!(first, Some(RejoinEnd { of: 7, at: 121_000 }));
        // Two minutes in the background: the first frame still has the old tick.
        let back = RejoinEnd::next(first, 130_000, Some((7, 120_000)));
        assert_eq!(back, first);
        // Less time than thought is believed, and stays when the clock runs on.
        let sooner = RejoinEnd::next(back, 10_000, Some((7, 30_000)));
        assert_eq!(sooner.unwrap().at, 40_000);
        assert_eq!(RejoinEnd::next(sooner, 50_000, Some((7, 0))), sooner);
        // The next match has its own three minutes.
        let rematch = RejoinEnd::next(sooner, 60_000, Some((8, 180_000)));
        assert_eq!(rematch.unwrap().at, 240_000);
        assert_eq!(RejoinEnd::next(rematch, 61_000, None), None);
    }

    #[test]
    fn without_a_stored_seat_a_relay_match_has_no_way_back() {
        let online = SessionLifecycle {
            in_room: true,
            in_match: true,
            is_relay: true,
            welcomed: true,
            ..Default::default()
        };
        let watching = SessionLifecycle {
            watching: true,
            ..online
        };
        let lobby = SessionLifecycle {
            in_match: false,
            ..online
        };
        let asking = SessionLifecycle {
            welcomed: false,
            ..lobby
        };
        let local = SessionLifecycle {
            is_relay: false,
            ..online
        };
        for (info, owns_seat, mode) in [
            (online, true, 1),
            (online, false, 2),
            (watching, false, 0),
            (lobby, true, 1),
            (lobby, false, 0),
            (asking, true, 3),
            (asking, false, 0),
            (local, false, 2),
        ] {
            assert_eq!(
                overlay_mode(info, owns_seat, true),
                mode,
                "{info:?}, own seat {owns_seat}"
            );
        }
        assert_eq!(overlay_mode(Default::default(), false, false), 0);
    }

    #[test]
    fn dpr_cap_applies_in_compact_and_respects_explicit_override() {
        // Desktop: never capped.
        assert_eq!(target_dpr_override(None, false, 3.0), None);
        assert_eq!(target_dpr_override(None, false, 2.0), None);
        // Compact: capped at 2× when native DPR > 2.
        assert_eq!(target_dpr_override(None, true, 3.0), Some(2.0));
        assert_eq!(target_dpr_override(None, true, 2.625), Some(2.0));
        assert_eq!(target_dpr_override(None, true, 2.0), None);
        assert_eq!(target_dpr_override(None, true, 1.5), None);
        // Explicit `?dpr=` always overrides (clamped to 0.5..=4.0).
        assert_eq!(target_dpr_override(Some(3.0), true, 3.0), Some(3.0));
        assert_eq!(target_dpr_override(Some(1.0), false, 2.0), Some(1.0));
        assert_eq!(target_dpr_override(Some(0.1), true, 3.0), Some(0.5));
        assert_eq!(target_dpr_override(Some(9.0), true, 3.0), Some(4.0));
    }

    #[test]
    fn auto_quality_downgrades_slow_matches_and_keeps_fast_or_overridden() {
        // Fast match (60 fps = 16.6 ms): stays on full quality.
        let mut fast = AutoQuality::default();
        for _ in 0..300 {
            assert_eq!(fast.observe(1, 1.0 / 60.0, true, false), None);
        }
        assert!(!fast.downgraded_auto);

        // Slow match (30 fps = 33.3 ms > 20 ms): downgrades once after warm-up + 3 s window.
        let mut slow = AutoQuality::default();
        let mut triggered = None;
        for _ in 0..200 {
            if let Some(avg) = slow.observe(1, 1.0 / 30.0, true, false) {
                assert!(triggered.is_none(), "must trigger only once per match");
                triggered = Some(avg);
            }
        }
        let avg = triggered.expect("slow match must switch to light=0");
        assert!(avg > 30.0 && avg < 36.0, "unexpected avg {avg}");
        assert!(slow.downgraded_auto);

        // Explicit `?fx=` or `?light=` override: never downgrades even at 15 fps.
        let mut overridden = AutoQuality::default();
        for _ in 0..200 {
            assert_eq!(overridden.observe(1, 1.0 / 15.0, true, true), None);
        }
        assert!(!overridden.downgraded_auto);

        // Single huge tab-switch dt spike during an otherwise 60 fps match does not falsely trip.
        let mut spike = AutoQuality::default();
        assert_eq!(spike.observe(2, 1.0 / 60.0, true, false), None);
        // Warm-up frames.
        for _ in 0..35 {
            assert_eq!(spike.observe(2, 1.0 / 60.0, true, false), None);
        }
        // One 10-second background pause (clamped to 250 ms) among 180 normal 16.6 ms frames.
        assert_eq!(spike.observe(2, 10.0, true, false), None);
        for _ in 0..200 {
            assert_eq!(spike.observe(2, 1.0 / 60.0, true, false), None);
        }
        assert!(!spike.downgraded_auto);
    }

    #[test]
    fn p2p_compact_warning_exposed_only_in_compact_touch() {
        assert_eq!(p2p_compact_warning(ui::LayoutMode::Desktop), None);
        let msg = p2p_compact_warning(ui::LayoutMode::CompactTouch).unwrap();
        assert!(msg.contains("Relay"), "{msg}");
    }
}
