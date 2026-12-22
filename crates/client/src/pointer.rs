//! Unified pointer state: mouse and multi-touch, one per-finger role each (mobile spec §3.1, §7.5).
//!
//! Ownership rules:
//! - Mouse input is routed through [`Pointer::mouse`] so world input and the UI view share one
//!   source of truth (desktop mouse/keyboard behaviour stays identical).
//! - Each touch finger is hit-tested independently by its Bevy `touch.id()` (`u64`):
//!   - A touch on an enabled `Role::Hold` node enters [`TouchRole::HoldPad`] and emits
//!     `UiAction::Hold`, supporting slide-to-steer across adjacent pads (and simultaneous
//!     `hover + left/right` diagonal steering).
//!   - A touch on any other UI widget enters [`TouchRole::UiWidget`] (taps click, text inputs
//!     focus, editor canvases draw).
//!   - The first touch on open `canvas.hud.world` during local `Action` enters
//!     [`TouchRole::Slingshot`] (pull-back aim & power with 16 px cancel deadzone).
//!   - A second touch on `canvas.hud.world` aborts any active slingshot without casting and
//!     transitions both arena fingers into [`TouchRole::PinchPan`] for camera zoom & pan.
//!   - Holding a [`TouchRole::HoldPad`] finger with one thumb never blocks a slingshot, spell tap,
//!     or pinch gesture with the other thumb.

use std::collections::{BTreeMap, BTreeSet};

use bevy::prelude::*;
use ui::QaId;

/// Cancel deadzone radius for pull-back slingshot aim, in logical CSS pixels (mobile spec §3.3).
pub const SLINGSHOT_DEADZONE_PX: f32 = 16.0;
/// Full-power pull distance for slingshot aim, in logical CSS pixels (mobile spec §3.3).
pub const SLINGSHOT_MAX_PULL_PX: f32 = 120.0;
/// Slide-to-steer hit expansion around `Role::Hold` pads (CSS px) so rolling a thumb across the
/// 6 px gap between `hover` and `left`/`right` smoothly engages diagonal `HOVER | RIGHT/LEFT`.
pub const HOLD_SLIDE_MARGIN_PX: f32 = 8.0;

/// Floating virtual thumbstick outer travel radius `R`, in logical CSS px (Mob-Joystick).
pub const JOYSTICK_RADIUS_PX: f32 = 46.0;
/// Floating virtual thumbstick inner nub radius, in logical CSS px.
pub const JOYSTICK_NUB_RADIUS_PX: f32 = 18.0;
/// Horizontal deadzone as a fraction of [`JOYSTICK_RADIUS_PX`] (~10.1 CSS px).
pub const JOYSTICK_HORIZ_DEADZONE_FRAC: f32 = 0.22;
/// Upward hover threshold as a fraction of [`JOYSTICK_RADIUS_PX`] (~13.8 CSS px screen-up).
pub const JOYSTICK_HOVER_THRESHOLD_FRAC: f32 = 0.30;
/// Left-thumb capture zone width as a fraction of usable viewport width (~40%).
pub const JOYSTICK_ZONE_WIDTH_FRAC: f32 = 0.40;
/// Narrowed left-thumb joystick capture width fraction while `paint_mode` is active (~22% of
/// usable viewport width) so single-finger paint strokes around left-spawned Artificers are not
/// stolen by the floating joystick (Fix-MobilePaint P1-1).
pub const PAINT_JOYSTICK_ZONE_WIDTH_FRAC: f32 = 0.22;
/// Narrowed left-thumb joystick capture height fraction from the bottom while `paint_mode` is
/// active (~45% of usable viewport height).
pub const PAINT_JOYSTICK_ZONE_HEIGHT_FRAC: f32 = 0.45;
/// Clearance below top safe-area for the top-left roster & turn pill (CSS px).
pub const JOYSTICK_ZONE_TOP_CLEARANCE_PX: f32 = 64.0;

/// Desktop mouse snapshot routed through [`Pointer`].
#[derive(Clone, Copy, Debug, Default)]
pub struct MousePointer {
    pub pos: Option<Vec2>,
    pub left_just_pressed: bool,
    pub left_pressed: bool,
    pub left_just_released: bool,
    pub right_pressed: bool,
}

/// Per-finger ownership role (mobile spec §3.1, §7.5).
#[derive(Clone, Debug, PartialEq)]
pub enum TouchRole {
    /// Tapping / dragging a regular UI widget (button, select, text input, canvas editor, etc.).
    UiWidget,
    /// Holding one or more `Role::Hold` pads (`hold.hud.touch.left|right|hover`).
    HoldPad {
        /// Currently held QA id(s) owned by this finger.
        active: Vec<QaId>,
    },
    /// Left-thumb floating virtual analog joystick (`CompactTouch` default, Mob-Joystick).
    Joystick { anchor: Vec2, current: Vec2 },
    /// First open-arena finger during local `Action` phase: pull-back slingshot aim & power.
    Slingshot { anchor: Vec2, current: Vec2 },
    /// Open-arena finger participating in two-finger camera pinch-zoom and pan.
    PinchPan { last: Vec2 },
    /// Aborted gesture (e.g. cancelled slingshot); ignored until the finger lifts.
    Cancelled,
}

