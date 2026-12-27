//! Paired still and walking targets, from the same script input up to the first shot.
//! Use league --range-walk FILE for arbitrary recipes.
use super::*;
use sim::{Act, MatchMode, Needs, buttons};

pub(crate) fn run(t: &Arc<Tables>, text: &str, gap: u16, n: usize) -> Result<(), String> {
    for sample in samples(t, text, gap, n)? {
        println!("{sample}");
    }
    Ok(())
}

fn samples(t: &Arc<Tables>, text: &str, gap: u16, n: usize) -> Result<Vec<Value>, String> {
    let spell = content::starter::recipe(t, 0, text)?;
    let b = only(t, &spell);
    sim::validate_spellbook(t, &b).map_err(|e| format!("invalid range spell {text}: {e:?}"))?;
    let price = sim::spell_points(t, &spell.0);
    let mut init = layout(t, [b.clone(), b], GravityPreset::Normal, 640, gap, None);
    let mut rows = Vec::new();
    // The first row is the same seed as --check. Keep only starts with seat zero on lead.
    for seed in 2..200 {
        init.seed = seed;
        let mut duel = Sim::new(t.clone(), &init).unwrap();
        while duel.turn().phase == TurnPhase::TurnIntro {
            duel.tick(TickInput::default(), &mut Vec::new());
        }
        if duel.needs() != Needs::Input(SeatId(0)) {
            continue;
        }
        let info = agent::MatchInfo::from_init(&init);
        let mut pilot = agent::LeaguePilot::new(SeatId(0));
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
        let mut live_init = init.clone();
        live_init.config.mode = MatchMode::Live;
        let mut live = Sim::new(t.clone(), &live_init).unwrap();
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
            if warm > 600 {
                return Err("no launch".into());
            }
        };
        let turns = pair(&duel, launch, false)?;
        let realtime = pair(&live, launch, true)?;
        rows.push(json!({
            "shot":text, "points":price, "seed":seed, "gap":gap, "aim":launch.aim,
            "warm":warm, "turns":turns, "live":realtime
        }));
        if rows.len() == n {
            return Ok(rows);
        }
    }
    Err("insufficient starts".into())
}

fn pair(start: &Sim, launch: TickInput, live: bool) -> Result<Value, String> {
    let mut result = json!({});
    for (label, lag) in [
        ("still", None),
        ("walk", Some(30u32)),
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
        let mut trace = Vec::new();
        let mut types = std::collections::BTreeMap::<String, u32>::new();
        let mut ev = Vec::new();
        let mut action = 0;
        for frame in 0..3000u32 {
            let next = sim.turn().turn > turn;
            if next || frame == 300 && live {
                first.get_or_insert(i32::from(from.hp) - i32::from(actor(&sim, 1).hp));
            }
            if (live && frame == 300) || (!live && sim.turn().turn >= turn + 2) {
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
                    && moved < 60
                {
                    step.get_or_insert(frame);
                    target.buttons = buttons::RIGHT;
                    moved += 1;
                }
                if !live && action == 60 {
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
            if lag.is_none() && hit.is_some_and(|h| frame <= h + 5) {
                let p = actor(&sim, 1);
                let mask = |offset: i32, up: i32| {
                    let mut blockers = std::collections::BTreeMap::<String, u32>::new();
                    for dy in -7..7 {
                        for dx in -4..4 {
                            if let Some(mat) =
                                sim.range_blocker(p.pos.x + dx + offset, p.pos.y + dy + up)
                            {
                                *blockers
                                    .entry(sim.tables().mat(mat).unwrap().name.clone())
                                    .or_default() += 1;
                            }
                        }
                    }
                    blockers
                };
                let damage = ev
                    .iter()
                    .filter_map(|e| match e {
                        SimEvent::Damage {
                            artificer: ArtificerId(1),
                            cause,
                            amount,
                            ..
                        } => Some((format!("{cause:?}"), *amount)),
                        _ => None,
                    })
                    .collect::<Vec<_>>();
                trace.push(json!({
                    "tick":frame,"pos":[p.pos.x,p.pos.y],"vx":p.vx,"vy":p.vy,
                    "here":mask(0,0),"right":mask(1,0),"up":mask(0,-1),"damage":damage
                }));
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
            "kinds":types,"trace":trace
        });
    }
    Ok(result)
}

#[test]
fn walking_range_respects_the_turn_and_live_reaction_delays() {
    let (tables, _) = harness::play::content().unwrap();
    let rows = samples(&tables, "liquid:Lava size_up size_up", 100, 1).unwrap();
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
