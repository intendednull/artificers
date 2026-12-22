//! Live Trial input between rendered frames (`docs/handoff/live-netcode-options.md` §6).
//!
//! The frame path samples keys and clicks once per rendered frame, so on a slow device a press
//! waits up to a whole frame before it leaves (48 ms median at 10 fps, 78 ms at 7 fps on a
//! loopback relay). The browser delivers input events and timers between frames, on a main
//! thread that is mostly idle, so this path sends from there instead:
//!
//! - a movement key going down or up sends the new buttons at once;
//! - a click of the Cast button on the open arena casts at once, through the UI model's checks;
//! - a 60 Hz timer refreshes held buttons on time, so a slow device's held movement does not
//!   lapse when its frames come slower than the room holds a seat's last controls.
//!
//! The rules that keep the two paths from disagreeing:
//!
//! - **One act source.** An early click goes through [`crate::ui_view::try_world_click`] into
//!   the one pending act (`m.pending`), and [`took_click`] stops the frame path from casting
//!   the same click again.
//! - **The frame decides what is open.** [`publish`] copies, every frame, whether a Live Trial
//!   runs with the local Artificer standing, whether keys and the pointer reach the world
//!   ([`InputGate`]), the HUD hit list and the camera. Early input acts only inside that.
//! - **Anything else hands over.** A key that is not a movement binding, a click it does not
//!   take, a touch, focus in a text field, blur, a hidden page or a cancelled pointer closes
//!   this path until the next frame publishes again: whatever that input opens is the frame
//!   path's to see.
//! - **Same bindings.** Keys and buttons are read through the player's remappable bindings.
//! - **Same sending rules.** Early sends go through the seat's own `SentControls`, as the
//!   frame's samples do: only changes, acts and due refreshes leave (`Net::early_live`).

// The browser feeds this path (`web` below); natively only tests drive it.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::cell::RefCell;

use bevy::prelude::*;
use sim::buttons;
use ui::{KeyAction, KeyBinds};

use crate::camera::CameraRig;
use crate::game::{Actors, cell_to_world};
use crate::input::{InputGate, LocalInput, live_click};
use crate::pointer::Pointer;
use crate::ui_view::input::HitList;

thread_local! {
    static EARLY: RefCell<Early> = RefCell::new(Early::default());
}

/// What the last frame allowed, refreshed by [`publish`].
#[derive(Default)]
struct Frame {
    /// A Live Trial runs and the local Artificer stands: the frame path would cast now.
    live: bool,
    /// Keys reach the world (no text field, modal or report has them).
    keys: bool,
    /// The pointer may reach the world (no modal, report or touch), before hit-testing.
    pointer: bool,
    hits: HitList,
    camera: Option<Camera>,
    size: (u16, u16),
    /// Where the local Artificer casts from, in world cells.
    me: Option<Vec2>,
    /// Movement bits held by touch pads and the joystick.
    touch_bits: u8,
}

#[derive(Clone, Copy)]
struct Camera {
    center: Vec2,
    ppc: f32,
    view: Vec2,
}

impl Camera {
    fn rig(self) -> CameraRig {
        CameraRig::from_view(self.center, self.ppc, self.view)
    }
}

/// A click the early path takes: the cell for the UI model, and the aim and power to cast with.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Click {
    pub cell: (i32, i32),
    pub aim: Option<u16>,
    pub power: u8,
}

#[derive(Default)]
pub(crate) struct Early {
    frame: Frame,
    /// DOM key codes held now (cleared on blur and when the page hides).
    held: Vec<String>,
    /// A movement key went down or up since the last frame.
    edged: bool,
    /// Something this path does not handle happened since the last frame.
    closed: bool,
    /// An early click cast since the last frame.
    took_click: bool,
}

/// The movement bits a DOM key code drives under `binds`.
fn move_bit(binds: &KeyBinds, code: &str) -> u8 {
    [
        (KeyAction::MoveLeft, buttons::LEFT),
        (KeyAction::MoveRight, buttons::RIGHT),
        (KeyAction::Hover, buttons::HOVER),
        (KeyAction::Down, buttons::DOWN),
    ]
    .into_iter()
    .filter(|(a, _)| binds.matches_key(*a, code))
    .fold(0, |acc, (_, bit)| acc | bit)
}