/// Live pull-back slingshot state read by `input.rs` and `juice.rs` (mobile spec §3.3).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlingshotState {
    /// Screen-space logical CSS px where the finger touched down.
    pub anchor: Vec2,
    /// Current screen-space logical CSS px of the finger.
    pub current: Vec2,
    /// Length of `anchor - current` in logical CSS px.
    pub pull_len: f32,
    /// True while `pull_len < SLINGSHOT_DEADZONE_PX`: releasing aborts without casting.
    pub in_deadzone: bool,
    /// World-space aim direction (y up, unit vector), when outside the deadzone.
    pub aim_dir: Option<Vec2>,
    /// Power fraction `0.05..=1.0`, when outside the deadzone.
    pub power_frac: Option<f32>,
}

/// One-frame slingshot cast release consumed by `input.rs`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SlingshotRelease {
    pub aim_dir: Vec2,
    pub power: u8,
}

/// One-frame two-finger pinch-zoom and pan delta in logical CSS px (mobile spec §3.4).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PinchDelta {
    /// Finger-distance ratio (`>1.0` zooms in, `<1.0` zooms out).
    pub zoom_ratio: f32,
    /// Midpoint movement in logical screen px (x right, y down).
    pub pan_px: Vec2,
    /// True while two arena fingers are actively pinching/panning this frame.
    pub active: bool,
}

impl Default for PinchDelta {
    fn default() -> Self {
        Self {
            zoom_ratio: 1.0,
            pan_px: Vec2::ZERO,
            active: false,
        }
    }
}

/// Live floating virtual thumbstick state read by `input.rs` and `ui_view/joystick.rs` (Mob-Joystick).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JoystickState {
    /// Clamped screen-space logical CSS px where the outer ring is anchored.
    pub anchor: Vec2,
    /// Clamped screen-space logical CSS px of the inner thumb nub (`|nub - anchor| <= JOYSTICK_RADIUS_PX`).
    pub nub: Vec2,
    /// Normalized stick deflection `[-1.0, 1.0]` (`x` right, `y` down, length `<= 1.0`).
    pub axis: Vec2,
    /// Digital `sim::buttons` bitmask (`LEFT`, `RIGHT`, `HOVER`) mapped from `axis`.
    pub buttons: u8,
}

/// Evaluates floating virtual thumbstick deflection `(current - anchor)` against
/// [`JOYSTICK_RADIUS_PX`] into a clamped nub position, normalized axis, and digital
/// `sim::buttons` bitmask (`LEFT`, `RIGHT`, `HOVER`).
///
/// Horizontal and upward hover thresholds are evaluated independently so diagonal up-left or
/// up-right pushes engage BOTH movement AND hover simultaneously.
pub fn eval_joystick(anchor: Vec2, current: Vec2) -> JoystickState {
    let raw = current - anchor;
    let len = raw.length();
    let clamped = if len > JOYSTICK_RADIUS_PX {
        raw * (JOYSTICK_RADIUS_PX / len)
    } else {
        raw
    };
    let axis = clamped / JOYSTICK_RADIUS_PX;
    let mut b = 0u8;
    if axis.x <= -JOYSTICK_HORIZ_DEADZONE_FRAC {
        b |= sim::buttons::LEFT;
    } else if axis.x >= JOYSTICK_HORIZ_DEADZONE_FRAC {
        b |= sim::buttons::RIGHT;
    }
    if axis.y <= -JOYSTICK_HOVER_THRESHOLD_FRAC {
        b |= sim::buttons::HOVER;
    }
    JoystickState {
        anchor,
        nub: anchor + clamped,
        axis,
        buttons: b,
    }
}

/// Left-thumb floating joystick capture zone in logical CSS px: spans the left ~40% of usable
/// width below the top HUD/roster bar and clear of safe-area insets. HUD buttons on higher
/// layers (e.g. spell dock) always win hit-testing before open-arena joystick capture.
pub fn joystick_zone(viewport: Vec2, safe_area: crate::shell::SafeAreaInsets) -> Rect {
    let usable_w = (viewport.x - safe_area.left - safe_area.right).max(320.0);
    let left = safe_area.left;
    let right = safe_area.left + usable_w * JOYSTICK_ZONE_WIDTH_FRAC;
    let top = safe_area.top + JOYSTICK_ZONE_TOP_CLEARANCE_PX;
    let bottom = (viewport.y - safe_area.bottom).max(top + 80.0);
    Rect::new(left, top, right, bottom)
}

