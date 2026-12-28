//! A ceiling-high tide on a completely dry test arena isolates the ambient burn.
use std::sync::Arc;

use crate::tables::StatusKind;
use crate::{
    Act, ArtificerId, Calamity, DOWN_TOTAL_TICKS, DamageCause, DamageKind, FINAL_TIDE_PERIOD,
    FINAL_TIDE_PULSES, LIVE_TRIAL_LIVES, MatchInit, MatchMode, Outcome, RESPAWN_PICK_TICKS, SeatId,
    Sim, SimEvent, Tables, TeamId, TickInput, TurnPhase,
};

const PERIOD: u32 = FINAL_TIDE_PERIOD;
const LIFE: u32 = PERIOD * FINAL_TIDE_PULSES as u32;

fn dry_tide(mode: MatchMode, hp: u16) -> Sim {
    let t = Arc::new(Tables::minimal());
    let mut init = MatchInit::duel(771, &t);
    init.config.mode = mode;
    init.config.hp = hp;
    let mut s = Sim::new(t, &init).unwrap();
    s.state.turn.sudden_death = true;
    s.state.turn.tide = s.state.h;
    // First tick after the final rise, just past a pulse boundary.
    s.state.tick = 1;
    s
}

fn last_lives(game: &mut Sim) {
    for a in &game.state.artificers {
        game.state.live.as_mut().unwrap().actors[usize::from(a.id)].lives = 1;
    }
}

fn heat(events: &[SimEvent]) -> Vec<(ArtificerId, u16)> {
    events
        .iter()
        .filter_map(|e| {
            if let SimEvent::Damage {
                artificer,
                amount,
                kind: DamageKind::Burn,
                cause: DamageCause::Tide,
                by: None,
                ..
            } = e
            {
                Some((*artificer, *amount))
            } else {
                None
            }
        })
        .collect()
}

#[test]
fn final_tide_all_lives_end_with_no_input_or_lava_pixels() {
    assert_eq!(PERIOD, 30);
    assert_eq!(LIFE, 240);
    let limit = u32::from(LIVE_TRIAL_LIVES) * LIFE
        + u32::from(LIVE_TRIAL_LIVES - 1) * u32::from(DOWN_TOTAL_TICKS);
    assert_eq!(limit, 46 * crate::TICKS_PER_SECOND);
    for hp in [1, 119, 120, 121, 60_000] {
        let mut game = dry_tide(MatchMode::Live, hp);
        let mut out = Vec::new();
        let mut falls = 0;
        let mut places = 0;
        let mut shielded_hits = 0;
        let mut damage = 0;
        for tick in 1..=limit {
            let life = game.live_life(ArtificerId(0)).unwrap();
            out.clear();
            game.tick_multi(&[], &mut out);
            for (id, amount) in heat(&out) {
                assert!(tick.is_multiple_of(PERIOD));
                assert!(amount > 0 && amount <= hp.div_ceil(8));
                if id == ArtificerId(0) {
                    damage += u32::from(amount);
                    shielded_hits += u32::from(life.shield > 0);
                }
            }
            for e in &out {
                match e {
                    SimEvent::Respawned { fallback: true, .. } => places += 1,
                    SimEvent::Knockout { .. } => falls += 1,
                    _ => {}
                }
            }
            if let Some(result) = game.turn().outcome {
                assert_eq!(result, Outcome::Draw);
                if hp == 120 {
                    assert_eq!(tick, limit);
                }
                break;
            }
        }
        assert_eq!(game.turn().outcome, Some(Outcome::Draw));
        assert_eq!(damage, u32::from(hp) * u32::from(LIVE_TRIAL_LIVES));
        assert_eq!(falls, 2 * LIVE_TRIAL_LIVES);
        assert_eq!(places, 2 * (LIVE_TRIAL_LIVES - 1));
        assert!(shielded_hits >= 3);
        assert_eq!(
            out.iter()
                .filter(|e| matches!(e, SimEvent::MatchEnded { .. }))
                .count(),
            1
        );
        out.clear();
        game.tick_multi(&[], &mut out);
        assert!(out.is_empty());
    }
}

#[test]
fn final_tide_checks_teams_after_each_pulse_regardless_of_tick_order() {
    for start in [0, 60] {
        for survivor in [None, Some(0), Some(1)] {
            let mut game = dry_tide(MatchMode::Live, 120);
            last_lives(&mut game);
            game.state.tick = start;
            for a in &mut game.state.artificers {
                a.hp = if Some(a.team) == survivor { 16 } else { 15 };
            }
            let mut out = Vec::new();
            game.tick_multi(&[], &mut out);
            assert_eq!(heat(&out).len(), 2);
            assert_eq!(
                game.turn().outcome,
                Some(survivor.map_or(Outcome::Draw, |team| Outcome::Win(TeamId(team))))
            );
            assert_eq!(
                out.iter()
                    .filter(|e| matches!(e, SimEvent::Knockout { .. }))
                    .count(),
                if survivor.is_some() { 1 } else { 2 }
            );
        }
    }
}

