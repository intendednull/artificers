//! How to cast, said beside the player's own Artificer until this device has cast once.
//!
//! A new friend on a phone had a 20 second turn, tapped the arena, and nothing happened and
//! nothing said why. The line stands there on the player's turns; a tap that casts nothing makes
//! it jump. The first real cast ends it for good on this device. Drawing only: it never holds
//! the input or the turn.

mod stop;

use bevy::prelude::*;

use crate::camera::CameraRig;
use crate::game::{Actors, GameSet, SimClock, cell_to_world};
use crate::input::{InputGate, LocalInput};
use crate::pointer::Pointer;
use crate::respawn_pick::{clear_of, hud_panels, on_screen};

/// Device-local, like the control mode: never synced in profiles.
const STORAGE_KEY: &str = "artificers.has_cast.v1";
/// Set after the first Live Trial that was played to its end here.
pub(crate) const LIVE_DONE_KEY: &str = "artificers.live_done.v1";
/// Set after the first hit on somebody else.
const HIT_KEY: &str = "artificers.has_hit.v1";
/// A mouse click without holding casts at 1 to 10 power and lands at one's own feet. That is not
/// yet knowing how.
const LEARNED_POWER: u8 = 15;
/// The jump after a tap that cast nothing.
const JUMP_SECS: f32 = 0.9;
/// Above Artificers and projectiles.
const Z: f32 = 13.;

/// What casts, on this device and in this match.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Hand {
    /// Pull back on the arena and let go.
    Finger,
    /// Hold to charge, let go: a mouse button, or the key named here.
    Hold(Option<String>),
    /// A Live Trial click casts at once; power is the distance.
    Click(Option<String>),
}

fn words(hand: &Hand, pulling: bool) -> String {
    match hand {
        _ if pulling => "Let go to cast".into(),
        Hand::Finger => "Pull back anywhere,\nlet go to cast".into(),
        Hand::Hold(None) => "Aim, hold\nand let go".into(),
        Hand::Hold(Some(key)) => format!("Aim, hold {key}\nand let go"),
        Hand::Click(None) => "Aim and click\nto cast".into(),
        Hand::Click(Some(key)) => format!("Aim and press {key}\nto cast"),
    }
}

/// The lobby's measured tip for the first attack, short enough for the arena: the player had to remember
/// it from the lobby, and the angle is only shown while aiming. `None` for advice without a shot.
fn tip_words(spell: &str, tip: &str) -> Option<String> {
    if let Some(aim) = tip.strip_prefix("Try ") {
        Some(format!("{spell}: {aim}"))
    } else if let Some(aim) = tip.strip_prefix("Step in · ") {
        Some(format!("Step in, {spell}: {aim}"))
    } else {
        (tip == "Aim straight at them").then(|| format!("{spell}: straight at them"))
    }
}

/// The tip of one seat for one shortcut.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Tip {
    seat: sim::SeatId,
    slot: u8,
    text: String,
    /// Measured after a step towards the rival.
    step: bool,
}

/// Whether the tip holds: it is measured from the starting place, for the first cast.
#[derive(Default)]
struct FirstShot {
    /// The match.
    of: u64,
    /// Where everybody stood when it began.
    starts: Vec<(sim::SeatId, sim::Px)>,
    /// Who has cast since, whether a tip was on screen or not.
    cast: Vec<sim::SeatId>,
    /// Asked for once in a match.
    tip: Option<Option<Tip>>,
}

impl FirstShot {
    /// Settling on the ground is not a step.
    const SETTLE: i32 = 2;
    /// The longest step in that the tips are checked with (`opening_tips`: 26 ticks at one pixel each), and
    /// what the ground may rise or fall on the way.
    const STEP: i32 = 26 + Self::SETTLE;
    const SLOPE: i32 = 8;

    /// Every frame of a match, so that the first one gives the starting places.
    fn see(&mut self, generation: u64, seats: impl Iterator<Item = (sim::SeatId, sim::Px)>) {
        if self.of != generation {
            let starts: Vec<_> = seats.collect();
            if !starts.is_empty() {
                *self = Self {
                    of: generation,
                    starts,
                    ..default()
                };
            }
        }
    }