/// Narrowed bottom-left floating joystick capture quadrant used while a `DeliveryKind::Paint`
/// spell is active (`paint_mode`), covering the resting joystick ring and bottom-left thumb zone
/// while leaving the arena around left-spawned Artificers open for single-finger painting.
pub fn paint_joystick_zone(viewport: Vec2, safe_area: crate::shell::SafeAreaInsets) -> Rect {
    let full = joystick_zone(viewport, safe_area);
    let usable_w = (viewport.x - safe_area.left - safe_area.right).max(320.0);
    let usable_h = (viewport.y - safe_area.top - safe_area.bottom).max(200.0);
    let rest = joystick_rest_center(viewport, safe_area);
    let ring_pad = JOYSTICK_RADIUS_PX + 12.0;
    let left = full.min.x;
    let right = (safe_area.left + usable_w * PAINT_JOYSTICK_ZONE_WIDTH_FRAC)
        .max(rest.x + ring_pad)
        .min(full.max.x);
    let bottom = full.max.y;
    let top = (bottom - usable_h * PAINT_JOYSTICK_ZONE_HEIGHT_FRAC)
        .min(rest.y - ring_pad)
        .max(full.min.y);
    Rect::new(left, top, right, bottom)
}

/// Clamps a floating joystick anchor so the outer ring + border never clip off-screen or into
/// notch/home-indicator safe-area insets.
pub fn clamp_joystick_anchor(
    pos: Vec2,
    viewport: Vec2,
    safe_area: crate::shell::SafeAreaInsets,
) -> Vec2 {
    let pad = JOYSTICK_RADIUS_PX + 8.0;
    let min_x = safe_area.left + pad;
    let max_x = (viewport.x - safe_area.right - pad).max(min_x);
    let min_y = safe_area.top + pad;
    let max_y = (viewport.y - safe_area.bottom - pad).max(min_y);
    Vec2::new(pos.x.clamp(min_x, max_x), pos.y.clamp(min_y, max_y))
}

/// Default bottom-left resting center of the subtle Runic Artifice joystick ring indicator.
/// Sits cleanly clear of safe-area insets and the bottom-center spell dock (`left: 124 px`).
pub fn joystick_rest_center(viewport: Vec2, safe_area: crate::shell::SafeAreaInsets) -> Vec2 {
    clamp_joystick_anchor(
        Vec2::new(safe_area.left + 64.0, viewport.y - safe_area.bottom - 62.0),
        viewport,
        safe_area,
    )
}

/// Evaluates pull-back slingshot geometry from screen-space logical `anchor` and `current`
/// positions (origin top-left, y down) into world-space aim (y up) and power fraction.
pub fn eval_slingshot(anchor: Vec2, current: Vec2) -> SlingshotState {
    let pull = anchor - current;
    let pull_len = pull.length();
    if pull_len < SLINGSHOT_DEADZONE_PX {
        return SlingshotState {
            anchor,
            current,
            pull_len,
            in_deadzone: true,
            aim_dir: None,
            power_frac: None,
        };
    }
    // Screen space is y-down; world space is y-up. Pulling back-left aims forward-right-up.
    let world_pull = Vec2::new(pull.x, -pull.y);
    let aim_dir = world_pull.normalize_or(Vec2::X);
    let span = (SLINGSHOT_MAX_PULL_PX - SLINGSHOT_DEADZONE_PX).max(1.0);
    let power_frac = ((pull_len - SLINGSHOT_DEADZONE_PX) / span).clamp(0.05, 1.0);
    SlingshotState {
        anchor,
        current,
        pull_len,
        in_deadzone: false,
        aim_dir: Some(aim_dir),
        power_frac: Some(power_frac),
    }
}

/// Converts a slingshot power fraction (`0.05..=1.0`) to a sim cast power (`1..=100`).
pub fn slingshot_power_u8(power_frac: f32) -> u8 {
    (power_frac * 100.0).round().clamp(1.0, 100.0) as u8
}

/// Evaluates two-finger pinch-zoom ratio and midpoint pan delta from previous and current
/// logical screen positions of two fingers.
pub fn eval_pinch(prev_a: Vec2, prev_b: Vec2, cur_a: Vec2, cur_b: Vec2) -> PinchDelta {
    let prev_mid = (prev_a + prev_b) * 0.5;
    let cur_mid = (cur_a + cur_b) * 0.5;
    let prev_dist = prev_a.distance(prev_b);
    let cur_dist = cur_a.distance(cur_b);
    let zoom_ratio = if prev_dist > 8.0 && cur_dist > 8.0 {
        (cur_dist / prev_dist).clamp(0.5, 2.0)
    } else {
        1.0
    };
    PinchDelta {
        zoom_ratio,
        pan_px: cur_mid - prev_mid,
        active: true,
    }
}

/// Selects the active `Role::Hold` pad id(s) under `pos` during slide-to-steer.
///
/// Direct rect hits always count; when sliding inside the 6 px gutter between pads, rects are
/// expanded by [`HOLD_SLIDE_MARGIN_PX`] so rolling a thumb up-right engages `hover + right`
/// seamlessly. Opposing horizontal pads (`left` + `right`) are never engaged together — the
/// closer horizontal centre wins.
pub fn resolve_hold_pads(pos: Vec2, pads: &[(Rect, QaId)]) -> Vec<QaId> {
    let mut hits: Vec<(Rect, QaId)> = Vec::new();
    for (r, id) in pads {
        let expanded = Rect::from_corners(
            r.min - Vec2::splat(HOLD_SLIDE_MARGIN_PX),
            r.max + Vec2::splat(HOLD_SLIDE_MARGIN_PX),
        );
        if expanded.contains(pos) {
            hits.push((*r, id.clone()));
        }
    }
    // Never hold both left and right simultaneously when straddling their vertical seam.
    let left_idx = hits
        .iter()
        .position(|(_, id)| id.as_str() == "hold.hud.touch.left");
    let right_idx = hits
        .iter()
        .position(|(_, id)| id.as_str() == "hold.hud.touch.right");
    if let (Some(li), Some(ri)) = (left_idx, right_idx) {
        let dl = (pos.x - hits[li].0.center().x).abs();
        let dr = (pos.x - hits[ri].0.center().x).abs();
        let drop_idx = if dl <= dr { ri } else { li };
        hits.remove(drop_idx);
    }
    hits.into_iter().map(|(_, id)| id).collect()
}

