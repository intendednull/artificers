//! End-to-end emitter recipes through the public book codec and sandbox.
use sim::{
    Act, Level, MatId, MatchInit, MatchMode, ModuleRef, Sim, SimEvent, Spellbook, Stroke, Tables,
    TickInput, WindPreset,
};
use std::sync::{Arc, OnceLock};

fn tables() -> Arc<Tables> {
    static SHIPPED: OnceLock<Arc<Tables>> = OnceLock::new();
    SHIPPED
        .get_or_init(|| {
            Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
        })
        .clone()
}
fn mat(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).expect(name) as u8)
}
fn recipe(t: &Tables, text: &str) -> Spellbook {
    let mut book = t.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear()
    }
    for token in text.split_whitespace() {
        let (id, material) = token
            .split_once(':')
            .map_or((token, None), |(id, m)| (id, Some(mat(t, m))));
        book.spells[0].0.push(ModuleRef {
            module: t.modules.iter().position(|m| m.id == id).expect(id) as u8,
            material,
        });
    }
    book
}

fn cast(book: &Spellbook, wall: bool, act: Act) -> Sim {
    let t = tables();
    let decoded = content::decode_spellbook_code(&content::spellbook_code(book), &t).unwrap();
    assert_eq!(decoded, *book);
    let mut init = MatchInit::duel(20015, &t);
    init.seats.truncate(1);
    init.seats[0].spellbook = decoded;
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(320, 180);
    init.level.spawns = vec![(32, 110)];
    if wall {
        for y in 0..179 {
            init.level.cells[y * 320 + 95..y * 320 + 120].fill(mat(&t, "Stone"));
        }
    }
    let mut s = Sim::new(t, &init).unwrap();
    let mut events = vec![];
    s.tick(
        TickInput {
            act: Some(act),
            ..Default::default()
        },
        &mut events,
    );
    assert!(
        events
            .iter()
            .any(|e| matches!(e, SimEvent::Cast { slot: 0, .. })),
        "{events:?}"
    );
    s
}
fn shot() -> Act {
    Act::Cast {
        slot: 0,
        power: 100,
    }
}
fn count(s: &Sim, id: &str) -> usize {
    let kind = mat(s.tables(), id);
    s.cells().iter().filter(|c| c.mat == kind).count()
}

#[test]
fn long_books_use_one_budget_and_recovery_only_changes_wait() {
    let t = tables();
    let mut b = recipe(&t, &format!("ball {}", "range_up ".repeat(98)));
    assert_eq!(sim::book_points(&t, &b), 100);
    assert!(sim::validate_spellbook(&t, &b).is_ok());
    b.ultimates[1] = recipe(&t, "ball").spells[0].clone();
    assert!(matches!(
        sim::validate_spellbook(&t, &b).unwrap_err().as_slice(),
        [sim::SpellbookError::BookOverBudget { pts: 102 }]
    ));
    let a = recipe(&t, "ball explosive");
    let fast = recipe(&t, "ball explosive cooldown_up");
    assert_eq!(sim::book_points(&t, &fast), 9);
    assert_eq!(
        sim::spell_blast_radius(&t, &a.spells[0].0),
        sim::spell_blast_radius(&t, &fast.spells[0].0)
    );
    assert_eq!(
        sim::spell_cooldown(sim::spell_weight(&t, &fast.spells[0].0)),
        0
    );
}

#[test]
fn an_edited_stencil_survives_sharing_and_scales_at_the_line_endpoint() {
    let t = tables();
    let mut book = recipe(&t, "line create_terrain:Ice");
    let mask = 0x0000_0000_0000_00ff;
    sim::set_terrain_stamp(&t, &mut book.spells[0].0, 1, mask);
    assert_eq!(sim::book_points(&t, &book), 9);
    let s = cast(&book, false, shot());
    assert_eq!(count(&s, "Ice"), 32 * 4);
    let pts: Vec<_> = s
        .cells()
        .iter()
        .enumerate()
        .filter_map(|(i, c)| (c.mat == mat(&t, "Ice")).then_some(i % 320))
        .collect();
    assert_eq!(pts.iter().max().unwrap() - pts.iter().min().unwrap(), 31);
    assert!((115..125).contains(pts.iter().min().unwrap()));
    book.spells[0]
        .0
        .extend(recipe(&t, "size_up").spells[0].0.iter());
    let bigger = cast(&book, false, shot());
    assert!(count(&bigger, "Ice") > count(&s, "Ice"));
    book.spells[0].0.remove(2);
    assert!(sim::validate_spellbook(&t, &book).is_err());
}