impl Early {
    /// The buttons to send now: the frame's, or the held keys' once a key has moved.
    fn buttons(&self, binds: &KeyBinds, frame_buttons: u8) -> u8 {
        if !self.edged {
            return frame_buttons;
        }
        let keys = self.held.iter().fold(0, |b, c| b | move_bit(binds, c));
        keys | self.frame.touch_bits | (frame_buttons & buttons::CHARGE)
    }

    /// A key went down or up. Returns the buttons to send at once, if this path takes it.
    pub(crate) fn key(
        &mut self,
        binds: &KeyBinds,
        code: &str,
        down: bool,
        repeat: bool,
        typing: bool,
        frame_buttons: u8,
    ) -> Option<u8> {
        if down && !self.held.iter().any(|c| c == code) {
            self.held.push(code.to_owned());
        } else if !down {
            self.held.retain(|c| c != code);
        }
        if repeat {
            return None;
        }
        if typing {
            self.closed = true;
        }
        if self.closed || !self.frame.live || !self.frame.keys {
            return None;
        }
        if move_bit(binds, code) == 0 {
            // A spell key, Escape, a menu key: the frame path reads it, and what it opens.
            self.closed |= down;
            return None;
        }
        self.edged = true;
        Some(self.buttons(binds, frame_buttons))
    }

    /// A pointer went down at `p` (window logical px). Returns the click to cast, if this path
    /// takes it.
    pub(crate) fn pointer_down(
        &mut self,
        binds: &KeyBinds,
        p: Vec2,
        button: i16,
        mouse: bool,
    ) -> Option<Click> {
        let f = &self.frame;
        let take = mouse
            && !self.closed
            && f.live
            && f.pointer
            && u8::try_from(button).is_ok_and(|b| binds.matches_mouse(KeyAction::Cast, b))
            && !f.hits.blocks_world(p);
        let camera = f.camera.filter(|_| take);
        let Some(camera) = camera else {
            self.closed = true;
            return None;
        };
        let rig = camera.rig();
        let cell = rig.screen_to_cell(p, f.size).map_or((0, 0), |c| (c.x, c.y));
        let (aim, power) = live_click(rig.screen_to_world(p), f.me);
        Some(Click { cell, aim, power })
    }

    /// The UI model took the click: the frame path must not cast it again.
    pub(crate) fn mark_click(&mut self) {
        self.took_click = true;
    }

    /// The early path could not finish what it took; the frame path has it.
    pub(crate) fn close(&mut self) {
        self.closed = true;
    }

    /// Focus left the page, the page hid, or a pointer was cancelled: nothing is held any more
    /// as far as this path knows, and the frame path takes over until the next frame.
    pub(crate) fn release_all(&mut self) {
        self.held.clear();
        self.closed = true;
    }

    /// The 60 Hz timer: the buttons to offer for a refresh, if open (`SentControls` decides).
    pub(crate) fn tick(&self, binds: &KeyBinds, frame_buttons: u8) -> Option<u8> {
        (!self.closed && self.frame.live && self.frame.keys)
            .then(|| self.buttons(binds, frame_buttons))
    }

    fn publish(&mut self, frame: Frame) {
        self.frame = frame;
        self.edged = false;
        self.closed = false;
        self.took_click = false;
    }
}

/// Whether the early path cast a click since the last frame (`input.rs` reads it before
/// casting a click of its own).
pub(crate) fn took_click() -> bool {
    EARLY.with(|e| e.try_borrow().is_ok_and(|e| e.took_click))
}

/// Tests: a frame publishes with a Live Trial open (keys and pointer reach the world), or
/// with `live: false`.
#[cfg(test)]
pub(crate) fn test_publish(live: bool) {
    EARLY.with(|e| e.borrow_mut().publish(Frame::test(live)));
}

/// Tests: the early path cast a click (what the browser glue does after the UI model took it).
#[cfg(test)]
pub(crate) fn test_mark_click() {
    EARLY.with(|e| e.borrow_mut().mark_click());
}

pub struct EarlyInputPlugin;

