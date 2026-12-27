//! SIM 29. Every delayed link runs through a real spellbook and sim tick.
//! No scripted event injection or direct manipulation of simulation state.
use sim::view::{PendingTrigger, TriggerSource};
use sim::{
    Act, Level, MatId, MatchInit, MatchMode, Px, SandboxOp, SeatId, Sim, SimEvent, Stroke, Tables,
    TickInput, WindPreset,
};
use std::sync::{Arc, OnceLock};

fn tables() -> Arc<Tables> {
    static TABLES: OnceLock<Arc<Tables>> = OnceLock::new();
    TABLES
        .get_or_init(|| {
            Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
        })
        .clone()
}

fn init(recipe: &str) -> MatchInit {
    let t = tables();
    let mut init = MatchInit::duel(2817, &t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
    sim::validate_spellbook(&t, book).unwrap();
    init.level = Level::flat(320, 192);
    init.level.spawns = vec![(24, 74)];
    // The owner stands on the left ledge. Liquid must fall to the floor.
    init.level.cells[75 * 320..75 * 320 + 43].fill(MatId(1));
    init
}

fn sandbox(recipe: &str) -> Sim {
    Sim::new(tables(), &init(recipe)).unwrap()
}
fn cast() -> Act {
    Act::Cast {
        slot: 0,
        power: 100,
    }
}
fn dummy(x: u16, y: u16) -> Act {
    Act::Sandbox(SandboxOp::SpawnDummy { x, y })
}

fn tick(s: &mut Sim, act: Option<Act>) -> Vec<Px> {
    let mut ev = Vec::new();
    s.tick(
        TickInput {
            act,
            ..Default::default()
        },
        &mut ev,
    );
    ev.into_iter()
        .filter_map(|event| match event {
            SimEvent::InputRejected { reason, .. } => {
                panic!("tick {} rejected {reason:?}", s.tick_count())
            }
            SimEvent::BodySpawned { at, .. } => Some(at),
            _ => None,
        })
        .collect()
}

fn wait(s: &mut Sim, n: usize) -> Vec<Px> {
    let mut emitted = Vec::new();
    for _ in 0..n {
        emitted.extend(tick(s, None));
    }
    emitted
}

fn restored(s: &mut Sim) -> Sim {
    let bytes = s.snapshot();
    let (w, h) = s.size();
    assert!(bytes.len() <= usize::from(w) * usize::from(h) * 4 + 256 * 1024);
    let mut restored = Sim::restore(tables(), &bytes).expect("valid snapshot");
    assert_eq!(restored.state_hash(), s.state_hash());
    restored
}

fn only(s: &Sim) -> PendingTrigger {
    let mut triggers = s.pending_triggers();
    let first = triggers.next().expect("waiting for the delegated payload");
    assert!(triggers.next().is_none());
    first
}

#[test]
fn a_tripwire_uses_the_painted_bend_and_can_fire_only_once() {
    let mut s = sandbox("brush:Water when_near ball");
    let stroke = Stroke::from_slice(&[(56, 65), (75, 26), (123, 72)]).unwrap();
    assert_eq!(
        tick(&mut s, Some(Act::CastStroke { slot: 0, stroke })).len(),
        1
    );
    assert!(wait(&mut s, 15).is_empty());
    let marker = only(&s);
    assert_eq!(
        (marker.source, marker.total, marker.radius),
        (TriggerSource::Stroke, 600, 22)
    );
    let wire: Vec<_> = s.pending_wire(marker.id).collect();
    assert!(wire.len() <= 64);
    let mut all = Vec::new();
    assert_eq!(
        s.trigger_footprint(marker.id, |p| all.push(p)),
        Some(22 + 5)
    );
    assert!(
        all.len() > wire.len(),
        "the outer boundary needs the unsampled stroke"
    );
    assert!(all.iter().any(|p| p.x == 75 && p.y == 26));
    assert_eq!(wire.first(), Some(&Px { x: 56, y: 65 }));
    assert_eq!(wire.last(), Some(&Px { x: 123, y: 72 }));
    let mut copy = restored(&mut s);
    assert_eq!(wire, copy.pending_wire(marker.id).collect::<Vec<_>>());
    let mut restored_path = Vec::new();
    assert_eq!(
        copy.trigger_footprint(marker.id, |p| restored_path.push(p)),
        Some(27)
    );
    assert_eq!(all, restored_path);
    let hit = tick(&mut s, Some(dummy(75, 34)));
    assert_eq!(hit, tick(&mut copy, Some(dummy(75, 34))));
    assert_eq!(hit.len(), 1);
    assert!(
        (hit[0].x - 75).abs() <= 3 && (hit[0].y - 27).abs() <= 3,
        "{hit:?}"
    );
    assert_eq!(s.state_hash(), copy.state_hash());
    assert!(s.pending_triggers().next().is_none());
    assert!(wait(&mut s, 18).is_empty());
}

#[test]
fn cloud_follows_its_own_remaining_vapor_and_fires_on_fade() {
    let mut s = sandbox("gas element:Oil on_expire gas element:Fire");
    assert_eq!(tick(&mut s, Some(cast())).len(), 1);
    assert!(wait(&mut s, 41).is_empty());
    let marker = only(&s);
    assert_eq!(marker.source, TriggerSource::Cloud);
    assert!(marker.on_expire);
    assert_eq!(
        s.trigger_footprint(marker.id, |_| panic!("expiry has no sensor")),
        None
    );
    let mut copy = restored(&mut s);
    let mut activated = false;
    for _ in 0..900 {
        let out = tick(&mut s, None);
        assert_eq!(out, tick(&mut copy, None));
        if !out.is_empty() {
            assert_eq!(out.len(), 1);
            assert!(s.pending_triggers().next().is_none());
            activated = true;
            break;
        }
    }
    assert!(activated, "cloud never expired");
    assert_eq!(s.state_hash(), copy.state_hash());
    assert!(wait(&mut s, 15).is_empty());
    assert!(s.gas_snapshot().unwrap().flame.iter().any(|&f| f > 100));
}

#[test]
fn a_persistent_cloud_fires_at_the_touched_wisp_instead_of_the_nozzle() {
    let mut s = sandbox("gas duration_up when_near ball");
    tick(&mut s, Some(cast()));
    assert!(wait(&mut s, 42).is_empty());
    assert_eq!(only(&s).source, TriggerSource::Cloud);
    let mut wisps = Vec::new();
    let marker = only(&s);
    assert_eq!(s.trigger_footprint(marker.id, |p| wisps.push(p)), Some(22));
    assert!(wisps.len() > 1 && wisps.contains(&marker.at));
    assert!(tick(&mut s, Some(dummy(260, 74))).is_empty());
    let shot = tick(&mut s, Some(dummy(104, 74)));
    assert_eq!(shot.len(), 1);
    assert!((shot[0].x - 104).abs() <= 22);
    assert!(s.pending_triggers().next().is_none());
}

#[test]
fn the_trigger_follows_falling_water_not_the_jet_or_an_existing_lake() {
    let mut s = sandbox("liquid:Water duration_up when_near ball");
    let water = MatId(
        s.tables()
            .materials
            .iter()
            .position(|m| m.name == "Water")
            .unwrap() as u8,
    );
    for x in 240..316 {
        s.paint_cell(x, 190, water);
    }
    for y in 160..191 {
        s.paint_cell(210, y, MatId(1));
    }
    tick(&mut s, Some(cast()));
    wait(&mut s, 18);
    let mut copy = restored(&mut s);
    // The last cross-section falls 122 cells after the stream completes.
    assert!(wait(&mut s, 175).is_empty());
    assert!(wait(&mut copy, 175).is_empty());
    assert_eq!(s.state_hash(), copy.state_hash());
    let marker = only(&s);
    assert_eq!((marker.source, marker.total), (TriggerSource::Pool, 900));
    assert!(marker.at.y > 160, "did not follow flow {marker:?}");
    let mut pool = Vec::new();
    assert_eq!(s.trigger_footprint(marker.id, |p| pool.push(p)), Some(22));
    assert!(pool.len() > 1);
    assert_eq!(pool.first(), Some(&marker.at));
    let mut restored_pool = Vec::new();
    assert_eq!(
        copy.trigger_footprint(marker.id, |p| restored_pool.push(p)),
        Some(22)
    );
    assert_eq!(pool, restored_pool);
    assert_eq!(marker, only(&copy));
    assert!(
        pool.iter().all(|p| p.x < 210 && p.y > 160),
        "independent water must not extend the sensor"
    );
    assert!(tick(&mut s, Some(dummy(280, 190))).is_empty());
    assert!(tick(&mut s, Some(dummy(130, 74))).is_empty());
    let mut resumed = restored(&mut s);
    let impact = tick(&mut s, Some(dummy(110, 190)));
    assert_eq!(impact, tick(&mut resumed, Some(dummy(110, 190))));
    assert_eq!(impact.len(), 1);
    assert!(impact[0].y > 160, "fired at the nozzle {impact:?}");
    assert!(s.pending_triggers().next().is_none());
}

#[test]
fn anchored_field_takes_precedence_and_its_timer_survives_restore() {
    let mut s = sandbox("gas black_hole on_expire ball");
    tick(&mut s, Some(cast()));
    assert!(wait(&mut s, 44).is_empty());
    let marker = only(&s);
    assert_eq!((marker.source, marker.total), (TriggerSource::Field, 300));
    assert!(marker.on_expire);
    let point = s.active_phenomena().next().unwrap().at;
    assert_eq!(point, marker.at);
    let mut copy = restored(&mut s);
    let remaining = usize::from(marker.left);
    assert!(wait(&mut s, remaining).is_empty());
    assert!(wait(&mut copy, remaining).is_empty());
    assert!(s.active_phenomena().next().is_none());
    assert_eq!(tick(&mut s, None), [point]);
    assert_eq!(tick(&mut copy, None), [point]);
    assert_eq!(copy.state_hash(), s.state_hash());
    assert!(s.pending_triggers().next().is_none());
}

#[test]
fn five_large_jets_share_the_bound_and_disappear_when_drained() {
    let spell = format!(
        "liquid:Water split split split split {}{}when_near ball",
        "range_up ".repeat(20),
        "size_up ".repeat(20)
    );
    let mut init = init(&spell);
    init.level = Level::flat(720, 512);
    init.level.spawns = vec![(24, 264)];
    // A narrow footrest leaves all five paths clear, including the two
    // downward rays that would hit a wide platform inside the nozzle gap.
    init.level.cells[265 * 720..265 * 720 + 28].fill(MatId(1));
    let mut s = Sim::new(tables(), &init).unwrap();
    assert_eq!(tick(&mut s, Some(cast())).len(), 5);
    assert!(wait(&mut s, 19).is_empty());
    let mut copy = restored(&mut s);
    assert!(wait(&mut s, 24).is_empty());
    assert!(wait(&mut copy, 24).is_empty());
    assert_eq!(s.state_hash(), copy.state_hash());
    let markers: Vec<_> = s.pending_triggers().collect();
    assert_eq!(markers.len(), 5);
    assert!(markers.iter().all(|w| w.source == TriggerSource::Pool));
    assert!(markers.windows(2).all(|pair| pair[0].id != pair[1].id));
    let water = MatId(
        tables()
            .materials
            .iter()
            .position(|m| m.name == "Water")
            .unwrap() as u8,
    );
    let wet: Vec<_> = s
        .cells()
        .iter()
        .enumerate()
        .filter_map(|(i, c)| (c.mat == water).then_some(i))
        .collect();
    assert!(wet.len() > 4096, "only {} water cells", wet.len());
    let mut resumed = restored(&mut s);
    for sim in [&mut s, &mut resumed] {
        for &i in &wet {
            sim.paint_cell((i % 720) as u16, (i / 720) as u16, MatId::AIR);
        }
        assert!(tick(sim, None).is_empty());
        assert_eq!(sim.pending_triggers().count(), 0);
    }
    assert_eq!(s.state_hash(), resumed.state_hash());
}

#[test]
fn field_near_uses_the_original_owner_and_never_recharges_the_slot() {
    let mut s = sandbox("line repulsion when_near ball");
    assert_eq!(tick(&mut s, Some(cast())).len(), 1);
    let original = s.artificers()[0].cooldowns;
    let p = only(&s);
    assert_eq!(p.source, TriggerSource::Field);
    assert!(!p.on_expire);
    let mut copy = restored(&mut s);
    let trigger = dummy(p.at.x as u16 + 7, p.at.y as u16 + 6);
    assert_eq!(tick(&mut s, Some(trigger)), [p.at]);
    assert_eq!(tick(&mut copy, Some(trigger)), [p.at]);
    assert_eq!(s.state_hash(), copy.state_hash());
    assert_eq!(s.bodies()[0].owner, sim::ArtificerId(0));
    assert_eq!(s.artificers()[0].cooldowns, original);
    assert!(wait(&mut s, 5).is_empty());
}

#[test]
fn caster_grace_begins_after_the_wire_finishes_and_seat_release_cancels_it() {
    let mut s = sandbox("brush:Water when_near ball");
    let stroke = Stroke::from_slice(&[(24, 67)]).unwrap();
    tick(&mut s, Some(Act::CastStroke { slot: 0, stroke }));
    assert!(wait(&mut s, 59).is_empty());
    assert_eq!(tick(&mut s, None).len(), 1);

    for recipe in [
        "brush:Water when_near ball",
        "gas when_near ball",
        "liquid:Water when_near ball",
        "line repulsion on_expire ball",
    ] {
        let mut live = Sim::new_open_sandbox(tables(), &init(recipe)).unwrap();
        tick(&mut live, Some(cast()));
        wait(&mut live, 44);
        assert_eq!(live.pending_triggers().count(), 1, "{recipe}");
        live.remove_seat(SeatId(0));
        assert!(live.pending_triggers().next().is_none());
        restored(&mut live);
    }
}

#[test]
fn eviction_cancels_expiry_and_branching_rays_each_own_one_release() {
    let mut pair = sandbox("line split black_hole on_expire ball");
    assert_eq!(tick(&mut pair, Some(cast())).len(), 2);
    let centres: Vec<_> = pair.pending_triggers().map(|p| p.at).collect();
    assert_eq!(centres.len(), 2);
    assert_ne!(centres[0], centres[1]);
    assert_eq!(wait(&mut pair, 300), centres);

    let mut s = sandbox("line black_hole on_expire ball");
    tick(&mut s, Some(Act::Sandbox(SandboxOp::NoCooldowns(true))));
    for _ in 0..17 {
        assert_eq!(tick(&mut s, Some(cast())).len(), 1);
    }
    assert_eq!(s.pending_triggers().count(), 16);
    let mut replay = restored(&mut s);
    assert_eq!(wait(&mut replay, 300).len(), 16);
}

#[test]
fn turn_based_hold_does_not_block_quiescence_and_durations_expire() {
    let mut init = init("brush:Water duration_up when_near ball");
    init.config.mode = MatchMode::Duel;
    init.config.phase_ticks = sim::PhaseTicks {
        intro: 1,
        action: Some(2),
        retreat: 1,
        chaos_min: 1,
        chaos_cap: 12,
        resolve: 1,
    };
    let mut enemy = init.seats[0].clone();
    enemy.team = sim::TeamId(1);
    init.seats.push(enemy);
    init.level.spawns.push((298, 190));
    let mut s = Sim::new(tables(), &init).unwrap();
    tick(&mut s, None);
    let stroke = Stroke::from_slice(&[(136, 60)]).unwrap();
    assert_eq!(
        tick(&mut s, Some(Act::CastStroke { slot: 0, stroke })).len(),
        1
    );
    assert_eq!(only(&s).left, 3);
    assert!(wait(&mut s, 960).is_empty());
    assert!(s.turn().turn >= 3);
    assert!(s.pending_triggers().next().is_none());
}
