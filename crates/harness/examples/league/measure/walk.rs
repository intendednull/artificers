//! Paired still and walking targets, from the same script input up to the first shot.
//! `league --range-walk FILE [SAMPLES]` takes one recipe per line, 1–99 starts per distance.
//! Each JSON row reports damage in the attack turn (`first`) and through the defender's
//! turn (`hp`). Live uses five seconds for both. `dx` includes walking. Use the still
//! target's `peak` for the greatest horizontal throw. Frame numbers start at the cast.
use super::*;
use sim::{Act, MatchMode, Needs, buttons};

/// The standard range starts on seed 2. Additional samples keep the caster in seat zero.
pub(crate) fn samples(
    t: &Arc<Tables>,
    text: &str,
    gap: u16,
    n: usize,
) -> Result<Vec<Value>, String> {
    let spell = content::starter::recipe(t, 0, text)?;
    let b = only(t, &spell);
    sim::validate_spellbook(t, &b).map_err(|e| format!("invalid range spell {text}: {e:?}"))?;
    let price = sim::spell_points(t, &spell.0);
    let mut init = layout(t, [b.clone(), b], GravityPreset::Normal, 640, gap, None);
    let mut rows = Vec::new();
    let order: Vec<usize> = (1..=sim::SLOTS).collect();
    let mut aim = json!({"1":{}});
    for slot in 2..=sim::SLOTS {
        aim[slot.to_string()] = json!({"min_distance":2048});
    }
    let script = agent::LeagueStrategy::from_json(&json!({
        "pilot":"guided-3", "risk":"normal", "near":0, "close":order, "far":order,
        "lift":15, "power":75, "aim":aim
    }))
    .ok_or("range strategy")?;
    for seed in 2..200 {
        init.seed = seed;
        let mut duel = Sim::new(t.clone(), &init).map_err(|e| format!("{e:?}"))?;
        while duel.turn().phase == TurnPhase::TurnIntro {
            duel.tick(TickInput::default(), &mut Vec::new());
        }
        if duel.needs() != Needs::Input(SeatId(0)) {
            continue;
        }
        let info = agent::MatchInfo::from_init(&init);
        let mut pilot = agent::LeaguePilot::new(SeatId(0));
        let mut live_init = init.clone();
        live_init.config.mode = MatchMode::Live;
        let mut live = Sim::new(t.clone(), &live_init).map_err(|e| format!("{e:?}"))?;
        let mut warm = 0;
        while live.tick_count() < duel.tick_count() {
            live.tick_multi(&[TickInput::default(); 2], &mut Vec::new());
        }
        let launch = loop {
            let input = pilot.input(&duel, &info, &script);
            match input.act {
                Some(Act::Cast { slot: 0, .. }) => break input,
                Some(_) => return Err(format!("no shot for {text} at {gap}")),
                _ => {}
            }
            duel.tick(input, &mut Vec::new());
            live.tick_multi(&[input, TickInput::default()], &mut Vec::new());
            warm += 1;
            if warm > 10 * sim::TICKS_PER_SECOND {
                return Err("no launch".into());
            }
        };
        let Some(Act::Cast { power, .. }) = launch.act else {
            return Err("expected a shot".into());
        };
        let turns = pair(&duel, launch, false)?;
        let realtime = pair(&live, launch, true)?;
        rows.push(json!({
            "shot":text, "points":price, "seed":seed, "gap":gap, "aim":launch.aim,
            "power":power, "warm":warm, "turns":turns, "live":realtime
        }));
        if rows.len() == n {
            return Ok(rows);
        }
    }
    Err("insufficient starts".into())
}

