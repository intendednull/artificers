//! The shared cooldown curve (`sim::cooldown`, operator ruling 2026-12-20) on real recipes. A
//! spell waits by its full shown price, surcharge included and Cooldown levels excluded. Each
//! Cooldown level removes five seconds until the 1.2 s floor.

use sim::{
    COOLDOWN_FLOOR_TICKS, ModuleRef, Tables, cooldown_ticks_for, spell_cooldown_ticks,
    spell_points, useful_cooldown_levels,
};

fn tables() -> Tables {
    let set = content::load(&content::builtin::files()).unwrap();
    content::compile(&set).unwrap()
}

fn rail(t: &Tables, text: &str) -> Vec<ModuleRef> {
    content::starter::recipe(t, 0, text).unwrap().0
}

fn with_levels(t: &Tables, base: &[ModuleRef], levels: usize) -> Vec<ModuleRef> {
    let cd = t
        .modules
        .iter()
        .position(|m| m.id == "cooldown_up")
        .unwrap();
    let mut r = base.to_vec();
    r.extend(std::iter::repeat_n(
        ModuleRef {
            module: cd as u8,
            material: None,
        },
        levels,
    ));
    r
}

#[test]
fn starter_spells_wait_by_their_full_shown_price() {
    let t = tables();
    for (book, names) in content::starter::books(&t).unwrap() {
        for (spell, name) in book.spells.iter().chain(&book.ultimates).zip(&names) {
            let paid = spell_points(&t, &spell.0);
            let mut price = paid;
            let mut levels = 0;
            for (r, active) in spell.0.iter().zip(sim::rune_activity(&t, &spell.0)) {
                let m = &t.modules[usize::from(r.module)];
                if active && m.id == "cooldown_up" {
                    price -= u16::from(m.pts);
                    levels += 1;
                }
            }
            let ticks = spell_cooldown_ticks(&t, &spell.0);
            let turns = sim::spell_cooldown_turns(&t, &spell.0);
            assert_eq!(
                ticks,
                cooldown_ticks_for(price, levels),
                "{}: {name} costs {paid}",
                book.name
            );
            assert_eq!(turns, sim::cooldown_turns(ticks));
            assert_eq!(sim::spell_weight(&t, &spell.0), price);
            eprintln!(
                "{} | {name} | {paid} | {price} | {levels} | {ticks} | {turns}",
                book.name
            );
        }
    }
}

/// Run every starter as the first cast, so a hidden warm-up, a mispriced
/// trigger or a different Brush path cannot drift from the published table.
#[test]
fn every_starter_cast_matches_both_waits_in_the_guide() {
    use sim::{
        Act, ArtificerId, MatchInit, MatchMode, Sim, SimEvent, Stroke, TickInput, TurnPhase,
    };
    use std::sync::Arc;
    let t = Arc::new(tables());
    let guide = include_str!("../../../docs/spell-cooldowns.md");
    for (book, names) in content::starter::books(&t).unwrap() {
        let mut init = MatchInit::duel(41, &t);
        for seat in &mut init.seats {
            seat.spellbook = book.clone();
        }
        let duel_mode = init.config.mode;
        for (i, name) in names.iter().enumerate() {
            let slot = i as u8;
            let rail = &book.slot(slot).unwrap().0.0;
            let price = spell_points(&t, rail);
            let base = sim::spell_weight(&t, rail);
            let levels = (price - base) / 4;
            let brush = t.modules[usize::from(rail[0].module)].id == "brush";
            let mut waits = [0u16; 2];
            for (index, mode) in [duel_mode, MatchMode::Live].into_iter().enumerate() {
                init.config.mode = mode;
                let mut game = Sim::new(t.clone(), &init).unwrap();
                let mut events = Vec::new();
                let live = mode == MatchMode::Live;
                let actor = if live {
                    ArtificerId(0)
                } else {
                    for _ in 0..120 {
                        if game.turn().phase == TurnPhase::Action {
                            break;
                        }
                        game.tick(TickInput::default(), &mut events);
                    }
                    game.turn().active_artificer.unwrap()
                };
                let at = usize::from(actor.0);
                let action = if brush {
                    let pos = game.artificers()[at].pos;
                    let (x, y) = (pos.x as u16, pos.y as u16);
                    Act::CastStroke {
                        slot,
                        stroke: Stroke::from_slice(&[(x, y), (x + 12, y)]).unwrap(),
                    }
                } else {
                    Act::Cast { slot, power: 90 }
                };
                let input = TickInput {
                    act: Some(action),
                    ..TickInput::default()
                };
                events.clear();
                waits[index] = if live {
                    game.tick_multi(&[input, TickInput::default()], &mut events);
                    // The casting tick includes the first tick of recovery.
                    game.live_cooldowns(actor).unwrap().0[i] + 1
                } else {
                    game.tick(input, &mut events);
                    u16::from(game.artificers()[at].cooldowns[i])
                };
                assert!(
                    events
                        .iter()
                        .any(|e| matches!(e, SimEvent::Cast { slot: s, .. } if *s == slot)),
                    "{name} in {mode:?} failed to cast: {events:?}"
                );
            }
            let [turns, ticks] = waits;
            assert_eq!(ticks, spell_cooldown_ticks(&t, rail), "{name}");
            assert_eq!(
                turns,
                u16::from(sim::spell_cooldown_turns(&t, rail)),
                "{name}"
            );
            let seconds = f64::from(ticks) / f64::from(sim::TICKS_PER_SECOND);
            let row = format!(
                "| {} | {name} | {price} | {base} | {levels} | {seconds}s | {turns} |",
                book.name
            );
            assert!(guide.lines().any(|line| line == row), "Missing row {row}");
        }
    }
}

