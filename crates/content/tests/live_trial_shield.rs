//! Live Trial spawn shield against a real instant Line (`lives-spec.md` §2: on placement
//! `invuln = 120`, damage is ignored while it counts down, casting ends it).
//!
//! A Line resolves its hit inside the caster's input, before anything else in the tick. The
//! victim gets its shield the honest way: it walks off a ledge, rings out, and is placed back
//! by the fallback. The attacker then fires a Line at it on a chosen tick after placement.
//! Every case runs with both seat arrangements and with the whole timeline shifted by
//! 60 ticks, so the attacker's input is applied both before and after the victim's.

use std::sync::Arc;

use sim::{
    Act, ArtificerId, Level, MatId, MatchConfig, MatchInit, MatchMode, ModuleRef, SeatId, SeatInit,
    Sim, SimEvent, Spellbook, Tables, TeamId, TickInput, TombstoneMask, WindPreset, buttons,
};

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn mat(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).expect(name) as u8)
}

/// One recipe in slot 0, every other shortcut blank.
fn book(t: &Tables, text: &str) -> Spellbook {
    let mut book = t.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    for id in text.split_whitespace() {
        book.spells[0].0.push(ModuleRef {
            module: t.modules.iter().position(|m| m.id == id).expect(id) as u8,
            material: None,
        });
    }
    book
}

const W: u16 = 512;
const H: u16 = 288;
const FLOOR: std::ops::Range<u16> = 120..320;

/// A stone ledge over an open abyss: off the ledge is a ring-out.
fn ledge(t: &Tables, attacker_x: u16, victim_x: u16, attacker_seat: usize) -> Level {
    let mut lv = Level::flat(W, H);
    // `Level::flat` has a solid bottom row. Open it everywhere but under the ledge.
    lv.cells.fill(MatId::AIR);
    for y in 260..H {
        let m = if y == H - 1 {
            mat(t, "Bedrock")
        } else {
            mat(t, "Stone")
        };
        for x in FLOOR {
            lv.cells[usize::from(y) * usize::from(W) + usize::from(x)] = m;
        }
    }
    let mut spawns = vec![(victim_x, 250); 2];
    spawns[attacker_seat] = (attacker_x, 250);
    lv.spawns = spawns;
    lv
}

struct Outcome {
    victim_hp_lost: u16,
    victim_damage_events: usize,
    /// The attacker's input was applied before the victim's on the cast tick.
    attacker_first: bool,
    line_cast: bool,
}