fn pair(start: &Sim, launch: TickInput, live: bool) -> Result<Value, String> {
    const LIVE_WINDOW: u32 = 5 * sim::TICKS_PER_SECOND;
    let mut result = json!({});
    for (label, lag) in [
        ("still", None),
        ("walk", Some(sim::TICKS_PER_SECOND / 2)),
        ("immediate", Some(0)),
    ] {
        if !live && label == "immediate" {
            continue;
        }
        let mut sim = start.clone();
        let from = actor(&sim, 1);
        let turn = sim.turn().turn;
        let mut hit = None;
        let mut step = None;
        let mut moved = 0;
        let mut cast = false;
        let mut peak = 0;
        let mut first = None;
        let mut types = std::collections::BTreeMap::<String, u32>::new();
        let mut ev = Vec::new();
        let mut action = 0;
        for frame in 0..3000u32 {
            let next = sim.turn().turn > turn;
            if (!live && next) || (live && frame == LIVE_WINDOW) {
                first.get_or_insert(i32::from(from.hp) - i32::from(actor(&sim, 1).hp));
            }
            if (live && frame == LIVE_WINDOW) || (!live && sim.turn().turn >= turn + 2) {
                break;
            }
            let mut target = TickInput::default();
            let may_walk = live
                || (next
                    && sim.needs() == Needs::Input(SeatId(1))
                    && sim.turn().phase == TurnPhase::Action);
            if may_walk {
                // Same clock for both targets. In turns the defender cannot move during
                // the attacker's turn. It walks for one second, then passes.
                if let (Some(when), Some(lag)) = (hit, lag)
                    && frame > when + lag
                    && moved < sim::TICKS_PER_SECOND
                {
                    step.get_or_insert(frame);
                    target.buttons = buttons::RIGHT;
                    moved += 1;
                }
                if !live && action == sim::TICKS_PER_SECOND {
                    target.act = Some(Act::EndTurn);
                }
                action += 1;
            }
            ev.clear();
            let caster = if frame == 0 {
                launch
            } else {
                TickInput::default()
            };
            if live {
                sim.tick_multi(&[caster, target], &mut ev);
            } else {
                sim.tick(if next { target } else { caster }, &mut ev);
            }
            for e in &ev {
                match e {
                    SimEvent::Cast {
                        artificer: ArtificerId(0),
                        slot: 0,
                        ..
                    } => cast = true,
                    SimEvent::Damage {
                        artificer: ArtificerId(1),
                        kind,
                        amount,
                        ..
                    } => {
                        hit.get_or_insert(frame);
                        *types.entry(format!("{kind:?}")).or_default() += u32::from(*amount);
                    }
                    SimEvent::InputRejected { .. } => return Err(format!("input refused {e:?}")),
                    _ => {}
                }
            }
            if !next || live {
                peak = peak.max((actor(&sim, 1).pos.x - from.pos.x).abs());
            }
        }
        if !cast || first.is_none() || (!live && sim.turn().turn != turn + 2) {
            return Err("incomplete range trial".into());
        }
        let end = actor(&sim, 1);
        result[label] = json!({
            "hp":i32::from(from.hp)-i32::from(end.hp), "first":first, "hit":hit,
            "step":step, "walk_ticks":moved, "peak":peak, "dx":end.pos.x-from.pos.x,
            "kinds":types
        });
    }
    Ok(result)
}

#[test]
fn walking_range_respects_the_turn_and_live_reaction_delays() {
    let (tables, _) = harness::play::content().unwrap();
    let rows = samples(&tables, "liquid:Lava size_up size_up", 100, 2).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0]["seed"], 2);
    assert_ne!(rows[0]["seed"], rows[1]["seed"]);
    let turns = &rows[0]["turns"];
    assert_eq!(turns["walk"]["first"], turns["still"]["first"]);
    assert_eq!(turns["walk"]["peak"], turns["still"]["peak"]);
    assert!(turns["walk"]["step"].as_u64().unwrap() >= 300);
    let live = &rows[0]["live"];
    let hit = live["still"]["hit"].as_u64().unwrap();
    assert_eq!(live["immediate"]["step"], hit + 1);
    assert_eq!(live["walk"]["step"], hit + 31);
    for mode in [turns, live] {
        assert!(mode["still"]["step"].is_null());
        assert_eq!(mode["walk"]["walk_ticks"], 60);
        assert!(mode["walk"]["dx"].as_i64().unwrap() > mode["still"]["dx"].as_i64().unwrap());
    }
    assert!(live["walk"]["hp"].as_u64().unwrap() < live["still"]["hp"].as_u64().unwrap());
}