/// Unified pointer state shared by the world input, the camera, the juice preview and the UI view.
#[derive(Resource, Default, Debug)]
pub struct Pointer {
    /// Mouse snapshot updated each frame in `PreUpdate` (or `Update` if headless).
    pub mouse: MousePointer,
    /// Active touch fingers keyed by Bevy `Touch::id()`.
    pub touches: BTreeMap<u64, TouchRole>,
    /// True if any touch event occurred on this frame (suppresses synthetic compatibility mouse).
    pub had_touch_this_frame: bool,
    /// Remaining frames to ignore synthetic browser mouse events after a touch ends.
    touch_mouse_guard: u8,
    /// Live floating virtual joystick state while the left thumb is engaged (Mob-Joystick).
    pub joystick: Option<JoystickState>,
    /// Live slingshot state when an arena finger is currently pulling back.
    pub slingshot: Option<SlingshotState>,
    /// One-frame slingshot cast release emitted when a pull ends outside the deadzone.
    pub slingshot_release: Option<SlingshotRelease>,
    /// One-frame two-finger pinch-zoom/pan delta for `camera.rs`.
    pub pinch: PinchDelta,
    /// One-frame request to re-engage `CameraRig::follow` (e.g. tapping a roster card).
    pub refollow_camera: bool,
    /// One-frame still tap on the open arena by a finger that was not a slingshot, in logical
    /// CSS px (Live Trial respawn pick, `respawn_pick.rs`).
    pub arena_tap: Option<Vec2>,
    /// `buttons::HOVER` for the frame in which a finger on the hover pad or the joystick lifted,
    /// so one that came and went within a frame still jumps.
    pub hover_tap: u8,
}

impl Pointer {
    /// Updates [`Pointer::mouse`] from Bevy's window cursor and mouse button resources.
    pub fn sync_mouse(&mut self, pos: Option<Vec2>, mouse: &ButtonInput<MouseButton>) {
        self.mouse = MousePointer {
            pos,
            left_just_pressed: mouse.just_pressed(MouseButton::Left),
            left_pressed: mouse.pressed(MouseButton::Left),
            left_just_released: mouse.just_released(MouseButton::Left),
            right_pressed: mouse.pressed(MouseButton::Right),
        };
    }

    /// Resets per-frame one-shot deltas at the start of `PreUpdate` input processing.
    pub fn begin_frame(&mut self) {
        self.had_touch_this_frame = false;
        self.slingshot_release = None;
        self.arena_tap = None;
        self.hover_tap = 0;
        self.pinch = PinchDelta::default();
        self.touch_mouse_guard = self.touch_mouse_guard.saturating_sub(1);
    }

    /// Records that touch input was seen on this frame, guarding against synthetic mouse events.
    pub fn note_touch_activity(&mut self) {
        self.had_touch_this_frame = true;
        // Guard for ~40 frames (~660 ms at 60 fps) so delayed browser compatibility mouse events
        // after `touchend` never double-click buttons or leak into desktop mouse aim.
        self.touch_mouse_guard = 40;
    }

    /// True while any touch finger is active or within the post-touch compatibility mouse guard.
    pub fn touch_active(&self) -> bool {
        !self.touches.is_empty() || self.had_touch_this_frame || self.touch_mouse_guard > 0
    }

    /// Returns the count of fingers currently assigned to arena gestures (`Slingshot` or `PinchPan`).
    pub fn arena_finger_count(&self) -> usize {
        self.touches
            .values()
            .filter(|r| matches!(r, TouchRole::Slingshot { .. } | TouchRole::PinchPan { .. }))
            .count()
    }

    /// Transitions any active arena finger (`Slingshot`) into `PinchPan` without firing a cast,
    /// called when a second finger touches `canvas.hud.world` (mobile spec §3.3 item 7).
    pub fn promote_slingshot_to_pinch(&mut self) {
        for role in self.touches.values_mut() {
            if let TouchRole::Slingshot { current, .. } = *role {
                *role = TouchRole::PinchPan { last: current };
            }
        }
        self.slingshot = None;
        self.slingshot_release = None;
    }

