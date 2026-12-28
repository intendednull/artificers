//! TF-2 Agent, Proto & Headless Tactical Bot verification for `Act::CastStroke`, `OBS_VERSION`,
//! `PROTO_VERSION` (6 at TF-2, now 10), and the `Geoclast` 4th starter book.

use std::sync::Arc;

use agent::BotKind::Tactical;
use harness::play::{MatchSpec, SeatKind, run};
use sim::{
    Act, Level, MatchConfig, MatchInit, Needs, SeatInit, Sim, SimEvent, TeamId, TickInput,
    TombstoneMask,
};

#[test]
fn agent_obs_v6_paint_metadata_and_json_cast_stroke_controller() {
    assert_eq!(proto::PROTO_VERSION, 11);
    assert_eq!(agent::obs::OBS_VERSION, 6);

    let set = content::load(&content::builtin::files()).expect("content loads");
    let t = Arc::new(content::compile(&set).expect("content compiles"));
    let mut geo = content::starter::books(&t)
        .expect("spellbooks compile")
        .into_iter()
        .find(|(b, _)| b.name == "Geoclast")
        .expect("Geoclast")
        .0;
    // Check a tuned second brush across the storage boundary. The current
    // authored slot six is Fault Seeds and has no freehand path.
    geo.ultimates[0] =
        content::starter::recipe(&t, 5, "brush:Ice range_up size_up size_up").unwrap();
    assert!(sim::workshop_book(&t, &geo));

    let mut lv = Level::flat(512, 288);
    let bedrock = sim::MatId(
        t.materials
            .iter()
            .position(|m| m.name == "Bedrock")
            .unwrap() as u8,
    );
    for c in &mut lv.cells[287 * 512..] {
        *c = bedrock;
    }
    lv.spawns = vec![(140, 240), (360, 240)];

    let init = MatchInit {
        seed: 56,
        config: MatchConfig::duel(),
        level: lv,
        seats: vec![
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: geo.clone(),
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: geo,
                tombstone: TombstoneMask::SOLID,
            },
        ],
    };
    let info = agent::MatchInfo::from_init(&init);
    let mut sim = Sim::new(t, &init).expect("duel init");
    let mut ev = Vec::new();
    while !matches!(sim.needs(), Needs::Input(_)) {
        sim.tick(TickInput::default(), &mut ev);
        ev.clear();
    }
    let seat = sim.turn().active_seat.unwrap();
    let obs = agent::obs::observe(&sim, &info, seat, agent::Detail::Brief, &[]);
    assert_eq!(obs.v, agent::obs::OBS_VERSION);
    assert_eq!(obs.arena, [512, 288]);
    assert!(obs.spells[0].paint.is_some());
    assert!(obs.spells[5].paint.is_some());
    assert!(obs.spells[1].paint.is_none());
    let p0 = obs.spells[0].paint.as_ref().unwrap();
    assert_eq!(
        (
            p0.material.as_str(),
            p0.reach_px,
            p0.ink_px,
            p0.brush_radius
        ),
        ("Stone", 132, 180, 5)
    );
    let p5 = obs.spells[5].paint.as_ref().unwrap();
    assert_eq!(
        (
            p5.material.as_str(),
            p5.reach_px,
            p5.ink_px,
            p5.brush_radius
        ),
        ("Ice", 132, 180, 7)
    );

    // Execute a JSON `cast_stroke` plan through `agent::Controller`.
    let me = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == sim.turn().active_artificer.unwrap())
        .unwrap();
    let json = format!(
        r#"{{"steps": [{{"cast_stroke": {{"slot": 1, "points": [[{}, {}], [{}, {}]], "retreat": "stay"}}}}]}}"#,
        me.pos.x + 24,
        me.pos.y + 6,
        me.pos.x + 24,
        me.pos.y - 24
    );
    let plan = agent::TurnPlan::from_json(&json).expect("valid cast_stroke JSON");
    plan.check(&sim, &info, me.id).expect("plan checks cleanly");
    let mut ctl = agent::Controller::new(seat);
    ctl.set_plan(&sim, &plan);
    let mut saw_cast_stroke = false;
    for _ in 0..40 {
        if let Needs::Input(s) = sim.needs()
            && s == seat
        {
            let inp = ctl.input(&sim, &info);
            if matches!(inp.act, Some(Act::CastStroke { slot: 0, .. })) {
                saw_cast_stroke = true;
            }
            sim.tick(inp, &mut ev);
            ctl.observe(&ev);
            assert!(
                !ev.iter()
                    .any(|e| matches!(e, SimEvent::InputRejected { .. })),
                "cast_stroke rejected: {ev:?}"
            );
            ev.clear();
        } else {
            sim.tick(TickInput::default(), &mut ev);
            ev.clear();
        }
    }
    assert!(saw_cast_stroke, "Controller must emit Act::CastStroke");
    assert!(ctl.reports().iter().all(|r| r.ok));
}

#[test]
fn tactical_geoclast_bots_use_paint_dig_and_authored_stamps() {
    let mut slot_casts = [0u32; sim::SLOTS];
    let mut total_matches = 0u32;

    for (map, seed) in [
        ("drowned_apothecary", 701u64),
        ("drowned_apothecary", 702),
        ("gallows_bridges", 703),
        ("gallows_bridges", 704),
        ("drowned_apothecary", 705),
        ("gallows_bridges", 706),
        ("drowned_apothecary", 707),
        ("gallows_bridges", 708),
        ("drowned_apothecary", 709),
        ("gallows_bridges", 710),
        ("drowned_apothecary", 711),
        ("gallows_bridges", 712),
    ] {
        let mut spec = MatchSpec::duel(map, seed, SeatKind::Bot(Tactical), SeatKind::Bot(Tactical));
        spec.books = vec![Some("Geoclast".into()), Some("Geoclast".into())];
        let r = run(&spec, |sim, ev, _| {
            sim.check_actors().expect("INV-5/6/8");
            for e in ev {
                if let SimEvent::Cast { slot, .. } = *e {
                    slot_casts[usize::from(slot)] += 1;
                }
            }
            true
        })
        .unwrap_or_else(|e| panic!("{map} seed {seed}: {e}"));

        assert!(r.outcome.is_some(), "{map} seed {seed}: match must finish");
        assert!(r.replay_matches, "{map} seed {seed}: INV-1 replay");
        for (i, s) in r.seats.iter().enumerate() {
            assert_eq!(s.rejected_inputs, 0, "{map} seed {seed} seat {i}: {s:?}");
            assert_eq!(s.failed_steps, 0, "{map} seed {seed} seat {i}: {s:?}");
        }
        total_matches += 1;
    }

    eprintln!(
        "GEOCLAST_TACTICAL_SLOTS ({total_matches} matches): \
         Stone Brush={}, Ice Rampart={}, Drill Bit={}, Breach={}, Sandfall={}, \
         Fault Seeds={}, Bastion={}",
        slot_casts[0],
        slot_casts[1],
        slot_casts[2],
        slot_casts[3],
        slot_casts[4],
        slot_casts[5],
        slot_casts[6],
    );
    assert!(
        slot_casts[0] > 0,
        "Tactical Geoclast must paint with the Brush"
    );
    assert!(
        slot_casts[2] + slot_casts[3] > 0,
        "Tactical Geoclast must drill through cover"
    );
    assert!(
        slot_casts[1] + slot_casts[6] > 0,
        "Tactical Geoclast must place an authored stamp"
    );
    assert!(
        slot_casts[5] + slot_casts[6] > 0,
        "Tactical must consider the last two shortcuts"
    );
}