    fn cast(&mut self, seat: sim::SeatId) {
        if !self.cast.contains(&seat) {
            self.cast.push(seat);
        }
    }

    /// The tip for `seat`, with shortcut `armed` in hand, standing `at`.
    fn tip(
        &mut self,
        generation: u64,
        seat: sim::SeatId,
        armed: Option<u8>,
        at: sim::Px,
        fresh: impl FnOnce() -> Option<Tip>,
    ) -> Option<&str> {
        if self.of != generation || self.cast.contains(&seat) {
            return None;
        }
        let tip = self.tip.get_or_insert_with(fresh).as_ref()?;
        if tip.seat != seat || armed != Some(tip.slot) {
            return None;
        }
        let start = self.starts.iter().find(|(s, _)| *s == seat)?.1;
        let rival = self.starts.iter().find(|(s, _)| *s != seat)?.1;
        let forward = (at.x - start.x) * (rival.x - start.x).signum();
        let (furthest, slope) = if tip.step {
            (Self::STEP, Self::SLOPE)
        } else {
            (Self::SETTLE, Self::SETTLE)
        };
        let holds =
            (-Self::SETTLE..=furthest).contains(&forward) && (at.y - start.y).abs() <= slope;
        if !holds {
            // Coming back does not bring back the exact place.
            self.tip = Some(None);
            return None;
        }
        self.tip.as_ref()?.as_ref().map(|t| t.text.as_str())
    }
}

/// Font size in a window of `view`. A desktop screen is read from further away than a phone.
fn font_px(view: Vec2) -> f32 {
    (view.y / 30.).round().clamp(16., 36.)
}

/// Half the room `text` takes at font size `px`, in screen pixels.
fn half_size(text: &str, px: f32) -> Vec2 {
    let longest = text.lines().map(|l| l.chars().count()).max().unwrap_or(0);
    let lines = text.lines().count();
    Vec2::new(longest as f32 * 4.6, lines as f32 * 10.) * (px / 16.) + Vec2::new(6., 4.)
}

fn learned(hand: &Hand, power: u8) -> bool {
    !matches!(hand, Hand::Hold(_)) || power >= LEARNED_POWER
}

/// Where the line stands (centred, y up): over the own head and its YOU mark, or the nearest
/// place that covers no panel, nobody else, and none of `aim`: the player's own aim dots, in
/// world coordinates. `readout`: the angle and power are written over the head.
fn place(
    me: usize,
    actors: &Actors,
    rig: &CameraRig,
    half: Vec2,
    hud: &[Rect],
    aim: &[Rect],
    readout: bool,
) -> Vec2 {
    let at = |w: &sim::view::ArtificerView| {
        let cell = Vec2::new(w.pos.x as f32, w.pos.y as f32);
        (cell_to_world(cell, actors.size) - rig.center) * rig.ppc
    };
    let limit = (rig.view * 0.5 - half - 4.).max(Vec2::ZERO);
    let own = at(&actors.artificers[me]);
    // An Artificer with what is drawn over its head: name mark, health, statuses.
    let body = |p: Vec2| Rect {
        min: p - Vec2::new(12., 10.) * rig.ppc - half,
        max: p + Vec2::new(12., 40.) * rig.ppc + half,
    };
    let mut blocked = on_screen(hud, rig.view, half);
    blocked.extend(
        actors
            .artificers
            .iter()
            .filter(|w| w.alive)
            .map(|w| body(at(w))),
    );
    blocked.extend(aim.iter().map(|r| Rect {
        min: (r.min - rig.center) * rig.ppc - half - 3.,
        max: (r.max - rig.center) * rig.ppc + half + 3.,
    }));
    if readout {
        let at = crate::juice::aim_label_position(own, rig.view, rig.ppc);
        blocked.push(Rect::from_center_half_size(at, Vec2::new(60., 12.) + half));
    }
    let over = own + Vec2::Y * (40. * rig.ppc + half.y + 2.);
    clear_of(over.clamp(-limit, limit), limit, &blocked)
}

