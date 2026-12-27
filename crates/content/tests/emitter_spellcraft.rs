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
    cast_events(book, wall, act).0
}
fn cast_events(book: &Spellbook, wall: bool, act: Act) -> (Sim, Vec<SimEvent>) {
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
    (s, events)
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
fn prepared_aim_matches_the_first_live_preview_across_the_starter_library() {
    let t = tables();
    for (book, _) in content::starter::books(&t).unwrap() {
        let mut init = MatchInit::duel(1, &t);
        init.seats[0].spellbook = book;
        let world = Sim::new(t.clone(), &init).unwrap();
        let who = sim::ArtificerId(0);
        let mut sample = sim::ShotPreview::default();
        for slot in 0..sim::SLOTS as u8 {
            let preview = world.lead_previewer(who, slot, 300).unwrap();
            for (angle, power) in [(0, 100), (8192, 72), (32768, 45), (57600, 90)] {
                let mut reference = sim::ShotPreview::default();
                world
                    .preview_shot(who, slot, angle, power, 300, &mut reference)
                    .unwrap();
                preview(angle, power, &mut sample);
                assert_eq!(sample.path, reference.path);
                assert_eq!(sample.impact, reference.impact);
                assert_eq!(sample.instant, reference.instant);
                assert!(sample.extra_paths.is_empty());
            }
        }
    }
}

#[test]
fn long_books_use_one_budget_and_recovery_only_changes_wait() {
    let t = tables();
    let mut b = recipe(&t, &format!("ball {}", "bounce ".repeat(98)));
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
    assert_eq!(sim::spell_cooldown_turns(&t, &fast.spells[0].0), 0);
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
    for (levels, expected) in [(0, 64), (1, 76), (5, 128), (45, 640), (48, 678)] {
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
    let base = "ball power_up power_up power_up power_up power_up power_up power_up";
    for (levels, cooldown) in [(0, 6), (3, 3)] {
        let book = recipe(&t, &format!("{base} {}", "cooldown_up ".repeat(levels)));
        let rail = &book.spells[0].0;
        assert_eq!(sim::spell_cooldown_turns(&t, rail), cooldown);
        assert_eq!(sim::opening_shot(&t, rail).unwrap().1.damage, 33);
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
                    amount: 33,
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

#[test]
fn gas_size_widens_the_live_plume_even_in_the_practice_cavern() {
    let t = tables();
    for (w, h) in [(160, 120), (512, 288), (1024, 576)] {
        let coverage = |steps: usize| {
            let mut init = MatchInit::duel(67, &t);
            init.seats.truncate(1);
            init.config.mode = MatchMode::Sandbox;
            init.config.wind = WindPreset::Calm;
            init.level = Level::flat(w, h);
            init.level.spawns = vec![(24, h / 2)];
            init.seats[0].spellbook = recipe(&t, &format!("gas {}", "size_up ".repeat(steps)));
            let mut s = Sim::new(t.clone(), &init).unwrap();
            let mut events = Vec::new();
            let mut covered = 0;
            for i in 0..18 {
                s.tick(
                    TickInput {
                        act: (i == 0).then(shot),
                        ..Default::default()
                    },
                    &mut events,
                );
                let gas = s.gas_snapshot().unwrap();
                covered += gas.neutral.iter().filter(|&&d| d >= 160).count();
            }
            covered
        };
        let checkpoints = [0, 1, 5].map(coverage);
        assert!(
            checkpoints.windows(2).all(|p| p[1] > p[0]),
            "{w}x{h} plume coverage {checkpoints:?}"
        );
    }
}

#[test]
fn the_liquid_front_and_volume_keep_growing_past_the_old_jet_limit() {
    let t = tables();
    let reach = |size: usize, range: usize| {
        let book = recipe(
            &t,
            &format!(
                "liquid:Water {} {}",
                "size_up ".repeat(size),
                "range_up ".repeat(range)
            ),
        );
        let stats = sim::opening_shot(&t, &book.spells[0].0).unwrap().1;
        let mut init = MatchInit::duel(51, &t);
        init.config.mode = MatchMode::Sandbox;
        init.seats.truncate(1);
        init.seats[0].spellbook = book;
        init.level = Level::flat(1024, 576);
        init.level.spawns = vec![(32, 280)];
        let mut s = Sim::new(t.clone(), &init).unwrap();
        let mut preview = sim::ShotPreview::default();
        let origin = s.artificers()[0].pos;
        s.preview_shot(sim::ArtificerId(0), 0, 0, 100, 60, &mut preview)
            .unwrap();
        assert_eq!(
            preview.path.last().unwrap().x - origin.x,
            i32::from(stats.range)
        );
        let mut events = vec![];
        for i in 0..41 {
            s.tick(
                TickInput {
                    act: (i == 0).then(shot),
                    ..Default::default()
                },
                &mut events,
            );
        }
        let head = s.bodies()[0].pos.x - origin.x;
        assert_eq!(head, i32::from(stats.range) * 41 / 42);
        (stats.range, stats.width, stats.cells, count(&s, "Water"))
    };
    let base = reach(0, 0);
    let wider = reach(1, 0);
    let longer = reach(0, 1);
    assert_eq!((base.0, base.1), (110, 4));
    assert_eq!((wider.0, wider.1), (110, 5));
    assert!(wider.3 > base.3);
    assert_eq!((longer.0, longer.1), (132, 4));
    let wide = reach(15, 20);
    assert_eq!((wide.0, wide.1, wide.2), (550, 16, 8_800));
    let huge = reach(31, 35);
    assert_eq!((huge.0, huge.1, huge.2), (880, 29, 25_344));
    assert!(huge.3 > 16_384 && wide.3 > 4096);
}

#[test]
fn digging_jets_cut_cover_and_coated_jets_leave_a_wet_channel() {
    let t = tables();
    for dig in [false, true] {
        let b = recipe(
            &t,
            if dig {
                "liquid:Water dig"
            } else {
                "liquid:Water"
            },
        );
        let mut s = cast(&b, true, shot());
        let mut preview = sim::ShotPreview::default();
        s.preview_shot(sim::ArtificerId(0), 0, 0, 100, 60, &mut preview)
            .unwrap();
        assert_eq!(preview.path.last().unwrap().x > 120, dig);
        for _ in 0..42 {
            s.tick(TickInput::default(), &mut vec![]);
        }
        assert_eq!(count(&s, "Stone") < 25 * 179, dig);
        assert_eq!(
            s.cells()
                .iter()
                .enumerate()
                .any(|(i, c)| i % 320 > 120 && c.mat == mat(&t, "Water")),
            dig
        );
    }
    let mut s = cast(
        &recipe(&t, "liquid:Water create_terrain:Stone"),
        false,
        shot(),
    );
    for _ in 0..42 {
        s.tick(TickInput::default(), &mut vec![]);
    }
    assert!(count(&s, "Stone") > 120 && count(&s, "Water") > 100);
}

#[test]
fn liquid_and_gas_transmute_or_shatter_the_first_surface_and_restore() {
    let t = tables();
    for emitter in ["gas element:Acid", "liquid:Water"] {
        for (effect, product) in [
            ("transmute:Ice shatter dig", "Ice"),
            ("shatter dig", "Sand"),
        ] {
            let b = recipe(&t, &format!("{emitter} {effect}"));
            let mut s = cast(&b, true, shot());
            let mut events = Vec::new();
            for _ in 0..12 {
                s.tick(TickInput::default(), &mut events);
            }
            let mut resumed = Sim::restore(t.clone(), &s.snapshot()).unwrap();
            for _ in 0..34 {
                s.tick(TickInput::default(), &mut events);
                resumed.tick(TickInput::default(), &mut events);
            }
            assert_eq!(s.state_hash(), resumed.state_hash());
            assert!(
                count(&s, product) > 0,
                "{emitter} {effect} should yield {product}"
            );
        }
    }
}
#[test]
fn transform_and_shatter_follow_the_carrier_without_filling_empty_space() {
    let t = tables();
    for emitter in ["ball", "line", "brush:Stone"] {
        for (modifier, product) in [("transmute:Ice", "Ice"), ("shatter", "Sand")] {
            let b = recipe(&t, &format!("{emitter} {modifier}"));
            let mut s = cast(&b, true, shot());
            for _ in 0..15 {
                s.tick(TickInput::default(), &mut Vec::new());
            }
            assert!(
                count(&s, product) > 0,
                "{emitter} {modifier} failed to transform Stone"
            );
            assert!(count(&s, "Stone") < 25 * 179);
            let mut empty = cast(&b, false, shot());
            for _ in 0..15 {
                empty.tick(TickInput::default(), &mut Vec::new());
            }
            assert_eq!(
                count(&empty, product),
                0,
                "{emitter} {modifier} created terrain from empty space"
            );
        }
    }
}

#[test]
fn proximity_holds_its_payload_and_link_across_restore() {
    let t = tables();
    let mut init = MatchInit::duel(401, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(160, 120);
    init.level.spawns = vec![(32, 118), (74, 118)];
    for y in 0..119 {
        init.level.cells[y * 160 + 88] = mat(&t, "Stone");
    }
    init.seats[0].spellbook = recipe(&t, "ball element:Acid when_near gas element:ArcaneFlux");
    let mut s = Sim::new(t.clone(), &init).unwrap();
    let mut events = Vec::new();
    s.tick(
        TickInput {
            act: Some(shot()),
            ..Default::default()
        },
        &mut events,
    );
    for _ in 0..30 {
        s.tick(TickInput::default(), &mut events);
    }
    assert_eq!(s.bodies().len(), 1);
    assert!(s.gas_snapshot().is_none());
    let mut copy = Sim::restore(t, &s.snapshot()).unwrap();
    let (mut acid, mut ether) = (false, false);
    for _ in 0..80 {
        s.tick(TickInput::default(), &mut events);
        copy.tick(TickInput::default(), &mut Vec::new());
        acid |= count(&s, "Acid") > 0;
        if let Some(g) = s.gas_snapshot() {
            ether |= g.ether.iter().any(|&d| d > 0);
        }
    }
    assert!(acid && ether, "stored payload={acid}, linked gas={ether}");
    assert_eq!(s.state_hash(), copy.state_hash());
}

#[test]
fn a_thin_wall_in_the_nozzle_gap_stops_liquid_unless_it_can_be_cut() {
    let t = tables();
    for (material, spell, opens) in [
        ("Stone", "liquid:Water", false),
        ("Metal", "liquid:Water dig", false),
        ("Stone", "liquid:Water dig", true),
    ] {
        let mut init = MatchInit::duel(71, &t);
        init.seats.truncate(1);
        init.config.mode = MatchMode::Sandbox;
        init.level = Level::flat(160, 120);
        init.level.spawns = vec![(24, 70)];
        for y in 0..119 {
            init.level.cells[y * 160 + 37] = mat(&t, material);
        }
        init.seats[0].spellbook = recipe(&t, spell);
        let mut s = Sim::new(t.clone(), &init).unwrap();
        let mut preview = sim::ShotPreview::default();
        s.preview_shot(sim::ArtificerId(0), 0, 0, 100, 60, &mut preview)
            .unwrap();
        assert_eq!(preview.path.last().unwrap().x > 37, opens);
        for tick in 0..42 {
            s.tick(
                TickInput {
                    act: (tick == 0).then(shot),
                    ..Default::default()
                },
                &mut vec![],
            );
        }
        let water = mat(&t, "Water");
        let behind = s
            .cells()
            .iter()
            .enumerate()
            .any(|(i, c)| i % 160 > 37 && c.mat == water);
        assert_eq!(behind, opens, "{material} vs {spell}");
    }
}

#[test]
fn fire_trail_lights_oil_vapor_while_the_plume_is_still_advancing() {
    let t = tables();
    // Oil's own Trail deposits Oil. The second stream supplies a fire trail.
    let mut s = cast(&recipe(&t, "gas element:Oil gas trail"), false, shot());
    for _ in 0..10 {
        s.tick(TickInput::default(), &mut vec![]);
        if s.gas_snapshot()
            .is_some_and(|g| g.flame.iter().any(|d| *d > 0))
        {
            return;
        }
    }
    panic!("the advancing trail never ignited");
}

#[test]
fn neutral_plume_has_no_hazard_and_never_becomes_fuel_during_the_fuse() {
    let t = tables();
    let mut init = MatchInit::duel(23, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(160, 120);
    init.level.spawns = vec![(22, 118), (86, 118)];
    init.seats[0].spellbook = recipe(&t, "gas duration_up timed_fuse ball");
    let mut s = Sim::new(t.clone(), &init).unwrap();
    let mut events = vec![];
    let mut baseline = Sim::new(t.clone(), &init).unwrap();
    for i in 0..86 {
        s.tick(
            TickInput {
                act: (i == 0).then(shot),
                ..Default::default()
            },
            &mut events,
        );
        baseline.tick(TickInput::default(), &mut events);
        let gas = s.gas_snapshot().unwrap();
        assert!(gas.neutral.iter().any(|&d| d > 0));
        assert!(
            gas.miasma
                .iter()
                .chain(&gas.brine)
                .chain(&gas.ether)
                .chain(&gas.steam)
                .chain(&gas.flame)
                .chain(&gas.gust)
                .all(|&d| d == 0)
        );
        let target = &s.artificers()[1];
        assert_eq!(target, &baseline.artificers()[1]);
        if i == 52 {
            let mut resumed = Sim::restore(t.clone(), &s.snapshot()).unwrap();
            assert_eq!(s.state_hash(), resumed.state_hash());
            s = resumed;
        }
    }
}

#[test]
fn gas_elements_are_vapors_and_acid_erodes_without_leaving_raw_liquid() {
    let t = tables();
    let mut acid = cast(&recipe(&t, "gas element:Acid"), true, shot());
    let mut neutral = cast(&recipe(&t, "gas"), true, shot());
    let mut dig = cast(&recipe(&t, "gas dig"), true, shot());
    for _ in 0..45 {
        for s in [&mut acid, &mut neutral, &mut dig] {
            s.tick(TickInput::default(), &mut vec![]);
            assert_eq!(count(s, "Acid"), 0);
        }
    }
    assert!(acid.gas_snapshot().unwrap().brine.iter().any(|&d| d > 0));
    assert_eq!(count(&neutral, "Stone"), 25 * 179);
    assert!(count(&acid, "Stone") < count(&neutral, "Stone"));
    assert!(count(&dig, "Stone") < count(&neutral, "Stone"));
    for material in ["Fire", "Lava"] {
        let mut hot = cast(
            &recipe(&t, &format!("gas element:{material}")),
            false,
            shot(),
        );
        for _ in 0..12 {
            hot.tick(TickInput::default(), &mut vec![]);
        }
        let gas = hot.gas_snapshot().unwrap();
        assert!(gas.flame.iter().any(|&d| d > 500), "{material}");
        assert!(gas.miasma.iter().all(|&d| d == 0));
        assert_eq!(count(&hot, material), 0);
    }
}

#[test]
fn the_cold_plume_freezes_the_pool_at_its_tip() {
    let t = tables();
    for material in ["Ice", "Snow"] {
        let mut init = MatchInit::duel(90, &t);
        init.config.mode = MatchMode::Sandbox;
        init.seats.truncate(1);
        init.level = Level::flat(192, 120);
        init.level.spawns = vec![(24, 110)];
        for y in 107..119 {
            init.level.cells[y * 192 + 100..y * 192 + 174].fill(mat(&t, "Water"));
        }
        init.seats[0].spellbook = recipe(&t, &format!("gas element:{material}"));
        let mut s = Sim::new(t.clone(), &init).unwrap();
        for i in 0..42 {
            s.tick(
                TickInput {
                    act: (i == 0).then(shot),
                    ..Default::default()
                },
                &mut vec![],
            );
        }
        assert!(
            count(&s, "Ice") > 0,
            "{material} infused plume never froze the pool"
        );
        let gas = s.gas_snapshot().unwrap();
        assert!(gas.neutral.iter().any(|&d| d > 0) && gas.miasma.iter().all(|&d| d == 0));
    }
}

#[test]
fn a_pulse_follows_actual_distance_and_releases_more_as_range_grows() {
    let t = tables();
    for (levels, expected) in [
        (0, vec![40, 80, 105]),
        (1, vec![40, 80, 120, 126]),
        (3, vec![40, 80, 120, 160, 168]),
    ] {
        let b = recipe(
            &t,
            &format!("line {}pulse ball straight", "range_up ".repeat(levels)),
        );
        for wall in [false, true] {
            let (sim, events) = cast_events(&b, wall, shot());
            let x = sim.artificers()[0].pos.x;
            let offsets: Vec<_> = events
                .iter()
                .filter_map(|e| match e {
                    SimEvent::BodySpawned { at, .. } if at.x != x => Some(at.x - x),
                    _ => None,
                })
                .collect();
            if wall {
                assert_eq!(offsets.len(), 2)
            } else {
                assert_eq!(offsets, expected)
            }
        }
    }
    for r in [
        "gas pulse ball",
        "liquid:Water pulse ball",
        "brush:Ice pulse ball",
        "ball straight pulse ball",
    ] {
        let mut s = cast(&recipe(&t, r), false, shot());
        let mut events = vec![];
        let mut restored = Sim::restore(t.clone(), &s.snapshot()).unwrap();
        for _ in 0..52 {
            s.tick(TickInput::default(), &mut events);
            restored.tick(TickInput::default(), &mut vec![]);
        }
        assert_eq!(s.state_hash(), restored.state_hash(), "{r}");
        let emissions = events
            .iter()
            .filter(|e| matches!(e, SimEvent::BodySpawned { .. }))
            .count();
        assert!((2..=3).contains(&emissions), "{r} emitted {emissions}");
    }
}

#[test]
fn inactive_choices_and_shadowed_materials_neither_apply_nor_charge() {
    let t = tables();
    for (base, extra) in [
        ("line", "when_near gas"),
        ("ball", "on_expire gas"),
        ("ball sticky", "bounce"),
        ("ball sticky", "dig"),
        ("gas", "bounce"),
        ("ball", "duration_up"),
        ("ball", "cooldown_up"),
        ("brush:Ice", "straight"),
        ("gas", "power_up"),
        ("line", "on_impact"),
        ("line shatter", "dig"),
        ("line transmute:Ice", "shatter"),
        ("line element:Oil", "trail"),
        ("liquid:Water", "element:Water"),
        ("brush:Stone", "create_terrain:Stone"),
        ("brush:Wood trail", "element:Fire"),
        ("ball", "on_bounce split"),
    ] {
        let full = format!("{base} {extra}");
        let plain = recipe(&t, base);
        let extended = recipe(&t, &full);
        assert_eq!(
            sim::book_points(&t, &plain),
            sim::book_points(&t, &extended),
            "{full}"
        );
        assert_eq!(
            sim::opening_shot(&t, &plain.spells[0].0),
            sim::opening_shot(&t, &extended.spells[0].0),
            "{full}"
        );
    }
}

#[test]
fn enhancements_stop_charging_only_when_all_affected_stats_have_capped() {
    let t = tables();
    for (base, key, steps) in [
        ("ball", "range_up", 98),
        ("ball dig", "range_up", 17),
        ("line", "range_up", 45),
        ("gas", "range_up", 41),
        ("brush:Stone", "range_up", 43),
        ("liquid:Water", "range_up", 43),
        ("ball", "size_up", 49),
        ("ball create_terrain:Ice", "size_up", 45),
        ("ball element:Water", "size_up", 48),
        ("line", "size_up", 48),
        ("gas", "size_up", 48),
        ("brush:Stone", "size_up", 48),
        ("liquid:Water", "size_up", 48),
        ("gas repulsion", "force_up", 45),
        ("brush:Stone black_hole", "force_up", 45),
        ("gas", "duration_up", 48),
    ] {
        let text = format!("{base} {}", format!("{key} ").repeat(steps - 1));
        let old = recipe(&t, &text);
        let full = recipe(&t, &format!("{text}{key}"));
        let (before, after) = (&old.spells[0].0, &full.spells[0].0);
        assert!(
            sim::validate_spellbook(&t, &full).is_ok(),
            "{base} {key} × {steps}"
        );
        assert!(
            sim::rune_activity(&t, after)[after.len() - 1],
            "{base} {key}"
        );
        assert!(sim::spell_points(&t, after) > sim::spell_points(&t, before));
        assert_eq!(
            sim::fixture::same_cast(&t, before, after),
            Some(false),
            "{base} {key}"
        );
    }
    // The last purchasable step reaches the farthest possible cell.
    for (base, reach) in [
        ("line", 105_u32),
        ("ball dig", 64),
        ("brush:Stone", 110),
        ("gas", 116),
        ("liquid:Oil", 110),
    ] {
        let key = "range_up";
        let limit =
            ((u32::from(sim::enhancement::WORLD_SPAN) - reach) * 5).div_ceil(reach) as usize;
        let text = format!("{base} {}", format!("{key} ").repeat(limit));
        let full = recipe(&t, &text);
        let more = recipe(&t, &format!("{text}{key}"));
        let a = &full.spells[0].0;
        let b = &more.spells[0].0;
        let active = sim::rune_activity(&t, b);
        assert!(
            active[a.len() - 1] && !active[a.len()],
            "{base} {key} × {limit}"
        );
        assert_eq!(sim::fixture::same_cast(&t, a, b), Some(true), "{base}");
        assert_eq!(sim::spell_weight(&t, a), sim::spell_weight(&t, b), "{base}");
        assert_eq!(sim::spell_points(&t, a), sim::spell_points(&t, b), "{base}");
    }
    let pulse = recipe(
        &t,
        "ball range_up range_up range_up range_up range_up range_up pulse line",
    );
    assert_eq!(
        &sim::rune_activity(&t, &pulse.spells[0].0)[1..7],
        &[true; 6]
    );
    let mut previous = 0;
    for steps in 0..=15 {
        let b = recipe(&t, &format!("liquid:Water {}", "size_up ".repeat(steps)));
        let cells = sim::emitter_stats(&t, &b.spells[0].0, 0).unwrap().cells;
        assert!(cells > previous, "jet volume stalled on Size {steps}");
        previous = cells;
    }
}

#[test]
fn every_power_purchase_on_a_stream_increases_the_actual_hit() {
    let t = tables();
    for base in ["gas element:Water", "liquid:Water"] {
        for levels in 0..=5 {
            let mut init = MatchInit::duel(98, &t);
            init.config.mode = MatchMode::Sandbox;
            init.config.wind = WindPreset::Calm;
            init.level = Level::flat(160, 120);
            init.level.spawns = vec![(32, 118), (65, 118)];
            let b = recipe(&t, &format!("{base} {}", "power_up ".repeat(levels)));
            let expected = 5 + levels as u16;
            assert_eq!(
                sim::power_values(&t, &b.spells[0].0, 0),
                Some((expected, 0))
            );
            init.seats[0].spellbook = b;
            let mut s = Sim::new(t.clone(), &init).unwrap();
            let mut events = vec![];
            for tick in 0..42 {
                s.tick(
                    TickInput {
                        act: (tick == 0).then(shot),
                        ..Default::default()
                    },
                    &mut events,
                );
            }
            let hits: Vec<_> = events
                .iter()
                .filter_map(|event| match event {
                    SimEvent::Damage {
                        artificer: sim::ArtificerId(1),
                        cause: sim::DamageCause::Hit,
                        amount,
                        ..
                    } => Some(*amount),
                    _ => None,
                })
                .collect();
            assert_eq!(hits, [expected], "{base} Power × {levels}");
        }
    }
}

#[test]
fn one_surface_prefers_transmute_then_shatter_then_dig_in_any_order() {
    let t = tables();
    // Ball's bore and its impact are two separate surfaces. The other
    // emitters perform just one operation where they touch this stone wall.
    for emitter in ["line", "brush:Wood", "liquid:Water", "gas"] {
        let wall = |book: &Spellbook| {
            let mut s = cast(book, true, shot());
            // Include all 42 ticks of the jet and the next gas contact.
            for _ in 0..46 {
                s.tick(TickInput::default(), &mut vec![]);
            }
            s
        };
        for (winner, product, orders) in [
            ("shatter", "Sand", &["dig shatter", "shatter dig"][..]),
            (
                "transmute:Ice",
                "Ice",
                &[
                    "dig shatter transmute:Ice",
                    "dig transmute:Ice shatter",
                    "shatter dig transmute:Ice",
                    "shatter transmute:Ice dig",
                    "transmute:Ice dig shatter",
                    "transmute:Ice shatter dig",
                ][..],
            ),
        ] {
            let plain = recipe(&t, &format!("{emitter} {winner}"));
            let expected = wall(&plain);
            assert!(count(&expected, product) > 0, "{emitter} {winner}");
            for order in orders {
                let text = format!("{emitter} {order}");
                let book = recipe(&t, &text);
                let rail = &book.spells[0].0;
                assert_eq!(
                    sim::book_points(&t, &book),
                    sim::book_points(&t, &plain),
                    "{text}"
                );
                assert_eq!(
                    sim::fixture::same_cast(&t, rail, &plain.spells[0].0),
                    Some(true),
                    "{text}"
                );
                let active = sim::rune_activity(&t, rail);
                for (i, name) in order.split_whitespace().enumerate() {
                    assert_eq!(active[i + 1], name == winner, "{text}");
                }
                let actual = wall(&book);
                assert!(
                    actual.cells() == expected.cells(),
                    "{text} altered the wall"
                );
            }
        }
    }
}

#[test]
fn a_fan_shares_the_spell_with_no_hidden_damage_tier() {
    let t = tables();
    let spec = |r: &str| sim::opening_shot(&t, &recipe(&t, r).spells[0].0).unwrap();
    for fan in [
        "split",
        "split split",
        "split split split",
        "split split split split",
        "split_ring split_ring split_ring split_ring",
        "split split split split split split split split split split split split",
    ] {
        let rays = fan.split(' ').count() as u16 + 1;
        for levels in [0, 1, 3, 6, 18, 30] {
            let r = format!("ball {}", "power_up ".repeat(levels));
            let stats = spec(&r).1;
            assert_eq!(stats.damage, 14 * (100 + 20 * levels as u16) / 100);
            assert_eq!(spec(&format!("{r}{fan}")).1.damage, stats.damage / rays);
            assert_eq!(
                spec(&format!("{r}range_up bounce bounce")).1.damage,
                stats.damage
            );
            assert_eq!(
                spec(&format!("liquid:Water {fan}")).1.cells,
                spec("liquid:Water").1.cells / rays
            );
        }
    }
    // Every level counts, and the last one sets the shape.
    let mixed = recipe(&t, "ball split split split split split_ring on_impact gas");
    let single = recipe(&t, "ball split split split split on_impact gas");
    // One for the level, one for the extra ray that releases Gas.
    assert_eq!(
        sim::book_points(&t, &mixed),
        sim::book_points(&t, &single) + 2
    );
    assert_eq!(spec("ball split split split split split_ring").2, 6);
    assert_eq!(
        sim::split_info(&t, &mixed.spells[0].0, 1),
        Some((6, true, false))
    );
    assert!(sim::rune_activity(&t, &mixed.spells[0].0)[5]);
}

#[test]
fn split_levels_follow_their_carrier_and_charge_each_released_ray() {
    let t = tables();
    for key in ["split", "split_ring"] {
        for levels in [1, 2, 3, 4, 5, 9, 20, 40] {
            let paid = levels;
            let rays = paid as u8 + 1;
            let stack = format!("{key} ").repeat(levels);
            let direct = recipe(&t, &format!("ball straight {stack}on_impact gas"));
            let rail = &direct.spells[0].0;
            let active = sim::rune_activity(&t, rail);
            assert_eq!(
                sim::split_info(&t, rail, 2),
                Some((rays, key == "split_ring", false))
            );
            assert_eq!(sim::spell_shot_counts(&t, rail)[0], rays);
            assert!(active[levels + 1]);
            assert_eq!(sim::book_points(&t, &direct), 14 + 2 * paid as u16);
            let payload = recipe(&t, &format!("ball on_impact {stack}gas"));
            assert_eq!(sim::book_points(&t, &payload), 12 + paid as u16);
            assert_eq!(
                sim::spell_shot_counts(&t, &payload.spells[0].0)[levels + 2],
                rays
            );

            let rebound = recipe(&t, &format!("ball bounce split on_bounce {stack}"));
            let rail = &rebound.spells[0].0;
            assert_eq!(sim::split_info(&t, rail, 2), Some((2, false, false)));
            assert_eq!(
                sim::split_info(&t, rail, 4),
                Some((rays, key == "split_ring", true))
            );
            assert_eq!(sim::spell_shot_counts(&t, rail)[0], 2);
            let s = cast(&rebound, false, shot());
            assert!(s.body_adornments().all(|b| b.split == rays));
        }
    }
    let mixed = recipe(&t, "ball split bounce split_ring");
    assert_eq!(
        sim::split_info(&t, &mixed.spells[0].0, 1),
        Some((3, true, false))
    );
    let inactive = recipe(&t, "ball sticky bounce on_bounce split_ring split_ring");
    assert_eq!(
        &sim::rune_activity(&t, &inactive.spells[0].0)[..6],
        &[true, true, false, false, false, false]
    );
    assert_eq!(sim::book_points(&t, &inactive), 4);
    let simultaneous = recipe(&t, "ball split split ball on_impact gas");
    assert_eq!(
        sim::book_points(&t, &simultaneous),
        21,
        "an unrelated Split cannot multiply the next payload"
    );
}

#[test]
fn four_way_ring_starts_on_aim_and_the_live_rays_follow_preview() {
    let t = tables();
    let mut init = MatchInit::duel(55, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(320, 180);
    init.level.spawns = vec![(160, 96)];
    init.seats.truncate(1);
    init.seats[0].spellbook = recipe(
        &t,
        "ball straight split_ring split_ring split_ring power_up",
    );
    let mut world = Sim::new(t, &init).unwrap();
    let origin = world.artificers()[0].pos;
    let mut preview = sim::ShotPreview::default();
    world
        .preview_volley(sim::ArtificerId(0), 0, 0, 100, 3, &mut preview)
        .unwrap();
    assert_eq!(preview.extra_paths.len(), 3);
    assert!(preview.path[0].x > origin.x);
    let mut events = Vec::new();
    world.tick(
        TickInput {
            act: Some(shot()),
            ..Default::default()
        },
        &mut events,
    );
    let bodies = world.bodies();
    assert_eq!(bodies.len(), 4);
    let directions: Vec<_> = bodies
        .iter()
        .map(|b| ((b.pos.x - origin.x).signum(), (b.pos.y - origin.y).signum()))
        .collect();
    assert_eq!(directions, [(1, 0), (0, -1), (-1, 0), (0, 1)]);
    for (body, path) in bodies
        .iter()
        .zip(std::iter::once(&preview.path).chain(&preview.extra_paths))
    {
        assert_eq!(body.pos, path[0]);
    }
}

#[test]
fn active_sensors_and_fuses_match_their_displayed_values() {
    let t = tables();
    for emitter in [
        "ball",
        "liquid:Water",
        "gas",
        "brush:Stone",
        "line black_hole",
    ] {
        for n in [0, 1, 10, 32, 33] {
            let b = recipe(
                &t,
                &format!("{emitter} {}when_near gas", "range_up ".repeat(n)),
            );
            assert_eq!(
                sim::near_radius(&t, &b.spells[0].0, 0),
                Some((22 * (100 + 20 * n) / 100) as u16)
            );
        }
    }
    for (timer, base) in [("short_fuse", 30), ("timed_fuse", 90)] {
        let plain = recipe(&t, &format!("ball {timer} line"));
        for n in 0..=10 {
            let b = recipe(
                &t,
                &format!("ball {}{timer} line", "duration_up ".repeat(n)),
            );
            assert_eq!(
                sim::fuse_ticks(&t, &b.spells[0].0, 0),
                Some(base + 300 * n as u16)
            );
            assert_eq!(
                sim::book_points(&t, &b),
                sim::book_points(&t, &plain) + 2 * n as u16
            );
        }
    }
}

#[test]
fn brush_trail_uses_a_second_ink_and_does_not_replace_the_first() {
    let t = tables();
    let mut s = cast(
        &recipe(&t, "brush:Stone trail element:Water"),
        false,
        shot(),
    );
    for _ in 0..9 {
        s.tick(TickInput::default(), &mut vec![]);
    }
    assert!(count(&s, "Stone") > 0 && count(&s, "Water") > 0);
}

#[test]
fn power_reaches_every_ray_and_the_blast_without_a_second_line_hit() {
    let t = tables();
    for fan in [
        "",
        "split",
        "split split",
        "split split split",
        "split split split split",
        "split_ring split_ring split_ring split_ring",
    ] {
        for (levels, expected) in [(0, (14, 18)), (5, (28, 36)), (20, (70, 90))] {
            let b = recipe(
                &t,
                &format!("ball {fan} explosive {}", "power_up ".repeat(levels)),
            );
            let rays = fan.split_whitespace().count() as u16 + 1;
            let (hit, blast) = sim::power_shares(&t, &b.spells[0].0, 0).unwrap();
            assert_eq!((hit.total, blast.total), expected);
            assert_eq!(
                sim::power_values(&t, &b.spells[0].0, 0),
                Some((expected.0 / rays, expected.1 / rays))
            );
        }
    }
    let mut init = MatchInit::duel(98, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(160, 120);
    init.level.spawns = vec![(32, 118), (65, 118)];
    init.seats[0].spellbook = recipe(&t, "line dig element:Electricity power_up");
    let mut s = Sim::new(t, &init).unwrap();
    let mut events = vec![];
    s.tick(
        TickInput {
            act: Some(shot()),
            ..Default::default()
        },
        &mut events,
    );
    let hits: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            SimEvent::Damage {
                artificer: sim::ArtificerId(1),
                amount,
                cause: sim::DamageCause::Hit | sim::DamageCause::Arc,
                ..
            } => Some(*amount),
            _ => None,
        })
        .collect();
    assert_eq!(hits, [14]);
}

/// The two opening spells on the Live demo ledge. The mist's automatic pulse
/// happens before Storm Dart, so only the paid discharge can pass this check.
#[test]
fn zephyr_can_discharge_its_own_shock_fog_with_storm_dart() {
    let t = tables();
    let (book, names) = content::starter::books(&t)
        .unwrap()
        .into_iter()
        .find(|(b, _)| b.name == "Zephyr")
        .unwrap();
    assert_eq!(
        (names[0].as_str(), names[3].as_str()),
        ("Shock Fog", "Storm Dart")
    );
    let mut init = MatchInit::duel(42, &t);
    init.config.mode = MatchMode::Live;
    init.level = Level::flat(512, 288);
    init.level.cells[156 * 512..169 * 512].fill(mat(&t, "Stone"));
    init.level.spawns = vec![(192, 155), (282, 155)];
    init.seats[0].spellbook = book;
    let mut sim = Sim::new(t, &init).unwrap();
    let mut events = Vec::new();
    let mut contact = false;
    for tick in 0..170 {
        let mut input = TickInput::default();
        match tick {
            42 => {
                input.act = Some(Act::Cast {
                    slot: 0,
                    power: 100,
                })
            }
            43..=64 => input.buttons = sim::buttons::LEFT,
            127 => {
                input.aim = 1820; // 10 degrees up
                input.act = Some(Act::Cast {
                    slot: 3,
                    power: 100,
                });
            }
            _ => {}
        }
        events.clear();
        sim.tick_multi(&[input, TickInput::default()], &mut events);
        for event in &events {
            if let SimEvent::Damage {
                artificer: sim::ArtificerId(1),
                by: Some(sim::SeatId(0)),
                kind: sim::DamageKind::Shock,
                ticked: true,
                cause,
                ..
            } = event
            {
                if tick < 127 {
                    contact |= matches!(cause, sim::DamageCause::Status { .. });
                } else if *cause == sim::DamageCause::Arc
                    && sim.recent_discharges().any(|d| d.tick == sim.tick_count())
                {
                    assert!(contact);
                    return;
                }
            }
        }
    }
    panic!("Storm Dart did not discharge the fog through the rival");
}