impl Plugin for EarlyInputPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            publish
                .after(crate::input::read_input)
                .in_set(crate::game::GameSet::Input),
        );
        #[cfg(target_arch = "wasm32")]
        web::install();
    }
}

/// Copies what the frame allows for the next stretch between frames.
#[allow(clippy::too_many_arguments)]
fn publish(
    gate: Res<InputGate>,
    input: Res<LocalInput>,
    pointer: Res<Pointer>,
    rig: Option<Res<CameraRig>>,
    actors: Res<Actors>,
    hits: Option<Res<HitList>>,
    paint: Option<Res<crate::paint::PaintState>>,
    lab: Option<Res<crate::hub::Lab>>,
    _main: bevy::ecs::system::NonSendMarker,
) {
    let in_lab = lab.as_deref().is_some_and(crate::hub::Lab::active);
    let paint_mode = paint.as_deref().is_some_and(|p| p.paint_mode);
    let human_turn = crate::play::with_net(|n| n.human_turn()).unwrap_or(false);
    let live = !in_lab
        && !paint_mode
        && hits.is_some()
        && crate::play::live_match_running()
        && crate::sprites::is_local_human_turn(&actors, human_turn);
    let frame = Frame {
        live,
        keys: !gate.keys_captured,
        pointer: !gate.world_blocked && !pointer.touch_active() && pointer.slingshot.is_none(),
        // Only a running Live Trial needs the hit list (menus have long ones).
        hits: HitList(
            hits.filter(|_| live)
                .map(|h| h.0.clone())
                .unwrap_or_default(),
        ),
        camera: rig.map(|r| Camera {
            center: r.center,
            ppc: r.ppc,
            view: r.view,
        }),
        size: actors.size,
        me: actors
            .active()
            .map(|w| actors.launch(w))
            .map(|at| cell_to_world(Vec2::new(at.x as f32, at.y as f32), actors.size)),
        touch_bits: input.touch_bits,
    };
    EARLY.with(|e| {
        if let Ok(mut e) = e.try_borrow_mut() {
            e.publish(frame);
        }
    });
}

/// The browser half: listeners and a timer that feed [`Early`] and send through the net.
#[cfg(target_arch = "wasm32")]
mod web {
    use bevy::prelude::Vec2;
    use wasm_bindgen::prelude::*;

    use super::EARLY;
    use crate::play::live::EarlyInput;

    #[wasm_bindgen(module = "/src/early_input.js")]
    extern "C" {
        fn early_install(
            on_key: &Closure<dyn FnMut(String, bool, bool, bool)>,
            on_pointer: &Closure<dyn FnMut(f32, f32, i16, bool)>,
            on_release: &Closure<dyn FnMut()>,
            on_tick: &Closure<dyn FnMut()>,
        );
    }

    /// The player's bindings, unless the UI core is busy (an event inside a frame).
    fn binds<R>(f: impl FnOnce(&ui::KeyBinds) -> R) -> Option<R> {
        crate::ui_view::core::try_with(|c| f(c.shell.model.keybinds()))
    }

    fn send(buttons: u8, aim: u16, power: Option<u8>) {
        crate::play::try_with_net(|n| {
            n.early_live(
                None,
                EarlyInput {
                    buttons,
                    aim,
                    power,
                },
            )
        });
    }

    fn on_key(code: String, down: bool, repeat: bool, typing: bool) {
        let Some((frame_buttons, aim)) = crate::play::try_human_aim(None) else {
            return;
        };
        let b = binds(|binds| {
            EARLY.with(|e| {
                let mut e = e.try_borrow_mut().ok()?;
                e.key(binds, &code, down, repeat, typing, frame_buttons)
            })
        })
        .flatten();
        if let Some(b) = b {
            send(b, aim, None);
        }
    }

