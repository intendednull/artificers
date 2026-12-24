//! Exercise the shipped workshop through the public sim, including modifier
//! orders with an idle or superseded rune that remain legal to enter by drag.
//! The broad sweep runs through launch and first contact. Longer samples cover
//! fuse expiry, channel completion, resting charges, and live snapshot restore.
use sim::tables::ModuleKind;
use sim::{
    Act, ArtificerId, Level, MatId, MatchInit, MatchMode, ModuleRef, ShotPreview, Sim, SimEvent,
    Stroke, Tables, TickInput, WindPreset,
};
use std::sync::Arc;

struct Fixture {
    tables: Arc<Tables>,
    init: MatchInit,
    casts: usize,
    restores: usize,
}

impl Fixture {
    fn new() -> Self {
        let tables = harness::replay::shipped_tables().unwrap();
        let mut init = MatchInit::duel(27, &tables);
        init.config.mode = MatchMode::Sandbox;
        init.config.wind = WindPreset::Calm;
        init.seats.truncate(1);
        let book = &mut init.seats[0].spellbook;
        for spell in book.spells.iter_mut().chain(&mut book.ultimates) {
            spell.0.clear();
        }
        // A horizontal cast encounters a thin stone shelf well inside the
        // first few ticks. The clear half beyond it exercises penetration.
        init.level = Level::flat(132, 48);
        init.level.spawns = vec![(12, 46)];
        let stone = MatId(
            tables
                .materials
                .iter()
                .position(|m| m.name == "Stone")
                .unwrap() as u8,
        );
        for y in 13..47 {
            init.level.cells[y * 132 + 39..y * 132 + 43].fill(stone);
        }
        Self {
            tables,
            init,
            casts: 0,
            restores: 0,
        }
    }

    fn describe(&self, rail: &[ModuleRef]) -> String {
        rail.iter()
            .map(|r| {
                let id = &self.tables.modules[usize::from(r.module)].id;
                match r.material.and_then(|m| self.tables.mat(m)) {
                    Some(m) => format!("{id}({})", m.name),
                    None => id.clone(),
                }
            })
            .collect::<Vec<_>>()
            .join(" ")
    }