/// Neither an aim dot nor a part of the display is under a line of half size `half` at `at`.
fn still_free(at: Vec2, half: Vec2, rig: &CameraRig, aim: &[Rect], hud: &[Rect]) -> bool {
    let line = Rect::from_center_half_size(at, half);
    let dots = aim.iter().map(|r| Rect {
        min: (r.min - rig.center) * rig.ppc,
        max: (r.max - rig.center) * rig.ppc,
    });
    on_screen(hud, rig.view, Vec2::ZERO)
        .into_iter()
        .chain(dots)
        .all(|r| line.intersect(r).is_empty())
}

thread_local! {
    /// The line on screen and its window rectangle, for the game bridge.
    static SAID: std::cell::RefCell<Option<(String, Rect)>> = const { std::cell::RefCell::new(None) };
}

/// The line on screen and its window rectangle (browser walks look for it).
pub(crate) fn said() -> Option<(String, Rect)> {
    SAID.with(|s| s.borrow().clone())
}

/// Headless layouts have no world camera to place this line.
#[cfg(test)]
pub(crate) fn stage_hint(area: Option<Rect>) {
    SAID.with(|s| s.replace(area.map(|r| ("Pull back anywhere, let go to cast".into(), r))));
}

pub struct CastHintPlugin;

impl Plugin for CastHintPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<CastHint>().add_systems(
            Update,
            (
                // The tap is gone once `respawn_pick` has looked at it.
                notice_tap
                    .after(GameSet::Input)
                    .before(crate::respawn_pick::pick),
                // The damage strips reserve the current hint rectangle.
                say.after(GameSet::Camera).before(GameSet::Sprites),
                stop::show.after(say).before(GameSet::Sprites),
            ),
        );
    }
}

#[derive(Resource)]
struct CastHint {
    /// This device has cast.
    known: bool,
    /// This device has hit somebody.
    has_hit: bool,
    first: FirstShot,
    /// Seconds left of the jump.
    jump: f32,
    line: Option<Entity>,
    /// What `line` says, and its font size.
    text: (String, f32),
    /// Where it stood, and for which place of the player, view and words.
    stood: Option<((sim::Px, Vec2, f32, String), Vec2)>,
}

impl Default for CastHint {
    fn default() -> Self {
        CastHint {
            known: device_knows(STORAGE_KEY),
            has_hit: device_knows(HIT_KEY),
            first: default(),
            jump: 0.,
            line: None,
            text: default(),
            stood: None,
        }
    }
}

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.local_storage().ok()?
}