#[test]
fn a_second_emitter_pays_its_surcharge_in_waiting_time() {
    let t = tables();
    let geyser = rail(&t, "ball on_impact liquid:Acid");
    let parts: u16 = geyser
        .iter()
        .map(|r| u16::from(t.modules[usize::from(r.module)].pts))
        .sum();
    let price = spell_points(&t, &geyser);
    assert!(
        price > parts,
        "the extra emitter carries a surcharge: {price} > {parts}"
    );
    assert_eq!(
        spell_cooldown_ticks(&t, &geyser),
        cooldown_ticks_for(price, 0)
    );
    assert!(spell_cooldown_ticks(&t, &geyser) > cooldown_ticks_for(parts, 0));
}

#[test]
fn cooldown_levels_cut_five_seconds_each_down_to_the_floor() {
    let t = tables();
    let heavy = rail(&t, "ball lob on_impact line black_hole duration_up");
    let price = spell_points(&t, &heavy);
    let useful = useful_cooldown_levels(price);
    assert!(
        useful >= 2,
        "a heavy spell has several useful levels: {useful}"
    );
    for levels in 0..=usize::from(useful) + 2 {
        assert_eq!(
            spell_cooldown_ticks(&t, &with_levels(&t, &heavy, levels)),
            cooldown_ticks_for(price, levels as u8),
            "{levels} Cooldown levels on a {price}-point spell"
        );
    }
    let at_floor = with_levels(&t, &heavy, usize::from(useful));
    assert_eq!(spell_cooldown_ticks(&t, &at_floor), COOLDOWN_FLOOR_TICKS);
}

#[test]
fn an_idle_rune_adds_no_wait() {
    let t = tables();
    let plain = rail(&t, "line");
    let idle = rail(&t, "line bounce");
    assert!(!sim::rune_activity(&t, &idle)[1]);
    assert_eq!(spell_points(&t, &idle), spell_points(&t, &plain));
    assert_eq!(
        spell_cooldown_ticks(&t, &idle),
        spell_cooldown_ticks(&t, &plain)
    );
}

#[test]
fn price_counts_active_split_rays_and_charges_only_useful_levels() {
    let t = tables();
    for (spell, price, ticks, turns) in [
        ("ball", 2, 72, 0),
        ("ball on_impact liquid:Acid", 12, 1_200, 4),
        ("ball split on_impact liquid:Acid", 14, 1_500, 5),
        ("ball split split on_impact liquid:Acid", 16, 1_800, 6),
        ("line bounce", 3, 72, 0),
        ("line when_near ball explosive", 3, 72, 0),
    ] {
        let r = rail(&t, spell);
        assert_eq!(spell_points(&t, &r), price, "{spell}");
        assert_eq!(spell_cooldown_ticks(&t, &r), ticks, "{spell}");
        assert_eq!(sim::spell_cooldown_turns(&t, &r), turns, "{spell}");
        let useful = usize::from(useful_cooldown_levels(price));
        for n in 0..=useful + 2 {
            let changed = with_levels(&t, &r, n);
            let activity = sim::rune_activity(&t, &changed);
            let active = n.min(useful);
            assert_eq!(
                spell_points(&t, &changed),
                price + 4 * active as u16,
                "{spell} ×{n}"
            );
            assert!(activity[r.len()..r.len() + active].iter().all(|x| *x));
            assert!(
                activity[r.len() + active..changed.len()]
                    .iter()
                    .all(|x| !*x)
            );
            assert_eq!(
                spell_cooldown_ticks(&t, &changed),
                cooldown_ticks_for(price, active as u8)
            );
        }
    }
}