    fn cast(&mut self, rail: &[ModuleRef], ticks: usize, checkpoint: Option<usize>) {
        self.casts += 1;
        self.init.seats[0].spellbook.spells[0].0 = rail.to_vec();
        let t = &self.tables;
        let why = || self.describe(rail);
        let mut sim =
            Sim::new(t.clone(), &self.init).unwrap_or_else(|e| panic!("{}: {e:?}", why()));
        let targets = sim::rune_targets(t, rail);
        let root = &t.modules[usize::from(rail[0].module)];
        let counts = sim::spell_shot_counts(t, rail);
        let active = sim::rune_activity(t, rail);
        let mut carrier = None;
        for (i, m) in rail.iter().enumerate() {
            match t.modules[usize::from(m.module)].kind {
                ModuleKind::Delivery(_) => {
                    assert_eq!(counts[i] > 0, active[i], "{}: emitter {i} activity", why());
                    assert_eq!(targets[i], Some(i as u8), "{}", why());
                }
                ModuleKind::Trigger(_) => {
                    assert_eq!(targets[i], Some(0), "{}", why());
                    carrier = Some(i);
                }
                ModuleKind::Modifier => {
                    assert!(targets[i].is_none() || targets[i] == Some(0), "{}", why())
                }
            }
        }
        let mut preview = ShotPreview::default();
        sim.preview_volley(ArtificerId(0), 0, 0, 100, 60, &mut preview)
            .unwrap_or_else(|e| panic!("{}: preview {e:?}", why()));
        assert!(
            !preview.path.is_empty() || preview.impact.is_some(),
            "{}: empty preview",
            why()
        );
        let cast = if root.id == "brush" {
            let stroke = Stroke::from_slice(&[(24, 38), (46, 38), (58, 27)]).unwrap();
            sim.plan_stroke(ArtificerId(0), 0, &stroke)
                .unwrap_or_else(|e| panic!("{}: stroke {e:?}", why()));
            Act::CastStroke { slot: 0, stroke }
        } else {
            Act::Cast {
                slot: 0,
                power: 100,
            }
        };
        let mut events = vec![];
        let mut launched = 0;
        let mut restored = 0;
        for tick in 0..ticks {
            let input = TickInput {
                act: (tick == 0).then_some(cast),
                ..Default::default()
            };
            events.clear();
            sim.tick(input, &mut events);
            if tick == 0 {
                assert!(
                    events
                        .iter()
                        .any(|ev| matches!(ev, SimEvent::Cast { slot: 0, .. })),
                    "{}: {events:?}",
                    why()
                );
            }
            for event in &events {
                match event {
                    SimEvent::InputRejected { reason, .. } => {
                        panic!("{}: rejected at {tick}: {reason:?}", why())
                    }
                    SimEvent::BodySpawned { .. } => launched += 1,
                    _ => {}
                }
            }
            if tick == 0 || tick + 1 == ticks || checkpoint.is_some() {
                sim.check_cells()
                    .unwrap_or_else(|e| panic!("{}: cells at {tick}: {e:?}", why()));
                sim.check_actors()
                    .unwrap_or_else(|e| panic!("{}: actors at {tick}: {e:?}", why()));
            }
            if Some(tick) == checkpoint {
                let mut copy = Sim::restore(t.clone(), &sim.snapshot())
                    .unwrap_or_else(|e| panic!("{}: restore at {tick}: {e:?}", why()));
                assert_eq!(sim.state_hash(), copy.state_hash(), "{}: snapshot", why());
                let mut next = sim.clone();
                next.tick(TickInput::default(), &mut events);
                copy.tick(TickInput::default(), &mut events);
                assert_eq!(
                    next.state_hash(),
                    copy.state_hash(),
                    "{}: continuation",
                    why()
                );
                restored += 1;
            }
        }
        assert!(
            launched >= usize::from(counts[0]),
            "{}: root never fired",
            why()
        );
        if let Some(i) = carrier {
            let key = t.modules[usize::from(rail[i].module)].id.as_str();
            if !active[i] {
                assert_eq!(launched, 1, "{}: disabled branch launched", why());
            } else if matches!(key, "when_near" | "on_expire") {
                // A victim or the end of a field can be many turns away.
                // The persistent_triggers suite drives both to completion.
                assert!(
                    launched >= 2
                        || sim.pending_triggers().next().is_some()
                        || sim.body_adornments().any(|a| a.mine)
                        || matches!(root.id.as_str(), "liquid" | "brush"),
                    "{}: no persistent trigger or payload",
                    why()
                );
            } else {
                // A timed Line flashes immediately and spawns a separate marker.
                // Neither of those spawn events is a triggered payload.
                let marker = root.id == "line"
                    && matches!(
                        t.modules[usize::from(rail[i].module)].kind,
                        ModuleKind::Trigger(sim::tables::TriggerKind::Timer { .. })
                    );
                assert!(
                    launched >= 2 + usize::from(marker),
                    "{}: no payload after {ticks} ticks",
                    why()
                );
            }
        }
        self.restores += restored;
    }
}

struct Library {
    emitters: Vec<ModuleRef>,
    modifiers: Vec<ModuleRef>,
    triggers: Vec<ModuleRef>,
}

fn library(t: &Tables) -> Library {
    let mut emitters = Vec::new();
    let mut modifiers = Vec::new();
    let mut triggers = Vec::new();
    let mut n_emitters = 0;
    for (index, m) in t
        .modules
        .iter()
        .enumerate()
        .filter(|(_, m)| ui::workshop_rune(m))
    {
        let target = match m.kind {
            ModuleKind::Delivery(_) => {
                n_emitters += 1;
                &mut emitters
            }
            ModuleKind::Modifier => &mut modifiers,
            ModuleKind::Trigger(_) => &mut triggers,
        };
        let module = u8::try_from(index).unwrap();
        if m.materials.is_empty() {
            target.push(ModuleRef {
                module,
                material: None,
            });
        } else {
            target.extend(m.materials.iter().map(|&mat| ModuleRef {
                module,
                material: Some(mat),
            }));
        }
    }
    assert_eq!(n_emitters, 5);
    assert_eq!(triggers.len(), 8);
    Library {
        emitters,
        modifiers,
        triggers,
    }
}