    /// Aborts any active slingshot cleanly without casting (e.g. `btn.hud.touch.cancel_cast`,
    /// modal opened, turn ended, window blurred).
    pub fn abort_slingshot(&mut self) {
        for role in self.touches.values_mut() {
            if matches!(role, TouchRole::Slingshot { .. }) {
                *role = TouchRole::Cancelled;
            }
        }
        self.slingshot = None;
        self.slingshot_release = None;
    }

    /// Returns `true` if any active touch finger currently owns the floating virtual joystick.
    pub fn has_joystick_finger(&self) -> bool {
        self.touches
            .values()
            .any(|r| matches!(r, TouchRole::Joystick { .. }))
    }

    /// Digital `sim::buttons` bitmask (`LEFT`, `RIGHT`, `HOVER`) from the active floating joystick.
    pub fn joystick_buttons(&self) -> u8 {
        self.joystick.map_or(0, |j| j.buttons)
    }

    /// A finger that had `role` lifted at `pos`.
    pub fn note_lift(&mut self, role: &TouchRole, pos: Vec2) {
        let bits = match role {
            TouchRole::HoldPad { active } => {
                let hover = ui::ids::HOLD_HUD_TOUCH_HOVER.id();
                if active.contains(&hover) {
                    sim::buttons::HOVER
                } else {
                    0
                }
            }
            TouchRole::Joystick { anchor, .. } => eval_joystick(*anchor, pos).buttons,
            _ => 0,
        };
        self.hover_tap |= bits & sim::buttons::HOVER;
    }

    /// Recomputes [`Pointer::joystick`] from the active `TouchRole::Joystick` finger (if any).
    pub fn refresh_joystick(&mut self) {
        self.joystick = self.touches.values().find_map(|r| match *r {
            TouchRole::Joystick { anchor, current } => Some(eval_joystick(anchor, current)),
            _ => None,
        });
    }

    /// During `paint_mode`, reclassifies any newly pressed `TouchRole::Joystick` finger whose
    /// touchdown fell outside [`paint_joystick_zone`] into an arena paint (`Slingshot`) or
    /// two-finger `PinchPan` gesture. Already-engaged joystick fingers are never stolen even if
    /// dragged outside the bottom-left corner. Returns `true` if any finger was reclassified.
    pub fn reclassify_paint_joystick_touches(
        &mut self,
        viewport: Vec2,
        safe_area: crate::shell::SafeAreaInsets,
        mut is_just_pressed: impl FnMut(u64) -> bool,
    ) -> bool {
        let narrow = paint_joystick_zone(viewport, safe_area);
        let steal: Vec<(u64, Vec2)> = self
            .touches
            .iter()
            .filter_map(|(&tid, role)| match *role {
                TouchRole::Joystick { current, .. }
                    if is_just_pressed(tid) && !narrow.contains(current) =>
                {
                    Some((tid, current))
                }
                _ => None,
            })
            .collect();
        if steal.is_empty() {
            return false;
        }
        for (tid, pos) in steal {
            match self.arena_finger_count() {
                0 => {
                    self.touches.insert(
                        tid,
                        TouchRole::Slingshot {
                            anchor: pos,
                            current: pos,
                        },
                    );
                }
                1 => {
                    self.promote_slingshot_to_pinch();
                    self.touches.insert(tid, TouchRole::PinchPan { last: pos });
                }
                _ => {
                    self.touches.insert(tid, TouchRole::Cancelled);
                }
            }
        }
        self.refresh_joystick();
        self.refresh_slingshot();
        true
    }

    /// Releases any active floating joystick finger immediately (e.g. off-turn, modal open, blur,
    /// layout/mode switch) and clears movement/hover outputs.
    pub fn release_joystick(&mut self) {
        for role in self.touches.values_mut() {
            if matches!(role, TouchRole::Joystick { .. }) {
                *role = TouchRole::Cancelled;
            }
        }
        self.joystick = None;
    }

    /// Recomputes [`Pointer::slingshot`] from the active `TouchRole::Slingshot` finger (if any).
    pub fn refresh_slingshot(&mut self) {
        self.slingshot = self.touches.values().find_map(|r| match *r {
            TouchRole::Slingshot { anchor, current } => Some(eval_slingshot(anchor, current)),
            _ => None,
        });
    }

    /// Consumes the one-frame slingshot cast release, if any.
    pub fn take_slingshot_release(&mut self) -> Option<SlingshotRelease> {
        self.slingshot_release.take()
    }

    /// Consumes the one-frame camera refollow request, if any.
    pub fn take_refollow_camera(&mut self) -> bool {
        std::mem::take(&mut self.refollow_camera)
    }

    /// Returns the union of all `Role::Hold` QA ids currently held by any `HoldPad` finger.
    pub fn held_pad_ids(&self) -> BTreeSet<QaId> {
        let mut out = BTreeSet::new();
        for role in self.touches.values() {
            if let TouchRole::HoldPad { active } = role {
                for id in active {
                    out.insert(id.clone());
                }
            }
        }
        out
    }