#[cfg(not(target_arch = "wasm32"))]
thread_local! {
    /// The desktop app keeps no device settings: what was learned holds until it closes.
    static LEARNED: std::cell::RefCell<Vec<&'static str>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether this device has got past what a hint explains.
pub(crate) fn device_knows(key: &'static str) -> bool {
    #[cfg(target_arch = "wasm32")]
    {
        storage().is_some_and(|s| s.get_item(key).is_ok_and(|v| v.is_some()))
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        LEARNED.with_borrow(|l| l.contains(&key))
    }
}

pub(crate) fn device_learns(key: &'static str) {
    #[cfg(target_arch = "wasm32")]
    if let Some(s) = storage() {
        let _ = s.set_item(key, "1");
    }
    #[cfg(not(target_arch = "wasm32"))]
    LEARNED.with_borrow_mut(|l| l.push(key));
}

/// The tip on the Attack card of the lobby this match came from. The card speaks for this device's own seat;
/// in the match that seat must hold exactly the spell the tip was measured with.
fn lobby_tip(books: &[sim::Spellbook]) -> Option<Tip> {
    crate::ui_view::core::with(|c| {
        let model = &c.shell.model;
        let attack = model.lobby_openers()?[0];
        let seat = model.room()?.seat?;
        let book = model.lobby_book()?;
        let spell = |b: &sim::Spellbook| b.slot(attack.slot).map(|(s, _)| s.0.clone());
        if spell(books.get(usize::from(seat.0))?) != spell(book) {
            return None;
        }
        let name = model.catalog().display_spell_name(book, attack.slot);
        Some(Tip {
            seat,
            slot: attack.slot,
            text: tip_words(&name, attack.tip)?,
            step: attack.tip.starts_with("Step in"),
        })
    })
}

fn notice_tap(mut hint: ResMut<CastHint>, pointer: Res<Pointer>, time: Res<Time>) {
    hint.jump = (hint.jump - time.delta_secs()).max(0.);
    if pointer.arena_tap.is_some() {
        hint.jump = JUMP_SECS;
    }
}

/// What casts here. `None` when the cast action has no input at all.
fn hand(pointer: &Pointer) -> Option<Hand> {
    let (touch, input) = crate::ui_view::core::with(|c| {
        let slots = c.shell.model.keybinds().slots(ui::keys::KeyAction::Cast);
        let mouse = slots.contains(&Some("mouse:0"));
        let key = slots.into_iter().flatten().next();
        (
            c.shell.model.layout() == ui::LayoutMode::CompactTouch,
            if mouse {
                Some(None)
            } else {
                key.map(|k| Some(ui::keys::short_input_label(k)))
            },
        )
    });
    if touch || pointer.touch_active() {
        return Some(Hand::Finger);
    }
    let key = input?;
    Some(if crate::play::live_match_running() {
        Hand::Click(key)
    } else {
        Hand::Hold(key)
    })
}

#[allow(clippy::too_many_arguments)]
fn say(
    mut commands: Commands,
    mut hint: ResMut<CastHint>,
    clock: Res<SimClock>,
    world: (Res<crate::scene::WorldSource>, Res<crate::scene::GameData>),
    actors: Res<Actors>,
    rig: Res<CameraRig>,
    pointer: Res<Pointer>,
    input: Res<LocalInput>,
    gate: Res<InputGate>,
    lab: Option<Res<crate::hub::Lab>>,
    paint: Option<Res<crate::paint::PaintState>>,
    fonts: Res<crate::fonts::Fonts>,
    window: Query<&Window, With<bevy::window::PrimaryWindow>>,
    frames: Query<
        (&bevy::ui::ComputedNode, &bevy::ui::UiGlobalTransform),
        With<crate::ui_view::roster::Frame>,
    >,
    // Reads `crate::play`'s thread-local match.
    _main: bevy::ecs::system::NonSendMarker,
) {
    // Damage often comes after the own turn, thus outside what follows.
    let hit = |e: &sim::SimEvent| {
        matches!(*e, sim::SimEvent::Damage { by: Some(by), artificer, .. }
            if actors.local_seat == Some(by)
                && actors.artificers.iter().any(|w| w.id == artificer && w.seat != Some(by)))
    };
    let in_match = actors.match_generation > 0
        && !lab.as_deref().is_some_and(crate::hub::Lab::active)
        && !crate::play::with_net(|n| n.practising()).unwrap_or(true);
    if !hint.has_hit && in_match && clock.frame_events.iter().any(hit) {
        hint.has_hit = true;
        device_learns(HIT_KEY);
    }
    if in_match && !hint.has_hit {
        let seats = |w: &sim::view::ArtificerView| Some((w.seat?, w.pos));
        hint.first.see(
            actors.match_generation,
            actors.artificers.iter().filter_map(seats),
        );
        for e in &clock.frame_events {
            if let sim::SimEvent::Cast { artificer, .. } = *e
                && let Some(seat) = actors
                    .artificers
                    .iter()
                    .find(|w| w.id == artificer)
                    .and_then(|w| w.seat)
            {
                hint.first.cast(seat);
            }
        }
    }
    let line = (!hint.known || !hint.has_hit)
        .then(|| -> Option<(String, Vec2)> {
            let hand = hand(&pointer)?;
            let own = |id| {
                actors.local_seat.is_some()
                    && actors
                        .artificers
                        .iter()
                        .any(|w| w.id == id && w.seat == actors.local_seat)
            };
            let playing = actors.match_generation > 0
                && !lab.as_deref().is_some_and(crate::hub::Lab::active)
                && crate::play::with_net(|n| n.human_turn()).unwrap_or(false);
            for e in &clock.frame_events {
                if let sim::SimEvent::Cast {
                    artificer, power, ..
                } = *e
                    && playing
                    && own(artificer)
                    && !hint.known
                    && learned(&hand, power)
                {
                    hint.known = true;
                    device_learns(STORAGE_KEY);
                    return None;
                }
            }
            let busy = gate.feedback_captured
                || paint.as_ref().is_some_and(|p| p.paint_mode)
                || crate::ui_view::core::with(|c| !c.shell.model.modals().is_empty());
            if !playing
                || busy
                || !input.spell_armed()
                || !crate::sprites::is_local_human_turn(&actors, true)
            {
                return None;
            }
            // In a Live Trial nobody's turn is on: the own Artificer is the one of this seat.
            let active = actors
                .turn
                .and_then(|t| t.active_seat)
                .is_some()
                .then_some(actors.active)
                .flatten();
            let me = active.or_else(|| {
                actors
                    .artificers
                    .iter()
                    .position(|w| w.alive && w.seat == actors.local_seat)
            })?;
            let pulling = input.charge().is_some();
            // Later the ground is no longer the one it was measured on.
            let first_round = actors.turn.is_none_or(|t| t.round <= 1);
            let tip = (in_match && first_round && !hint.has_hit)
                .then(|| {
                    let w = &actors.artificers[me];
                    let seat = w.seat?;
                    let (_, start) = hint.first.starts.iter().find(|(s, _)| *s != seat)?;
                    let rival = actors
                        .artificers
                        .iter()
                        .find(|a| a.alive && a.seat.is_some() && a.seat != Some(seat))?;
                    if !stop::still_there(*start, rival.pos) {
                        return None;
                    }
                    let fresh = || lobby_tip(&actors.books);
                    let (of, armed) = (actors.match_generation, input.armed_slot());
                    let tip = hint.first.tip(of, seat, armed, w.pos, fresh)?;
                    if tip.ends_with(": straight at them")
                        && !stop::clear(w.pos, rival.pos, &world.0, &world.1.tables)
                    {
                        return None;
                    }
                    Some(tip.to_owned())
                })
                .flatten();
            let how = (!hint.known).then(|| words(&hand, pulling));
            let text = [tip, how].into_iter().flatten().collect::<Vec<_>>();
            if text.is_empty() {
                return None;
            }
            let text = text.join("\n");
            let half = half_size(&text, font_px(rig.view));
            let aim = crate::juice::aim_runs();
            let scale = window.single().map_or(1., Window::scale_factor);
            // In a phone match the notice moves around this hint, never vice versa.
            let phone_match = in_match
                && crate::ui_view::core::with(|c| {
                    c.shell.model.layout() == ui::LayoutMode::CompactTouch
                });
            let mut hud = hud_panels(phone_match);
            hud.extend(crate::ui_view::roster::frames(frames.iter(), scale));
            let mut at = place(me, &actors, &rig, half, &hud, &aim, pulling);
            // The dots move with every step of the finger. The line stays where it is until
            // they reach it, or a part of the display does: on the first frame of a match there
            // is none yet.
            let own = actors.artificers[me].pos;
            if let Some((from, before)) = &hint.stood
                && *from == (own, rig.center, rig.ppc, text.clone())
                && still_free(*before, half, &rig, &aim, &hud)
            {
                at = *before;
            }
            hint.stood = Some(((own, rig.center, rig.ppc, text.clone()), at));
            Some((text, at))
        })
        .flatten();
    let Some((text, at)) = line else {
        SAID.with(|s| s.take());
        if let Some(e) = hint.line {
            commands.entity(e).insert(Visibility::Hidden);
        }
        return;
    };
    let text = (text, font_px(rig.view));
    if hint.text != text
        && let Some(e) = hint.line.take()
    {
        commands.entity(e).despawn();
    }
    let jump = hint.jump / JUMP_SECS;
    let e = *hint.line.get_or_insert_with(|| {
        let amber = Color::Srgba(Srgba::hex(crate::juice::AMBER).unwrap_or(Srgba::WHITE));
        crate::juice::spawn_text(
            &mut commands,
            &text.0,
            &fonts.body,
            text.1,
            amber,
            text.1 / 11.,
        )
        .0
    });
    commands.entity(e).insert((
        Transform::from_translation(at.round().extend(Z)).with_scale(Vec3::splat(1. + 0.35 * jump)),
        Visibility::Inherited,
    ));
    let middle = Vec2::new(rig.view.x / 2. + at.x, rig.view.y / 2. - at.y);
    let area = Rect::from_center_half_size(middle, half_size(&text.0, text.1));
    SAID.with(|s| s.replace(Some((text.0.clone(), area))));
    hint.text = text;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_shot_of_the_lobby_is_said_in_the_match_too() {
        let mut core = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
        crate::play::tests::quick_duel(&mut core, 0);
        crate::ui_view::core::with(|c| *c = core);
        // The first duel of every new player.
        let books = crate::play::with_net(|n| n.books().to_vec()).unwrap();
        let tip = lobby_tip(&books).unwrap();
        assert_eq!((tip.seat, tip.slot), (sim::SeatId(0), 0));
        assert_eq!(tip.text, "Ember Dart: straight at them");
        // The match has another spell there, or another player's book.
        let mut other = books.clone();
        other.swap(0, 1);
        assert_eq!(lobby_tip(&other), None);
        assert_eq!(lobby_tip(&[]), None);
        for (tip, said) in [
            ("Try 57° · 100%", Some("Firebomb: 57° · 100%")),
            ("Step in · 39° full", Some("Step in, Firebomb: 39° full")),
            ("Bank off a wall", None),
            ("Ignite a wagon", None),
        ] {
            assert_eq!(tip_words("Firebomb", tip).as_deref(), said);
        }
    }

    const START: sim::Px = sim::Px { x: 40, y: 163 };
    const AWAY: sim::Px = sim::Px { x: 60, y: 163 };
    const ME: sim::SeatId = sim::SeatId(0);
    const FRIEND: sim::SeatId = sim::SeatId(1);

    fn tip(text: &str) -> Option<Tip> {
        Some(Tip {
            seat: ME,
            slot: 2,
            text: text.into(),
            step: false,
        })
    }

    fn begun(generation: u64) -> FirstShot {
        let mut first = FirstShot::default();
        first.see(generation, [(ME, START), (FRIEND, AWAY)].into_iter());
        first
    }

    #[test]
    fn the_tip_stands_for_its_own_spell_and_seat_only() {
        let fresh = || tip("Firebomb: 57° · 100%");
        let mut first = begun(1);
        assert!(first.tip(1, ME, Some(2), START, fresh).is_some());
        for armed in [Some(0), Some(1), Some(3), None] {
            assert!(first.tip(1, ME, armed, START, fresh).is_none(), "{armed:?}");
        }
        assert!(
            first.tip(1, FRIEND, Some(2), AWAY, fresh).is_none(),
            "a second player on this device has a book of their own"
        );
        assert!(
            first
                .tip(1, ME, Some(2), START, || panic!("asked once"))
                .is_some(),
            "back at the spell"
        );
        assert!(
            first.tip(2, ME, Some(2), START, fresh).is_none(),
            "not seen yet"
        );
    }

    #[test]
    fn a_first_cast_uses_the_tip_up_even_before_it_was_drawn() {
        let fresh = || tip("Firebomb: 57° · 100%");
        let mut first = begun(1);
        first.cast(ME);
        first.see(1, [(ME, START), (FRIEND, AWAY)].into_iter());
        assert!(first.tip(1, ME, Some(2), START, fresh).is_none());
        // The next match brings it back, and a rival's cast doesn't use it up.
        first.see(2, [(ME, START), (FRIEND, AWAY)].into_iter());
        first.cast(FRIEND);
        assert!(first.tip(2, ME, Some(2), START, fresh).is_some());
        first.cast(ME);
        assert!(first.tip(2, ME, Some(2), START, fresh).is_none());
    }

    #[test]
    fn the_tip_holds_at_the_starting_place_only() {
        let fresh = || tip("Firebomb: 57° · 100%");
        let mut first = begun(1);
        let settled = sim::Px { x: 40, y: 165 };
        assert!(first.tip(1, ME, Some(2), settled, fresh).is_some());
        assert!(first.tip(1, ME, Some(2), AWAY, fresh).is_none());
        assert!(
            first.tip(1, ME, Some(2), START, fresh).is_none(),
            "gone is gone"
        );
        // Somebody pushed away before the tip could be drawn.
        assert!(begun(1).tip(1, ME, Some(2), AWAY, fresh).is_none());
        // A spell of the player's own that is called Step.
        let named = || tip("Step: 57° · 100%");
        assert!(begun(1).tip(1, ME, Some(2), AWAY, named).is_none());
    }

    #[test]
    fn a_step_in_ends_where_the_measured_step_ends() {
        let step = || tip("Step in, Firebomb: 39° full").map(|t| Tip { step: true, ..t });
        let stands = |x: i32, y: i32, left: bool| {
            let mut first = FirstShot::default();
            let rival = sim::Px {
                x: if left { 400 } else { 10 },
                y: 163,
            };
            let start = sim::Px { x: 200, y: 163 };
            first.see(1, [(ME, start), (FRIEND, rival)].into_iter());
            let at = sim::Px { x, y };
            first.tip(1, ME, Some(2), at, step).is_some()
        };
        for (x, y) in [(200, 163), (220, 160), (226, 163)] {
            assert!(stands(x, y, true), "{x} {y}");
            assert!(stands(400 - x, y, false), "{x} {y} from the right");
        }
        // Away from the rival, too far, and down from the ledge.
        for (x, y) in [(190, 163), (240, 163), (215, 190)] {
            assert!(!stands(x, y, true), "{x} {y}");
            assert!(!stands(400 - x, y, false), "{x} {y} from the right");
        }
    }

    #[test]
    fn a_second_player_on_this_device_never_gets_the_first_ones_tip() {
        let mut core = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
        crate::play::tests::quick_duel(&mut core, 0);
        let model = &mut core.shell.model;
        let ignis = model.lobby_book().unwrap().clone();
        let presets = &model.catalog().presets;
        let volta = presets.iter().find(|b| b.name == "Volta").unwrap().clone();
        let mut lobby = model.room().unwrap().lobby.clone();
        lobby.seats[0].owner = Some(proto::ConnId(2));
        lobby.seats[1].owner = lobby.seats[0].owner;
        lobby.seats[1].kind = proto::SeatKind::Human;
        lobby.seats[1].spellbook = Some(volta.clone());
        model.update(ui::UiAction::RoomJoined {
            lobby: Box::new(lobby),
            seat: Some(ME),
        });
        crate::ui_view::core::with(|c| *c = core);
        let fresh = || lobby_tip(&[ignis.clone(), volta.clone()]);
        let mut first = begun(1);
        assert_eq!(first.tip(1, FRIEND, Some(0), AWAY, fresh), None);
        let mine = first.tip(1, ME, Some(0), START, fresh);
        assert_eq!(mine, Some("Ember Dart: straight at them"));
    }

    #[test]
    fn no_tip_for_guests_or_for_a_changed_spell() {
        for watching in [false, true] {
            let mut core = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
            crate::play::tests::quick_duel(&mut core, 0);
            let model = &mut core.shell.model;
            let mut lobby = model.room().unwrap().lobby.clone();
            let mut book = model.lobby_book().unwrap().clone();
            if !watching {
                book.spells[0].0.clear();
                lobby.seats[0].spellbook = Some(book.clone());
            }
            model.update(ui::UiAction::RoomJoined {
                lobby: Box::new(lobby),
                seat: (!watching).then_some(ME),
            });
            crate::ui_view::core::with(|c| *c = core);
            assert_eq!(lobby_tip(&[book.clone(), book]), None);
        }
    }

    #[test]
    fn a_weak_click_is_not_yet_knowing_how() {
        assert!(!learned(&Hand::Hold(None), 8));
        assert!(learned(&Hand::Hold(None), LEARNED_POWER));
        assert!(learned(&Hand::Finger, 1));
        assert!(learned(&Hand::Click(None), 20));
    }

    fn at_home(x: i32, y: i32, seat: u8) -> sim::view::ArtificerView {
        let mut core = crate::ui_view::core::Core::with_mode(crate::play::Mode::Real);
        crate::play::tests::quick_duel(&mut core, 0);
        let mut w = crate::play::with_net(|n| n.sim().unwrap().artificers()[0]).unwrap();
        w.id = sim::ArtificerId(seat);
        w.seat = Some(sim::SeatId(seat));
        (w.pos.x, w.pos.y) = (x, y);
        w
    }

    #[test]
    fn the_line_never_covers_a_rival_the_player_or_the_controls() {
        // Phone and desktop, with the HUD as laid out there: roster, clock, pause, dock, pads.
        let phone = [
            Rect::new(10., 10., 130., 90.),
            Rect::new(300., 6., 500., 34.),
            Rect::new(740., 8., 792., 52.),
            Rect::new(190., 300., 610., 354.),
            Rect::new(690., 250., 790., 350.),
        ];
        let desktop = [
            Rect::new(45., 640., 1235., 708.),
            Rect::new(14., 14., 266., 298.),
            Rect::new(440., 8., 840., 46.),
        ];
        let me = at_home(0, 0, 0);
        for (view, ppc, hud) in [
            (Vec2::new(800., 360.), 1.25, &phone[..]),
            (Vec2::new(1280., 720.), 2., &desktop[..]),
        ] {
            let rig = CameraRig::for_test(Vec2::ZERO, ppc, view);
            for hand in [Hand::Finger, Hand::Hold(None), Hand::Click(None)] {
                let half = half_size(&words(&hand, false), font_px(view));
                // Everywhere on the map, with a rival at every distance beside and above.
                for (x, y) in (60..460)
                    .step_by(40)
                    .flat_map(|x| [80, 140, 200].map(|y| (x, y)))
                {
                    for (dx, dy) in [(20, 0), (-30, 0), (0, -45), (70, 10), (-90, -40)] {
                        let mut own = me;
                        (own.pos.x, own.pos.y) = (x, y);
                        let mut rival = me;
                        rival.id = sim::ArtificerId(1);
                        rival.seat = Some(sim::SeatId(1));
                        (rival.pos.x, rival.pos.y) = (x + dx, y + dy);
                        let mut actors = Actors::default();
                        actors.size = (512, 288);
                        actors.artificers = vec![own, rival];
                        // Dots of a flat, a steep and a backward shot, as they leave the body.
                        let from = cell_to_world(Vec2::new(x as f32, y as f32), actors.size);
                        let dir = [(1., 0.1), (0.3, 1.), (-0.8, 0.6)][(x / 40 + dx) as usize % 3];
                        let aim: Vec<Rect> = (1..7)
                            .map(|i| {
                                let p = from + Vec2::from(dir) * 14. * i as f32;
                                Rect::from_center_half_size(p, Vec2::splat(7.))
                            })
                            .collect();
                        let at = place(0, &actors, &rig, half, hud, &aim, true);
                        assert!(
                            still_free(at, half - 0.5, &rig, &aim, hud),
                            "{x},{y} over the aim"
                        );
                        let said = Rect::from_center_half_size(
                            Vec2::new(view.x / 2. + at.x, view.y / 2. - at.y),
                            half - 0.5,
                        );
                        let on_window = |p: Vec2| Vec2::new(view.x / 2. + p.x, view.y / 2. - p.y);
                        for w in &actors.artificers {
                            let c = Vec2::new(w.pos.x as f32, w.pos.y as f32);
                            let c = on_window(cell_to_world(c, actors.size) * ppc);
                            let body = Rect::from_center_half_size(c, Vec2::new(5., 8.) * ppc);
                            assert!(said.intersect(body).is_empty(), "{x},{y} {dx},{dy} {view}");
                        }
                        for r in hud {
                            assert!(said.intersect(*r).is_empty(), "{x},{y} over {r:?} {view}");
                        }
                        let window = Rect::from_corners(Vec2::ZERO, view);
                        assert!(window.contains(said.min) && window.contains(said.max));
                    }
                }
            }
        }
    }

    #[test]
    fn a_place_taken_before_the_display_was_there_is_given_up() {
        // Volcanic Forge at 1280 x 720: over the head of the left player is the list of players.
        let rig = CameraRig::for_test(Vec2::ZERO, 2., Vec2::new(1280., 720.));
        let half = half_size("Aim, hold\nand let go", 24.);
        let before = Vec2::new(-440., 270.);
        let list = [Rect::new(18., 6., 272., 128.)];
        assert!(still_free(before, half, &rig, &[], &[]));
        assert!(!still_free(before, half, &rig, &[], &list));
    }
}