#[test]
fn raw_retired_books_cannot_bypass_the_workshop_at_start_or_late_join() {
    let (t, books) = harness::play::content().unwrap();
    let current: Vec<_> = content::starter::books(&t)
        .unwrap()
        .into_iter()
        .map(|(b, _)| b)
        .collect();
    assert_eq!(books, current);
    assert!(books.iter().all(|b| sim::workshop_book(&t, b)));
    assert_eq!(t.default_spellbook, current[0]);
    let mut old = current[1].clone();
    let retired = t.modules.iter().position(|m| m.id == "brine").unwrap();
    old.spells[0] = content::starter::recipe(&t, 0, "gas").unwrap();
    // The book is full. Make room for the retired rune.
    old.spells[1].0.clear();
    old.spells[0].0.push(ModuleRef {
        module: retired as u8,
        material: None,
    });
    assert!(sim::validate_spellbook(&t, &old).is_ok());
    assert!(!sim::workshop_book(&t, &old));
    let converted = content::decode_spellbook_code(&content::spellbook_code(&old), &t).unwrap();
    assert_eq!(
        converted.spells[0],
        content::starter::recipe(&t, 0, "gas element:Acid").unwrap()
    );
    let level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(id, _)| *id == "drowned_apothecary")
        .unwrap()
        .1;
    let seats = [old, converted.clone()]
        .into_iter()
        .enumerate()
        .map(|(i, spellbook)| content::LocalSeat {
            team: sim::TeamId(i as u8),
            spellbook,
            skin: None,
        })
        .collect::<Vec<_>>();
    let (mut start, blobs) =
        content::local_start(7, sim::MatchConfig::duel(), &level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &t).unwrap();
    assert_eq!(init.seats[0].spellbook, t.default_spellbook);
    assert_eq!(init.seats[1].spellbook, converted);
    start.config.mode = MatchMode::Sandbox;
    let mut open = content::resolve_open_sandbox(&start, &blobs, &t).unwrap();
    assert_eq!(open.seats, init.seats);
    open.seats.clear();
    let mut received = Sim::new_open_sandbox(t, &open).unwrap();
    let mut expected = received.clone();
    for (i, seat) in start.seats.into_iter().enumerate() {
        let id = sim::SeatId(i as u8);
        let mut clean = seat.clone();
        clean.spellbook = init.seats[i].spellbook.clone();
        assert!(proto::LockstepSim::add_seat(
            &mut received,
            id,
            seat,
            None,
            &mut vec![]
        ));
        expected.add_seat(id, clean, None, &mut vec![]).unwrap();
        assert!(received.workshop_books_only());
        assert_eq!(received.state_hash(), expected.state_hash());
    }
}

#[test]
fn every_binding_changes_the_cast_or_is_explained_and_free() {
    let fixture = Fixture::new();
    let t = &fixture.tables;
    let Library {
        emitters,
        modifiers,
        triggers,
    } = library(t);
    let cooldown = |rail: &[ModuleRef]| sim::spell_cooldown_ticks(t, rail);
    let mut paid = 0;
    let mut idle = 0;
    for &e in &emitters {
        for &m in modifiers.iter().chain(&triggers).chain(&emitters) {
            let rail = [e, m];
            let why = || fixture.describe(&rail);
            let active = sim::rune_activity(t, &rail)[1];
            let same = sim::fixture::same_cast(t, &[e], &rail)
                .unwrap_or_else(|| panic!("{}: no compiled cast", why()));
            let delta = sim::spell_points(t, &rail) - sim::spell_points(t, &[e]);
            if active {
                paid += 1;
                assert!(delta > 0, "{}: active choice was free", why());
                if t.modules[usize::from(m.module)].id == "cooldown_up" {
                    assert!(cooldown(&rail) < cooldown(&[e]), "{}", why());
                } else {
                    assert!(!same, "{}: paid for the same cast", why());
                }
            } else {
                idle += 1;
                assert_eq!(delta, 0, "{}: paid for an Idle rune", why());
                assert!(same, "{}: Idle rune changed the cast", why());
                assert_eq!(cooldown(&rail), cooldown(&[e]), "{}", why());
                assert!(
                    ui::workshop_warnings(t, &rail)
                        .iter()
                        .any(|w| w.starts_with("Rune 2 (")
                            && w.split_once('·')
                                .is_some_and(|(_, reason)| !reason.trim().is_empty())),
                    "{}: Idle without a reason",
                    why()
                );
            }
        }
        // An unfinished trigger is Idle above. Connecting the payload must
        // compile an actual link, distinct from two simultaneous emissions.
        for &trigger in &triggers {
            for &payload in &emitters {
                let linked = [e, trigger, payload];
                let carrier = t.modules[usize::from(e.module)].id.as_str();
                let timing = t.modules[usize::from(trigger.module)].id.as_str();
                let expected = match timing {
                    "when_near" => carrier != "line",
                    "on_expire" => carrier == "gas",
                    _ => true,
                };
                assert_eq!(
                    &sim::rune_activity(t, &linked)[1..3],
                    &[expected; 2],
                    "{}",
                    fixture.describe(&linked)
                );
                if !expected {
                    assert_eq!(sim::fixture::same_cast(t, &linked, &[e]), Some(true));
                    assert_eq!(sim::spell_points(t, &linked), sim::spell_points(t, &[e]));
                    assert!(!ui::workshop_warnings(t, &linked).is_empty());
                }
                assert_eq!(
                    sim::fixture::same_cast(t, &linked, &[e, payload]),
                    Some(false),
                    "{}",
                    fixture.describe(&linked)
                );
            }
        }
    }
    eprintln!(
        "{paid} paid bindings, {idle} explained free choices, {} connected triggers",
        emitters.len().pow(2) * triggers.len()
    );
}

