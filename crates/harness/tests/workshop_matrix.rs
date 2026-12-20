//! Exercise the shipped workshop through the public sim, including modifier
//! orders with an idle or superseded rune that remain legal to enter by drag.
//! The broad sweep runs through launch and first contact. Longer samples cover
//! fuse expiry, channel completion, mines, echoes, and live snapshot restore.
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
        let mut carrier = None;
        for (i, m) in rail.iter().enumerate() {
            match t.modules[usize::from(m.module)].kind {
                ModuleKind::Delivery(_) => {
                    assert!(counts[i] > 0, "{}: missing compiled emitter {i}", why());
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
        self.restores += restored;
    }
}

#[test]
fn all_visible_workshop_bindings_cast_and_preview() {
    let mut fixture = Fixture::new();
    let mut emitters = Vec::new();
    let mut modifiers = Vec::new();
    let mut triggers = Vec::new();
    let mut n_emitters = 0;
    let mut n_modifiers = 0;
    for (index, m) in fixture
        .tables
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
            ModuleKind::Modifier => {
                n_modifiers += 1;
                &mut modifiers
            }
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
    assert_eq!(triggers.len(), 6);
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
        "Workshop: {n_emitters} emitters ({} bindings), {n_modifiers} modifiers ({} bindings), {} triggers. {} launch recipes, {} single modifiers, {pairs} ordered pairs, {chains} chains. {} casts, {} restores.",
        emitters.len(),
        modifiers.len(),
        triggers.len(),
        emitters.len(),
        emitters.len() * modifiers.len(),
        fixture.casts,
        fixture.restores
    );
}