    fn on_pointer(x: f32, y: f32, button: i16, mouse: bool) {
        let click = binds(|binds| {
            EARLY.with(|e| {
                let mut e = e.try_borrow_mut().ok()?;
                e.pointer_down(binds, Vec2::new(x, y), button, mouse)
            })
        })
        .flatten();
        let Some(click) = click else {
            return;
        };
        let close = || {
            EARLY.with(|e| {
                if let Ok(mut e) = e.try_borrow_mut() {
                    e.close();
                }
            });
        };
        // The UI model checks the cast (cooldown, standing) and queues it as the one act.
        if !crate::ui_view::try_world_click(click.cell.0, click.cell.1) {
            close();
            return;
        }
        EARLY.with(|e| {
            if let Ok(mut e) = e.try_borrow_mut() {
                e.mark_click();
            }
        });
        let Some((frame_buttons, aim)) = crate::play::try_human_aim(click.aim) else {
            close();
            return;
        };
        let buttons = binds(|binds| {
            EARLY.with(|e| {
                e.try_borrow()
                    .map_or(frame_buttons, |e| e.buttons(binds, frame_buttons))
            })
        })
        .unwrap_or(frame_buttons);
        send(buttons, aim, Some(click.power));
    }

    fn on_release() {
        EARLY.with(|e| {
            if let Ok(mut e) = e.try_borrow_mut() {
                e.release_all();
            }
        });
    }

    fn on_tick() {
        let Some((frame_buttons, aim)) = crate::play::try_human_aim(None) else {
            return;
        };
        let b = binds(|binds| {
            EARLY.with(|e| {
                e.try_borrow()
                    .ok()
                    .and_then(|e| e.tick(binds, frame_buttons))
            })
        })
        .flatten();
        if let Some(b) = b {
            send(b, aim, None);
        }
    }

    pub(super) fn install() {
        let k = Closure::<dyn FnMut(String, bool, bool, bool)>::new(on_key);
        let p = Closure::<dyn FnMut(f32, f32, i16, bool)>::new(on_pointer);
        let r = Closure::<dyn FnMut()>::new(on_release);
        let t = Closure::<dyn FnMut()>::new(on_tick);
        early_install(&k, &p, &r, &t);
        k.forget();
        p.forget();
        r.forget();
        t.forget();
    }
}