/// Rings the victim out, waits for its placement, then on the `cast_at`-th tick after placement
/// the attacker fires its Line at it (and the victim casts too when `victim_casts`). With
/// `pick`, the victim drops in at that spot as soon as its pick window opens; otherwise the
/// fallback places it.
fn run(
    attacker_seat: usize,
    delay: u32,
    cast_at: u32,
    victim_casts: bool,
    pick: Option<(u16, u16)>,
) -> Outcome {
    let t = tables();
    let victim_seat = 1 - attacker_seat;
    let line = book(&t, "line range_up range_up range_up range_up range_up");
    let plain = book(&t, "ball");
    let mut seats = vec![
        SeatInit {
            team: TeamId(0),
            artificers: 1,
            spellbook: plain.clone(),
            tombstone: TombstoneMask::SOLID,
        };
        2
    ];
    seats[attacker_seat].spellbook = line;
    seats[victim_seat].team = TeamId(1);
    let init = MatchInit {
        seed: 9,
        config: MatchConfig {
            mode: MatchMode::Live,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: ledge(&t, 150, 300, attacker_seat),
        seats,
    };
    let mut sim = Sim::new(t, &init).expect("live trial");
    let id = |sim: &Sim, seat: usize| {
        sim.artificers()
            .iter()
            .find(|w| w.seat == Some(SeatId(seat as u8)))
            .unwrap()
            .id
    };
    let victim = id(&sim, victim_seat);
    let attacker = id(&sim, attacker_seat);
    let mut out = Vec::new();
    let mut inputs = [TickInput::default(); 2];

    // Idle for `delay` ticks, then walk the victim off the ledge until it is placed again.
    for _ in 0..delay {
        sim.tick_multi(&inputs, &mut out);
    }
    let mut placed = None;
    for _ in 0..1_000 {
        let down = sim.live_life(victim).unwrap().lives < sim::LIVE_TRIAL_LIVES;
        inputs[victim_seat].buttons = if down { 0 } else { buttons::RIGHT };
        inputs[victim_seat].act = pick
            .filter(|_| sim.live_pick_open(victim))
            .map(|(x, y)| Act::Respawn { x, y });
        out.clear();
        sim.tick_multi(&inputs, &mut out);
        placed = out.iter().find_map(|e| match e {
            SimEvent::Respawned {
                artificer,
                fallback,
                ..
            } if *artificer == victim => Some(*fallback),
            _ => None,
        });
        if placed.is_some() {
            break;
        }
    }
    assert_eq!(
        placed,
        Some(pick.is_none()),
        "the victim rang out and was placed again, by its pick or else by the fallback"
    );
    if let Some((x, _)) = pick {
        let w = sim
            .artificers()
            .into_iter()
            .find(|w| w.id == victim)
            .unwrap();
        assert!(w.pos.x.abs_diff(i32::from(x)) <= 16, "placed at the pick");
    }
    inputs = [TickInput::default(); 2];
    assert_eq!(
        sim.live_life(victim).unwrap().shield,
        sim::SPAWN_SHIELD_TICKS
    );

    for k in 1..cast_at {
        out.clear();
        sim.tick_multi(&inputs, &mut out);
        assert_eq!(
            sim.live_life(victim).unwrap().shield,
            sim::SPAWN_SHIELD_TICKS.saturating_sub(k as u16)
        );
    }
    let pos = |sim: &Sim, a: ArtificerId| sim.artificers().iter().find(|w| w.id == a).unwrap().pos;
    let (from, to) = (pos(&sim, attacker), pos(&sim, victim));
    let (dx, up) = (f64::from(to.x - from.x), f64::from(from.y - to.y));
    let aim = (up.atan2(dx).rem_euclid(std::f64::consts::TAU) / std::f64::consts::TAU * 65_536.0)
        .round() as u32
        % 65_536;
    inputs[attacker_seat] = TickInput {
        aim: aim as u16,
        act: Some(Act::Cast {
            slot: 0,
            power: 100,
        }),
        ..TickInput::default()
    };
    if victim_casts {
        inputs[victim_seat] = TickInput {
            aim: 16_384,
            act: Some(Act::Cast { slot: 0, power: 30 }),
            ..TickInput::default()
        };
    }
    let rotation = (sim.tick_count() / 60) % 2;
    let hp_before = pos_hp(&sim, victim);
    out.clear();
    sim.tick_multi(&inputs, &mut out);
    Outcome {
        victim_hp_lost: hp_before.saturating_sub(pos_hp(&sim, victim)),
        victim_damage_events: out
            .iter()
            .filter(|e| matches!(e, SimEvent::Damage { artificer, .. } if *artificer == victim))
            .count(),
        attacker_first: rotation == attacker_seat as u32,
        line_cast: out
            .iter()
            .any(|e| matches!(e, SimEvent::Cast { artificer, .. } if *artificer == attacker)),
    }
}

fn pos_hp(sim: &Sim, a: ArtificerId) -> u16 {
    sim.artificers().iter().find(|w| w.id == a).unwrap().hp
}

#[test]
fn shield_blocks_an_instant_line_through_its_last_tick_in_either_seat_order() {
    let mut orders = [false; 2];
    for attacker_seat in [0, 1] {
        for delay in [0, 60] {
            for cast_at in [30, sim::SPAWN_SHIELD_TICKS as u32] {
                let o = run(attacker_seat, delay, cast_at, false, None);
                let case = format!("attacker seat {attacker_seat}, delay {delay}, tick {cast_at}");
                assert!(o.line_cast, "{case}: the Line was cast");
                assert_eq!(o.victim_hp_lost, 0, "{case}: no HP lost");
                assert_eq!(o.victim_damage_events, 0, "{case}: no Damage event");
                orders[usize::from(o.attacker_first)] = true;
            }
        }
    }
    assert_eq!(orders, [true, true], "both seat orders were exercised");
}

#[test]
fn the_same_line_lands_once_the_shield_has_run_out() {
    for attacker_seat in [0, 1] {
        for delay in [0, 60] {
            let o = run(
                attacker_seat,
                delay,
                sim::SPAWN_SHIELD_TICKS as u32 + 1,
                false,
                None,
            );
            assert!(o.line_cast);
            assert!(
                o.victim_hp_lost > 0 && o.victim_damage_events > 0,
                "attacker seat {attacker_seat}, delay {delay}: the Line hits after the shield"
            );
        }
    }
}

#[test]
fn casting_ends_the_victims_own_shield_for_that_tick() {
    for attacker_seat in [0, 1] {
        for delay in [0, 60] {
            let o = run(attacker_seat, delay, 30, true, None);
            assert!(o.line_cast);
            assert!(
                o.victim_hp_lost > 0 && o.victim_damage_events > 0,
                "attacker seat {attacker_seat}, delay {delay}: a shielded caster is hit"
            );
        }
    }
}

/// A picked spot on the ledge, clear of the attacker at x = 150 by more than the 40 px gap.
const PICK: (u16, u16) = (230, 259);

#[test]
fn a_picked_respawn_gets_the_same_shield_in_either_seat_order() {
    let mut orders = [false; 2];
    for attacker_seat in [0, 1] {
        for delay in [0, 60] {
            for cast_at in [30, sim::SPAWN_SHIELD_TICKS as u32] {
                let o = run(attacker_seat, delay, cast_at, false, Some(PICK));
                let case = format!("attacker seat {attacker_seat}, delay {delay}, tick {cast_at}");
                assert!(o.line_cast, "{case}: the Line was cast");
                assert_eq!(o.victim_hp_lost, 0, "{case}: no HP lost");
                assert_eq!(o.victim_damage_events, 0, "{case}: no Damage event");
                orders[usize::from(o.attacker_first)] = true;
            }
            let o = run(
                attacker_seat,
                delay,
                sim::SPAWN_SHIELD_TICKS as u32 + 1,
                false,
                Some(PICK),
            );
            assert!(
                o.line_cast && o.victim_hp_lost > 0,
                "attacker seat {attacker_seat}, delay {delay}: the Line lands after the shield"
            );
        }
    }
    assert_eq!(orders, [true, true], "both seat orders were exercised");
}