#[test]
fn ordered_modifiers_only_charge_for_effective_purchases() {
    let fixture = Fixture::new();
    let t = &fixture.tables;
    let Library {
        emitters,
        modifiers,
        ..
    } = library(t);
    for &e in &emitters {
        for &a in &modifiers {
            for &b in &modifiers {
                let rail = [e, a, b];
                let why = || fixture.describe(&rail);
                // Compare with only the winning choices. Removing a winning
                // variant from the full draft can revive a superseded one.
                let active: Vec<_> = rail
                    .into_iter()
                    .zip(sim::rune_activity(t, &rail))
                    .filter_map(|(r, on)| on.then_some(r))
                    .collect();
                if active.len() < rail.len() {
                    assert_eq!(
                        sim::fixture::same_cast(t, &active, &rail),
                        Some(true),
                        "{}",
                        why()
                    );
                    assert_eq!(
                        sim::spell_points(t, &rail),
                        sim::spell_points(t, &active),
                        "{}",
                        why()
                    );
                    assert_eq!(
                        sim::spell_weight(t, &rail),
                        sim::spell_weight(t, &active),
                        "{}",
                        why()
                    );
                    assert!(!ui::workshop_warnings(t, &rail).is_empty(), "{}", why());
                }
                for i in 1..active.len() {
                    let mut fewer = active.clone();
                    let key = &t.modules[usize::from(fewer.remove(i).module)].id;
                    if key == "cooldown_up" {
                        let delay = |rs| sim::spell_cooldown_ticks(t, rs);
                        assert!(delay(&active) < delay(&fewer), "{}", why());
                    } else {
                        assert_eq!(
                            sim::fixture::same_cast(t, &active, &fewer),
                            Some(false),
                            "{}: paid for {key}",
                            why()
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn all_visible_workshop_bindings_cast_and_preview() {
    let mut fixture = Fixture::new();
    let Library {
        emitters,
        modifiers,
        triggers,
    } = library(&fixture.tables);
    let bounce = *modifiers
        .iter()
        .find(|m| fixture.tables.modules[usize::from(m.module)].id == "bounce")
        .unwrap();
    let mut pairs = 0usize;
    for &e in &emitters {
        fixture.cast(&[e], 48, Some(1));
        for &a in &modifiers {
            fixture.cast(&[e, a], 48, Some(2));
            for &b in &modifiers {
                let sample = pairs.is_multiple_of(211);
                fixture.cast(&[e, a, b], if sample { 60 } else { 4 }, sample.then_some(3));
                pairs += 1;
            }
        }
    }
    let mut chains = 0usize;
    for &e in &emitters {
        for &trigger in &triggers {
            let bounce_needed = fixture.tables.modules[usize::from(e.module)].id == "ball"
                && fixture.tables.modules[usize::from(trigger.module)].id == "on_bounce";
            for &payload in &emitters {
                let mut rail = vec![e];
                if bounce_needed {
                    rail.push(bounce);
                }
                rail.extend([trigger, payload]);
                fixture.cast(&rail, 96, (chains.is_multiple_of(31)).then_some(15));
                chains += 1;
            }
        }
    }
    eprintln!(
        "Workshop: {} emitter bindings, {} modifier bindings, {} triggers. {} launch recipes, {} single modifiers, {pairs} ordered pairs, {chains} chains. {} casts, {} restores.",
        emitters.len(),
        modifiers.len(),
        triggers.len(),
        emitters.len(),
        emitters.len() * modifiers.len(),
        fixture.casts,
        fixture.restores
    );
}