#[cfg(test)]
impl Frame {
    /// A 800×400 view of a 400×200 arena at 2 px a cell, the Artificer at its centre.
    fn test(live: bool) -> Frame {
        Frame {
            live,
            keys: true,
            pointer: true,
            hits: HitList::default(),
            camera: Some(Camera {
                center: Vec2::ZERO,
                ppc: 2.0,
                view: Vec2::new(800.0, 400.0),
            }),
            size: (400, 200),
            me: Some(Vec2::ZERO),
            touch_bits: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_view::view::Hit;

    fn open() -> Early {
        let mut e = Early::default();
        e.publish(Frame::test(true));
        e
    }

    #[test]
    fn movement_keys_send_at_once_through_the_players_bindings() {
        let mut binds = KeyBinds::defaults();
        let mut e = open();
        assert_eq!(
            e.key(&binds, "KeyA", true, false, false, 0),
            Some(buttons::LEFT)
        );
        assert_eq!(
            e.key(&binds, "KeyD", true, false, false, buttons::LEFT),
            Some(buttons::LEFT | buttons::RIGHT)
        );
        assert_eq!(
            e.key(&binds, "KeyA", false, false, false, 0),
            Some(buttons::RIGHT)
        );
        assert_eq!(
            e.key(&binds, "KeyD", true, true, false, 0),
            None,
            "auto-repeat sends nothing"
        );
        // Held: the timer keeps sending what the keys hold, not the stale frame.
        assert_eq!(e.tick(&binds, buttons::LEFT), Some(buttons::RIGHT));
        e.publish(Frame::test(true));
        assert_eq!(
            e.tick(&binds, buttons::RIGHT),
            Some(buttons::RIGHT),
            "a frame decides again"
        );

        // Rebound: J moves left, A no longer does (and so hands over to the frame path).
        binds
            .rebind(KeyAction::MoveLeft, 0, "key:KeyJ".into())
            .unwrap();
        let mut e = open();
        assert_eq!(
            e.key(&binds, "KeyJ", true, false, false, 0),
            Some(buttons::LEFT)
        );
        let mut e = open();
        assert_eq!(e.key(&binds, "KeyA", true, false, false, 0), None);
    }

    #[test]
    fn typing_another_key_or_losing_focus_hands_over_until_the_next_frame() {
        let binds = KeyBinds::defaults();
        // Typing in a text field (a Feedback report during a match): A and D move nothing.
        let mut e = open();
        assert_eq!(e.key(&binds, "KeyA", true, false, true, 0), None);
        assert_eq!(
            e.key(&binds, "KeyD", true, false, false, 0),
            None,
            "closed until a frame"
        );
        // The frame says keys are captured (a modal, a focused field): nothing either.
        let mut e = Early::default();
        e.publish(Frame {
            keys: false,
            ..Frame::test(true)
        });
        assert_eq!(e.key(&binds, "KeyA", true, false, false, 0), None);
        assert_eq!(e.tick(&binds, 0), None);
        // A spell key or Escape: the frame path reads it and whatever it opens.
        let mut e = open();
        assert_eq!(e.key(&binds, "Escape", true, false, false, 0), None);
        assert_eq!(e.key(&binds, "KeyA", true, false, false, 0), None);
        assert!(
            e.pointer_down(&binds, Vec2::new(500.0, 200.0), 0, true)
                .is_none()
        );
        e.publish(Frame::test(true));
        assert_eq!(
            e.key(&binds, "KeyD", true, false, false, 0),
            Some(buttons::LEFT | buttons::RIGHT)
        );
        // Blur: nothing is held any more, and the frame path takes over.
        e.release_all();
        assert_eq!(e.tick(&binds, 0), None);
        e.publish(Frame::test(true));
        assert_eq!(
            e.key(&binds, "KeyW", true, false, false, 0),
            Some(buttons::HOVER)
        );
        // No Live Trial, or the local Artificer is down or picking: nothing.
        let mut e = Early::default();
        e.publish(Frame::test(false));
        assert_eq!(e.key(&binds, "KeyA", true, false, false, 0), None);
        assert!(
            e.pointer_down(&binds, Vec2::new(500.0, 200.0), 0, true)
                .is_none()
        );
    }

    #[test]
    fn a_cast_click_on_the_open_arena_carries_the_frame_paths_aim_and_power() {
        let binds = KeyBinds::defaults();
        // 100 px right of centre is 50 cells right of the Artificer: aim right, 20 + 80 × 50/180.
        let mut e = open();
        let c = e
            .pointer_down(&binds, Vec2::new(500.0, 200.0), 0, true)
            .unwrap();
        assert_eq!(c.aim, Some(0));
        assert_eq!(c.power, crate::input::live_click_power(50.0));
        assert_eq!(c.cell, (250, 100));
        assert!(!e.took_click, "taken only once the UI model accepts it");
        // Touch stays on the frame path; so does a button not bound to Cast.
        assert!(
            open()
                .pointer_down(&binds, Vec2::new(500.0, 200.0), 0, false)
                .is_none()
        );
        assert!(
            open()
                .pointer_down(&binds, Vec2::new(500.0, 200.0), 1, true)
                .is_none()
        );
        // A modal, a report or the HUD under the pointer: the UI has it.
        let mut e = Early::default();
        e.publish(Frame {
            pointer: false,
            ..Frame::test(true)
        });
        assert!(
            e.pointer_down(&binds, Vec2::new(500.0, 200.0), 0, true)
                .is_none()
        );
        let mut e = Early::default();
        let hud = Rect::new(450.0, 150.0, 550.0, 250.0);
        let world = Rect::new(0.0, 0.0, 800.0, 400.0);
        e.publish(Frame {
            hits: HitList(vec![
                (world, 0, Hit::Node(ui::ids::CANVAS_HUD_WORLD.id())),
                (hud, 1, Hit::Node(ui::ids::BTN_HUD_PAUSE.id())),
            ]),
            ..Frame::test(true)
        });
        assert!(
            e.pointer_down(&binds, Vec2::new(500.0, 200.0), 0, true)
                .is_none()
        );
        e.publish(Frame {
            hits: HitList(vec![
                (world, 0, Hit::Node(ui::ids::CANVAS_HUD_WORLD.id())),
                (hud, 1, Hit::Node(ui::ids::BTN_HUD_PAUSE.id())),
            ]),
            ..Frame::test(true)
        });
        assert!(
            e.pointer_down(&binds, Vec2::new(200.0, 200.0), 0, true)
                .is_some(),
            "the open arena beside the HUD"
        );
    }
}