#[test]
fn final_tide_burn_reaches_a_chosen_spawn_through_shield_and_wet() {
    let mut game = dry_tide(MatchMode::Live, 120);
    let mut out = Vec::new();
    let id = ArtificerId(game.state.artificers[0].id);
    game.state.artificers[0].hp = 0;
    for _ in 0..=DOWN_TOTAL_TICKS - RESPAWN_PICK_TICKS {
        out.clear();
        game.tick_multi(&[], &mut out);
    }
    assert!(game.live_pick_open(id));
    let mut spots = Vec::new();
    game.respawn_spots(id, &mut spots);
    let spot = spots
        .first()
        .expect("a drained spot is selectable at full tide");
    let (x, y) = (spot.x, spot.y);
    game.state.turn.tide -= 1;
    assert!(
        !game.respawn_ok(id, x, y),
        "rising tide still excludes this position"
    );
    game.state.turn.tide += 1;
    assert!(game.respawn_ok(id, x, y));
    out.clear();
    game.tick_multi(
        &[TickInput {
            act: Some(Act::Respawn { x, y }),
            ..Default::default()
        }],
        &mut out,
    );
    assert!(out.iter().any(|e| matches!(
        e,
        SimEvent::Respawned {
            fallback: false,
            ..
        }
    )));
    let mut restored = Sim::restore(game.tables().clone(), &game.snapshot()).unwrap();
    for _ in 0..PERIOD {
        out.clear();
        let mut other = Vec::new();
        for s in [&mut game, &mut restored] {
            let w = &mut s.state.artificers[0];
            w.stains[StatusKind::Wet as usize] = 100;
            w.capped_contact = 20;
        }
        game.tick_multi(&[], &mut out);
        restored.tick_multi(&[], &mut other);
        assert_eq!(out, other);
        if heat(&out).contains(&(id, 15)) {
            break;
        }
    }
    assert_eq!(game.artificers()[0].hp, 105);
    assert!(game.live_life(id).unwrap().shield > 0);
    assert_eq!(game.state_hash(), restored.state_hash());
}

#[test]
fn final_tide_ignores_removed_seats_and_sums_no_team_points() {
    let mut game = dry_tide(MatchMode::Live, 120);
    game.state.tick = 0;
    game.remove_seat(SeatId(1));
    let mut out = Vec::new();
    game.tick_multi(&[], &mut out);
    assert!(!heat(&out).iter().any(|(id, _)| id.0 == 1));
    assert_eq!(game.turn().outcome, Some(Outcome::Win(TeamId(0))));
}

#[test]
fn final_tide_never_spills_into_disabled_partial_other_or_sandbox_modes() {
    let mut game = dry_tide(MatchMode::Live, 120);
    game.state.tick = 0;
    for setting in [
        None,
        Some(Calamity::AlchemicalStorm),
        Some(Calamity::CeilingCollapse),
        Some(Calamity::ArcaneMeltdown),
    ] {
        game.state.config.sudden_death.calamity = setting;
        assert!(!game.full_lava_tide());
    }
    game.state.config.sudden_death.calamity = Some(Calamity::LavaTide);
    game.state.turn.tide -= 1;
    assert!(!game.full_lava_tide());
    game.state.turn.tide += 1;
    game.state.turn.sudden_death = false;
    assert!(!game.full_lava_tide());
    game.state.turn.sudden_death = true;
    game.state.config.mode = MatchMode::Sandbox;
    assert!(!game.full_lava_tide());
}

#[test]
fn final_tide_turns_end_even_with_an_unlimited_action() {
    let mut game = dry_tide(MatchMode::Duel, 120);
    game.state.config.phase_ticks.action = None;
    let mut ev = vec![];
    let mut saw_action = false;
    for _ in 0..=LIFE + game.state.config.phase_ticks.resolve {
        ev.clear();
        game.tick(TickInput::default(), &mut ev);
        saw_action |= game.turn().phase == TurnPhase::Action;
        if game.turn().outcome.is_some() {
            break;
        }
    }
    assert!(saw_action);
    assert_eq!(game.turn().turn, 0);
    assert_eq!(game.turn().outcome, Some(Outcome::Draw));
}