#[test]
fn fractional_last_reduction_can_help_live_even_at_zero_skipped_turns() {
    let t = tables();
    let base = rail(&t, &format!("ball {}", "bounce ".repeat(17)));
    let last = with_levels(&t, &base, 7);
    let extra = with_levels(&t, &base, 8);
    assert_eq!(spell_cooldown_ticks(&t, &with_levels(&t, &base, 6)), 90);
    assert_eq!(sim::spell_cooldown_turns(&t, &last), 0);
    assert_eq!(spell_cooldown_ticks(&t, &last), 72);
    assert_eq!(spell_cooldown_ticks(&t, &extra), 72);
    assert_eq!(spell_points(&t, &extra), 19 + 7 * 4);
    assert!(!sim::rune_activity(&t, &extra)[extra.len() - 1]);
}

#[test]
fn a_cast_and_a_brush_use_the_same_rounded_wait_as_the_preview_after_restore() {
    use sim::{Act, MatchInit, Sim, SimEvent, SpellRef, Stroke, TickInput, TurnPhase};
    use std::sync::Arc;
    let t = Arc::new(tables());
    let huge = format!("ball {}", "bounce ".repeat(98));
    for (recipe, expected) in [
        ("ball on_impact liquid:Acid", 4),
        ("ball on_impact liquid:Acid cooldown_up", 3),
        ("ball split on_impact liquid:Acid", 5),
        ("brush:Stone size_up range_up cooldown_up", 0),
        ("brush:Stone on_impact ball explosive cooldown_up", 5),
        (huge.as_str(), 11),
    ] {
        let mut init = MatchInit::duel(446, &t);
        let r = rail(&t, recipe);
        let mut book = t.default_spellbook.clone();
        book.spells.fill(SpellRef(Vec::new()));
        book.ultimates.fill(SpellRef(Vec::new()));
        book.spells[0] = SpellRef(r.clone());
        assert_eq!(sim::spell_cooldown_turns(&t, &r), expected, "{recipe}");
        for seat in &mut init.seats {
            seat.spellbook = book.clone();
        }
        let mut game = Sim::new(t.clone(), &init).unwrap();
        let mut events = Vec::new();
        for _ in 0..120 {
            if game.turn().phase == TurnPhase::Action {
                break;
            }
            game.tick(TickInput::default(), &mut events);
        }
        let who = game.turn().active_artificer.unwrap();
        let at = usize::from(who.0);
        let p = game.artificers()[at].pos;
        let act = if recipe.starts_with("brush") {
            let (x, y) = (p.x as u16, p.y as u16);
            Act::CastStroke {
                slot: 0,
                stroke: Stroke::from_slice(&[(x, y), (x + 12, y)]).unwrap(),
            }
        } else {
            Act::Cast { slot: 0, power: 90 }
        };
        events.clear();
        game.tick(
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
            "{recipe}: {events:?}"
        );
        assert_eq!(game.artificers()[at].cooldowns[0], expected);
        let mut restored = Sim::restore(t.clone(), &game.snapshot()).unwrap();
        assert_eq!(game.state_hash(), restored.state_hash());
        assert_eq!(restored.artificers()[at].cooldowns[0], expected);
        restored.check_actors().unwrap();
    }
}