    /// Releases every active `HoldPad` finger and returns the QA ids that were held (so the caller
    /// can emit `UiAction::Hold { id, down: false }` for each).
    pub fn release_all_holds(&mut self) -> Vec<QaId> {
        let held = self.held_pad_ids();
        for role in self.touches.values_mut() {
            if let TouchRole::HoldPad { active } = role {
                active.clear();
                *role = TouchRole::Cancelled;
            }
        }
        held.into_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slingshot_deadzone_and_power_curve() {
        let anchor = Vec2::new(400.0, 200.0);
        // Inside 16 px deadzone -> cancels.
        let inside = eval_slingshot(anchor, anchor + Vec2::new(-10.0, 8.0));
        assert!(inside.in_deadzone);
        assert!(inside.aim_dir.is_none());
        assert!(inside.power_frac.is_none());

        // Pull back-left and slightly down on screen -> aims forward-right and up in world coords.
        let active = eval_slingshot(anchor, anchor + Vec2::new(-68.0, 0.0));
        assert!(!active.in_deadzone);
        let dir = active.aim_dir.unwrap();
        assert!((dir.x - 1.0).abs() < 1e-4 && dir.y.abs() < 1e-4);
        // (68 - 16) / 104 = 0.50 -> power 50.
        assert!((active.power_frac.unwrap() - 0.5).abs() < 1e-4);
        assert_eq!(slingshot_power_u8(active.power_frac.unwrap()), 50);

        // Pulling straight down on screen -> aims straight up in world (y = +1).
        let up = eval_slingshot(anchor, anchor + Vec2::new(0.0, 120.0));
        assert_eq!(up.aim_dir, Some(Vec2::Y));
        assert_eq!(slingshot_power_u8(up.power_frac.unwrap()), 100);

        // Pulling beyond 120 px clamps to 100%.
        let over = eval_slingshot(anchor, anchor + Vec2::new(-250.0, 0.0));
        assert_eq!(over.power_frac, Some(1.0));
        assert_eq!(slingshot_power_u8(1.0), 100);
    }

    #[test]
    fn second_arena_finger_aborts_slingshot_into_pinch() {
        let mut p = Pointer::default();
        p.touches.insert(
            1,
            TouchRole::Slingshot {
                anchor: Vec2::new(300.0, 200.0),
                current: Vec2::new(240.0, 220.0),
            },
        );
        p.refresh_slingshot();
        assert!(p.slingshot.is_some());
        assert_eq!(p.arena_finger_count(), 1);

        // Second finger lands on arena: slingshot aborts without firing and becomes PinchPan.
        p.promote_slingshot_to_pinch();
        p.touches.insert(
            2,
            TouchRole::PinchPan {
                last: Vec2::new(500.0, 220.0),
            },
        );
        assert!(p.slingshot.is_none());
        assert!(p.slingshot_release.is_none());
        assert_eq!(p.arena_finger_count(), 2);
        assert!(matches!(
            p.touches.get(&1),
            Some(TouchRole::PinchPan { .. })
        ));

        // Spread both fingers from 260 px apart to 390 px apart (+1.5x zoom) and pan right by 10 px.
        let delta = eval_pinch(
            Vec2::new(240.0, 220.0),
            Vec2::new(500.0, 220.0),
            Vec2::new(185.0, 220.0),
            Vec2::new(575.0, 220.0),
        );
        assert!(delta.active);
        assert!((delta.zoom_ratio - 1.5).abs() < 1e-4);
        assert!((delta.pan_px.x - 10.0).abs() < 1e-4);
        assert!(delta.pan_px.y.abs() < 1e-4);
    }

    #[test]
    fn slide_to_steer_supports_diagonal_hover_and_prevents_left_right_conflict() {
        let id_hover = ui::ids::FixedId("hold.hud.touch.hover").id();
        let id_left = ui::ids::FixedId("hold.hud.touch.left").id();
        let id_right = ui::ids::FixedId("hold.hud.touch.right").id();
        let pads = vec![
            (Rect::new(37.0, 276.0, 93.0, 322.0), id_hover.clone()),
            (Rect::new(10.0, 328.0, 62.0, 380.0), id_left.clone()),
            (Rect::new(68.0, 328.0, 120.0, 380.0), id_right.clone()),
        ];

        // Dead center of right pad -> only right.
        assert_eq!(
            resolve_hold_pads(Vec2::new(105.0, 360.0), &pads),
            vec![id_right.clone()]
        );
        // Rolling thumb into the upper-right seam between hover and right -> BOTH hover & right!
        let diag = resolve_hold_pads(Vec2::new(85.0, 325.0), &pads);
        assert!(diag.contains(&id_hover));
        assert!(diag.contains(&id_right));
        assert!(!diag.contains(&id_left));
        // Straddling seam between left and right -> only closer horizontal pad wins (never both).
        let seam = resolve_hold_pads(Vec2::new(66.0, 360.0), &pads);
        assert_eq!(seam, vec![id_right.clone()]);
        // Far outside -> empty (releases all).
        assert!(resolve_hold_pads(Vec2::new(300.0, 100.0), &pads).is_empty());
    }

    #[test]
    fn hold_pad_and_slingshot_coexist_independently() {
        let id_right = ui::ids::FixedId("hold.hud.touch.right").id();
        let mut p = Pointer::default();
        // Left thumb holds right pad.
        p.touches.insert(
            10,
            TouchRole::HoldPad {
                active: vec![id_right.clone()],
            },
        );
        // Right thumb starts slingshot on arena.
        p.touches.insert(
            20,
            TouchRole::Slingshot {
                anchor: Vec2::new(500.0, 200.0),
                current: Vec2::new(420.0, 200.0),
            },
        );
        p.refresh_slingshot();
        assert!(p.slingshot.is_some());
        assert!(p.held_pad_ids().contains(&id_right));

        // Aborting slingshot does not release left thumb's hold.
        p.abort_slingshot();
        assert!(p.slingshot.is_none());
        assert!(p.held_pad_ids().contains(&id_right));

        // Releasing all holds returns the held ids cleanly.
        let released = p.release_all_holds();
        assert_eq!(released, vec![id_right]);
        assert!(p.held_pad_ids().is_empty());
    }

    #[test]
    fn joystick_deadzone_cardinals_and_simultaneous_diagonal_hover() {
        let anchor = Vec2::new(100.0, 260.0);

        // Center and small deflections inside 0.22 * R (~10.1 px) -> neutral (0 bits).
        assert_eq!(eval_joystick(anchor, anchor).buttons, 0);
        assert_eq!(
            eval_joystick(anchor, anchor + Vec2::new(8.0, -10.0)).buttons,
            0
        );
        assert_eq!(
            eval_joystick(anchor, anchor + Vec2::new(-8.0, 12.0)).buttons,
            0
        );

        // Pure left & pure right (no accidental hover).
        let left = eval_joystick(anchor, anchor + Vec2::new(-24.0, 0.0));
        assert_eq!(left.buttons, sim::buttons::LEFT);
        let right = eval_joystick(anchor, anchor + Vec2::new(24.0, 0.0));
        assert_eq!(right.buttons, sim::buttons::RIGHT);

        // Pure up (screen-up is negative y, >= 0.30 * R ~= 13.8 px) -> hover only.
        let up = eval_joystick(anchor, anchor + Vec2::new(0.0, -20.0));
        assert_eq!(up.buttons, sim::buttons::HOVER);

        // Pure down -> neutral (0 bits, never triggers hover or crouch).
        let down = eval_joystick(anchor, anchor + Vec2::new(0.0, 40.0));
        assert_eq!(down.buttons, 0);

        // Crucial: diagonal up-left activates BOTH LEFT and HOVER simultaneously!
        let up_left = eval_joystick(anchor, anchor + Vec2::new(-30.0, -30.0));
        assert_eq!(up_left.buttons, sim::buttons::LEFT | sim::buttons::HOVER);

        // Crucial: diagonal up-right activates BOTH RIGHT and HOVER simultaneously!
        let up_right = eval_joystick(anchor, anchor + Vec2::new(30.0, -30.0));
        assert_eq!(up_right.buttons, sim::buttons::RIGHT | sim::buttons::HOVER);
    }

    #[test]
    fn joystick_clamps_nub_radius_and_respects_long_drag_angle() {
        let anchor = Vec2::new(120.0, 250.0);
        // Far diagonal drag clamps nub onto radius R circle and keeps BOTH RIGHT & HOVER.
        let far_diag = eval_joystick(anchor, anchor + Vec2::new(140.0, -140.0));
        assert!((far_diag.nub.distance(anchor) - JOYSTICK_RADIUS_PX).abs() < 1e-3);
        assert!((far_diag.axis.length() - 1.0).abs() < 1e-3);
        assert_eq!(far_diag.buttons, sim::buttons::RIGHT | sim::buttons::HOVER);

        // Far nearly-horizontal drag (120 px right, 12 px up -> ~5.7 deg) stays RIGHT only
        // so players dragging hard sideways don't accidentally burn jetpack fuel.
        let far_horiz = eval_joystick(anchor, anchor + Vec2::new(120.0, -12.0));
        assert!((far_horiz.nub.distance(anchor) - JOYSTICK_RADIUS_PX).abs() < 1e-3);
        assert_eq!(far_horiz.buttons, sim::buttons::RIGHT);
    }

    #[test]
    fn joystick_zone_and_anchor_clamp_respect_safe_area() {
        let vp = Vec2::new(844.0, 390.0);
        let sa = crate::shell::SafeAreaInsets {
            top: 0.0,
            right: 44.0,
            bottom: 20.0,
            left: 44.0,
        };
        let z = joystick_zone(vp, sa);
        assert!(z.contains(Vec2::new(100.0, 260.0)));
        assert!(!z.contains(Vec2::new(480.0, 260.0))); // right playfield belongs to slingshot
        assert!(!z.contains(Vec2::new(100.0, 20.0))); // top roster clearance

        // Touching right at bottom-left bezel clamps anchor cleanly inside safe-area bounds.
        let clamped = clamp_joystick_anchor(Vec2::new(10.0, 385.0), vp, sa);
        assert!(clamped.x - JOYSTICK_RADIUS_PX >= sa.left);
        assert!(clamped.y + JOYSTICK_RADIUS_PX <= vp.y - sa.bottom);

        // Resting center sits cleanly inside safe-area bounds and left of the 124 px dock margin.
        let rest = joystick_rest_center(vp, sa);
        assert!(rest.x - JOYSTICK_RADIUS_PX >= sa.left);
        assert!(rest.x + JOYSTICK_RADIUS_PX < sa.left + 124.0);
        assert!(rest.y + JOYSTICK_RADIUS_PX <= vp.y - sa.bottom);
    }

    #[test]
    fn joystick_coexists_with_slingshot_and_resets_cleanly_on_release() {
        let mut p = Pointer::default();
        // Left thumb owns joystick diagonally up-right.
        p.touches.insert(
            1,
            TouchRole::Joystick {
                anchor: Vec2::new(90.0, 260.0),
                current: Vec2::new(126.0, 224.0),
            },
        );
        // Right thumb simultaneously owns slingshot on right playfield.
        p.touches.insert(
            2,
            TouchRole::Slingshot {
                anchor: Vec2::new(560.0, 200.0),
                current: Vec2::new(490.0, 220.0),
            },
        );
        p.refresh_joystick();
        p.refresh_slingshot();
        assert!(p.has_joystick_finger());
        assert_eq!(p.arena_finger_count(), 1);
        assert_eq!(
            p.joystick_buttons(),
            sim::buttons::RIGHT | sim::buttons::HOVER
        );
        assert!(p.slingshot.is_some());

        // Aborting slingshot leaves joystick active.
        p.abort_slingshot();
        assert!(p.slingshot.is_none());
        assert_eq!(
            p.joystick_buttons(),
            sim::buttons::RIGHT | sim::buttons::HOVER
        );

        // Touchcancel / focus-loss release clears joystick immediately.
        p.release_joystick();
        assert!(!p.has_joystick_finger());
        assert!(p.joystick.is_none());
        assert_eq!(p.joystick_buttons(), 0);
    }

    #[test]
    fn paint_joystick_zone_narrows_to_bottom_left_and_supports_two_thumb_paint() {
        let sa = crate::shell::SafeAreaInsets::default();
        for vp in [Vec2::new(844.0, 390.0), Vec2::new(800.0, 360.0)] {
            let full = joystick_zone(vp, sa);
            let narrow = paint_joystick_zone(vp, sa);
            let rest = joystick_rest_center(vp, sa);

            // Narrowed zone stays strictly inside full zone and covers resting ring + bottom-left thumb.
            assert!(narrow.max.x < full.max.x);
            assert!(narrow.min.y > full.min.y);
            assert!(narrow.contains(rest));
            assert!(narrow.contains(Vec2::new(vp.x * 0.16, vp.y * 0.64)));

            // Seat 0 spawn area on left-side maps (~270..285, ~165..175) is in the full 40% zone
            // for normal projectile spells, but OUTSIDE the narrowed paint joystick zone!
            let seat0 = Vec2::new(vp.x * 0.33, vp.y * 0.45);
            assert!(full.contains(seat0));
            assert!(!narrow.contains(seat0));
        }

        // Single-finger touch near Seat 0 during paint_mode gets reclassified from Joystick -> Slingshot.
        let vp = Vec2::new(844.0, 390.0);
        let seat0_pos = Vec2::new(280.0, 175.0);
        let mut p = Pointer::default();
        p.touches.insert(
            1,
            TouchRole::Joystick {
                anchor: clamp_joystick_anchor(seat0_pos, vp, sa),
                current: seat0_pos,
            },
        );
        p.refresh_joystick();
        assert!(p.has_joystick_finger());

        let changed = p.reclassify_paint_joystick_touches(vp, sa, |tid| tid == 1);
        assert!(changed);
        assert!(!p.has_joystick_finger());
        assert!(p.joystick.is_none());
        assert!(matches!(
            p.touches.get(&1),
            Some(TouchRole::Slingshot { current, .. }) if *current == seat0_pos
        ));

        // Meanwhile, a 2nd finger landing inside the bottom-left joystick corner stays Joystick
        // and drives movement while finger 1 paints!
        let rest = joystick_rest_center(vp, sa);
        p.touches.insert(
            2,
            TouchRole::Joystick {
                anchor: rest,
                current: rest + Vec2::new(30.0, -30.0),
            },
        );
        p.refresh_joystick();
        let changed_2 = p.reclassify_paint_joystick_touches(vp, sa, |tid| tid == 2);
        assert!(!changed_2, "bottom-left corner touch must remain Joystick");
        assert!(p.has_joystick_finger());
        assert_eq!(
            p.joystick_buttons(),
            sim::buttons::RIGHT | sim::buttons::HOVER
        );
        assert_eq!(p.arena_finger_count(), 1);

        // An already-engaged joystick finger dragged upward outside the narrow zone is NOT stolen.
        p.touches.insert(
            2,
            TouchRole::Joystick {
                anchor: rest,
                current: Vec2::new(80.0, 140.0),
            },
        );
        assert!(
            !p.reclassify_paint_joystick_touches(vp, sa, |_| false),
            "existing joystick finger dragged out of corner must not be stolen"
        );
        assert!(p.has_joystick_finger());
    }
}