#[test]
fn brush_range_is_radial_and_separate_from_size_and_ink() {
    let t = tables();
    let spec = |r: &str| sim::brush_spec(&t, &recipe(&t, r).spells[0].0).unwrap();
    let (reach, ink, size, m) = spec("brush:Ice");
    assert_eq!(spec("brush:Ice range_up"), (132, ink, size, m));
    assert_eq!(spec("brush:Ice size_up"), (reach, ink, 6, m));
    let stroke = Stroke::from_slice(&[(10, 96), (319, 96)]).unwrap();
    let s = cast(
        &recipe(&t, "brush:Stone dig"),
        true,
        Act::CastStroke { slot: 0, stroke },
    );
    let origin = s.artificers()[0].pos;
    let path = s.plan_stroke(s.artificers()[0].id, 0, &stroke).unwrap();
    assert!(
        path.pixels
            .iter()
            .all(
                |(x, y)| (i32::from(*x) - origin.x).pow(2) + (i32::from(*y) - origin.y).pow(2)
                    <= i32::from(reach).pow(2)
            )
    );
    let mut s = s;
    for _ in 0..16 {
        s.tick(TickInput::default(), &mut vec![])
    }
    assert!(count(&s, "Stone") < 25 * 179);
}

#[test]
fn liquid_payload_pools_at_impact_and_restores_in_flight() {
    let t = tables();
    let b = recipe(&t, "ball on_impact liquid:Water range_up size_up");
    let mut s = cast(&b, true, shot());
    assert_eq!(count(&s, "Water"), 0);
    for _ in 0..16 {
        s.tick(TickInput::default(), &mut vec![])
    }
    let mut saved = Sim::restore(t.clone(), &s.snapshot()).unwrap();
    for _ in 0..38 {
        saved.tick(TickInput::default(), &mut vec![]);
        s.tick(TickInput::default(), &mut vec![]);
    }
    assert!(count(&s, "Water") > 80);
    assert_eq!(s.state_hash(), saved.state_hash());
}

#[test]
fn ordinary_line_stops_at_cover_and_dig_carves_it() {
    let t = tables();
    let plain = cast(&recipe(&t, "line"), true, shot());
    let bore = cast(&recipe(&t, "line dig"), true, shot());
    assert_eq!(count(&plain, "Stone"), 25 * 179);
    assert!(count(&bore, "Stone") < count(&plain, "Stone"));
}

#[test]
fn ball_element_size_scales_the_released_volume() {
    let t = tables();
    for (levels, expected) in [(0, 64), (1, 76), (5, 128)] {
        let book = recipe(
            &t,
            &format!("ball element:Water {}", "size_up ".repeat(levels)),
        );
        let mut sim = cast(&book, true, shot());
        let mut events = Vec::new();
        for _ in 0..16 {
            sim.tick(TickInput::default(), &mut events);
            if sim.bodies().is_empty() {
                break;
            }
        }
        assert_eq!(count(&sim, "Water"), expected, "{levels} Size purchases");
    }
}

#[test]
fn faster_recovery_preserves_the_preview_and_direct_hit_damage() {
    let t = tables();
    let base = "ball cataclysm_charge cataclysm_charge cataclysm_charge cataclysm_charge";
    for (levels, cooldown) in [(0, 5), (3, 2)] {
        let book = recipe(&t, &format!("{base} {}", "cooldown_up ".repeat(levels)));
        let rail = &book.spells[0].0;
        assert_eq!(sim::spell_cooldown(sim::spell_weight(&t, rail)), cooldown);
        assert_eq!(sim::opening_shot(&t, rail).unwrap().1.damage, 65);
        let mut init = MatchInit::duel(51, &t);
        init.config.mode = MatchMode::Sandbox;
        init.config.wind = WindPreset::Calm;
        init.level = Level::flat(160, 120);
        init.level.spawns = vec![(32, 118), (65, 118)];
        init.seats[0].spellbook = book;
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut events = Vec::new();
        sim.tick(
            TickInput {
                act: Some(shot()),
                ..Default::default()
            },
            &mut events,
        );
        for _ in 0..6 {
            sim.tick(TickInput::default(), &mut events);
        }
        assert!(
            events.iter().any(|event| matches!(
                event,
                SimEvent::Damage {
                    artificer: sim::ArtificerId(1),
                    amount: 65,
                    ..
                }
            )),
            "{events:?}"
        );
    }
}

#[test]
fn blank_live_keys_share_one_ball_timer_and_leave_paid_spells_ready() {
    let t = tables();
    let mut init = MatchInit::duel(51, &t);
    init.config.mode = MatchMode::Live;
    init.seats[0].spellbook = recipe(&t, "ball");
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = Vec::new();
    let dispatch = |slot| {
        [
            TickInput {
                aim: 8192,
                act: Some(Act::Cast { slot, power: 50 }),
                ..Default::default()
            },
            TickInput::default(),
        ]
    };
    sim.tick_multi(&dispatch(1), &mut events);
    let id = sim::ArtificerId(0);
    assert_eq!(
        sim.live_cooldowns(id).unwrap().0,
        [0, 71, 71, 71, 71, 71, 71]
    );
    for _ in 1..36 {
        sim.tick_multi(&[TickInput::default(); 2], &mut events);
    }
    let mut sim = Sim::restore(t, &sim.snapshot()).unwrap();
    events.clear();
    sim.tick_multi(&dispatch(6), &mut events);
    assert!(events.iter().any(|event| matches!(
        event,
        SimEvent::InputRejected {
            reason: sim::RejectReason::OnCooldown { .. },
            ..
        }
    )));
    events.clear();
    sim.tick_multi(&dispatch(0), &mut events);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, SimEvent::Cast { slot: 0, .. }))
    );
}