/// Lava burns 30 health a second for as long as you touch it, so one cast is
/// worth a 20-point spell. It waits like one, however it is poured.
#[test]
fn every_way_of_placing_lava_waits_at_least_thirty_seconds() {
    let t = tables();
    for (spell, price, turns) in [
        ("liquid:Lava", 3, 6),
        ("brush:Lava", 3, 6),
        ("ball element:Lava", 4, 6),
        ("line element:Lava", 5, 6),
        ("ball transmute:Lava", 6, 6),
        ("ball create_terrain:Lava", 0, 6),
        ("ball straight volcano", 10, 6),
        ("ball split split split split transmute:Lava", 10, 6),
        ("ball straight on_impact liquid:Lava", 14, 6),
        // Already slower than the floor, so nothing changes.
        ("ball lob on_impact line volcano duration_up", 21, 7),
    ] {
        let r = rail(&t, spell);
        if price > 0 {
            assert_eq!(
                spell_points(&t, &r),
                price,
                "{spell}: points stay as they were"
            );
        }
        assert_eq!(sim::spell_cooldown_turns(&t, &r), turns, "{spell}");
        assert_eq!(
            spell_cooldown_ticks(&t, &r),
            cooldown_ticks_for(spell_points(&t, &r), 0).max(sim::LAVA_FLOOR_TICKS),
            "{spell}"
        );
    }
    // An Idle lava rune, a slow acid and a capped flame keep the usual wait.
    for spell in [
        "ball element:Lava element:Water",
        "liquid:Acid",
        "ball element:Fire",
    ] {
        let r = rail(&t, spell);
        assert_eq!(
            spell_cooldown_ticks(&t, &r),
            cooldown_ticks_for(spell_points(&t, &r), 0),
            "{spell}"
        );
    }
}

/// Raising a wait could wake Idle Cooldown levels and charge for them, which
/// would push a saved book or a shared link over 100 points.
#[test]
fn the_lava_wait_never_makes_a_spell_cost_more() {
    let t = tables();
    for base in [
        "liquid:Lava",
        "ball straight volcano",
        "ball split split split split transmute:Lava size_up size_up",
        "ball lob on_impact line volcano duration_up",
        "ball split split split split explosive homing_drift on_impact liquid:Lava",
    ] {
        let r = rail(&t, base);
        let price = spell_points(&t, &r);
        let before = usize::from(useful_cooldown_levels(price));
        for n in 0..=before + 2 {
            let with = with_levels(&t, &r, n);
            let old = price + 4 * n.min(before) as u16;
            assert!(spell_points(&t, &with) <= old, "{base} x{n}");
            assert!(spell_cooldown_ticks(&t, &with) >= sim::LAVA_FLOOR_TICKS);
        }
    }
}

/// A full 100-point lava book from before the change still loads, still
/// shares and still enters a match as itself.
#[test]
fn an_old_hundred_point_lava_book_survives() {
    let t = tables();
    let mut book = t.default_spellbook.clone();
    let filler = "ball explosive power_up power_up power_up power_up power_up power_up power_up";
    let spells = [
        "liquid:Lava cooldown_up cooldown_up",
        "ball straight volcano cooldown_up cooldown_up cooldown_up",
        "ball split split split split transmute:Lava cooldown_up cooldown_up cooldown_up",
        filler,
        filler,
        "ball explosive",
        "ball",
    ];
    for (slot, text) in book
        .spells
        .iter_mut()
        .chain(&mut book.ultimates)
        .zip(spells)
    {
        slot.0 = rail(&t, text);
    }
    assert!(sim::validate_spellbook(&t, &book).is_ok());
    // Under the old wait those Cooldown levels cost points.
    let old: u16 = book
        .spells
        .iter()
        .chain(&book.ultimates)
        .map(|s| {
            let runes = &s.0;
            let plain: Vec<_> = runes
                .iter()
                .copied()
                .filter(|r| t.modules[usize::from(r.module)].id != "cooldown_up")
                .collect();
            let levels = runes.len() - plain.len();
            let price = spell_points(&t, &plain);
            price + 4 * levels.min(usize::from(useful_cooldown_levels(price))) as u16
        })
        .sum();
    assert!(
        (90..=100).contains(&old),
        "a book that was legal before: {old}"
    );
    assert!(sim::book_points(&t, &book) <= old);
    assert_eq!(sim::match_book(&t, &book), &book);
    let code = content::share::spellbook_code(&book);
    let shared = content::share::decode_spellbook_code(&code, &t).unwrap();
    assert_eq!(shared.spells, book.spells);
}
