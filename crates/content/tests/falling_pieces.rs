//! Actual authored maps through the same resolver and snapshot path as the game.
use sim::{
    Act, MatId, MatchConfig, MatchInit, MatchMode, Phase, SandboxOp, Sim, SimEvent, Tables, TeamId,
    TickInput, buttons,
};
use std::sync::{Arc, OnceLock};

fn tables() -> Arc<Tables> {
    static T: OnceLock<Arc<Tables>> = OnceLock::new();
    T.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    })
    .clone()
}
fn level(id: &str) -> content::LevelData {
    content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(name, _)| *name == id)
        .unwrap()
        .1
}
fn init(data: &content::LevelData) -> MatchInit {
    let t = tables();
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: TeamId(i),
        spellbook: t.default_spellbook.clone(),
        skin: None,
    });
    let (start, blobs) = content::local_start(4, MatchConfig::duel(), data, &seats).unwrap();
    content::resolve(&start, &blobs, &t).unwrap()
}
fn world(id: &str) -> Sim {
    let mut init = init(&level(id));
    init.config.mode = MatchMode::Sandbox;
    init.seats.truncate(1);
    Sim::new(tables(), &init).unwrap()
}
fn tick(s: &mut Sim) -> Vec<SimEvent> {
    let mut events = Vec::new();
    s.tick(TickInput::default(), &mut events);
    events
}
fn cut(s: &mut Sim, x: u16, y: u16, w: u16, h: u16) {
    for j in y..y + h {
        for i in x..x + w {
            s.paint_cell(i, j, MatId::AIR);
        }
    }
}
const GALLOWS: &str = "gallows_bridges";
const SHELF: &str = "drowned_apothecary";
const FIRE: &str = "frozen_reliquary";

#[test]
fn only_the_exact_shipped_level_selects_the_pieces() {
    for (id, mut map) in content::builtin::levels().unwrap() {
        let count = match id {
            GALLOWS => 7,
            SHELF => 4,
            FIRE => 2,
            "powder_mill" => 4,
            "crystal_conduit" => 2,
            "alchemists_cistern" => 2,
            "volcanic_forge" => 3,
            "acid_catacombs" => 5,
            "skyforge_aqueducts" => 2,
            "obsidian_spire" => 8,
            "belltower_foundry" => 5,
            "sunken_orchard" => 4,
            _ => 0,
        };
        let setup = init(&map);
        let mut s = Sim::new(tables(), &setup).unwrap();
        assert_eq!(s.piece_counts(), [count, 0, 0], "{id}");
        if count == 0 {
            continue;
        }
        for _ in 0..100 {
            tick(&mut s);
        }
        assert_eq!(s.piece_counts(), [count, 0, 0], "spontaneous fall on {id}");
        assert_eq!(s.piece_set(), Some(map.blob_hash().unwrap()));
        // Change a single unrelated sky cell, keeping the title and all the props.
        let i = map.cells.iter().position(|&m| m == MatId::AIR).unwrap();
        map.cells[i] = MatId(2);
        assert!(init(&map).level.piece_set.is_none());
    }
}

#[test]
fn two_chain_brazier_waits_for_both_cuts() {
    let mut s = world(FIRE);
    cut(&mut s, 68, 88, 2, 1);
    for _ in 0..15 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [2, 0, 0]);
    cut(&mut s, 92, 86, 2, 1);
    tick(&mut s);
    assert_eq!(s.piece_counts(), [1, 1, 0]);
    for _ in 0..66 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [1, 0, 1]);
}

#[test]
fn two_shelves_drop_together_and_a_late_join_sees_the_same_fall() {
    let map = level(SHELF);
    let hash = map.blob_hash().unwrap();
    let mut setup = init(&map);
    setup.config.mode = MatchMode::Sandbox;
    let mut s = Sim::new_open_sandbox(tables(), &setup).unwrap();
    for x in [209, 301] {
        cut(&mut s, x, 26, 2, 1);
    }
    for _ in 0..12 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [2, 2, 0]);
    let bytes = content::snapshot::encode_open(&s, hash).unwrap();
    assert!(bytes.len() <= 1 << 20);
    let mut copy = content::snapshot::restore_open(tables(), &bytes, hash, s.size()).unwrap();
    for _ in 0..130 {
        assert_eq!(tick(&mut s), tick(&mut copy));
        assert_eq!(s.state_hash(), copy.state_hash());
    }
    assert_eq!(s.piece_counts(), [2, 0, 2]);
}

#[test]
fn a_cut_during_the_fall_never_recreates_a_plank() {
    let mut s = world(GALLOWS);
    let wood = |s: &Sim| s.cells().iter().filter(|c| c.mat == MatId(4)).count();
    cut(&mut s, 177, 126, 1, 12);
    for _ in 0..6 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [7, 0, 0]);
    cut(&mut s, 230, 118, 1, 10);
    for _ in 0..12 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [6, 1, 0]);
    let before = wood(&s);
    cut(&mut s, 196, 130, 3, 16);
    assert!(wood(&s) < before);
    // The cut splits the span in the air. The smaller half crumbles, the larger falls on.
    tick(&mut s);
    let left = wood(&s);
    let (lo, hi, _) = s.falling_pieces().next().unwrap();
    assert!(hi < 196 || lo > 198, "both halves still fall: {lo} to {hi}");
    for _ in 0..12 {
        tick(&mut s);
        assert_eq!(wood(&s), left);
    }
}

#[test]
fn rider_can_jump_clear_of_the_falling_span() {
    let mut setup = init(&level(GALLOWS));
    setup.config.mode = MatchMode::Sandbox;
    setup.seats.truncate(1);
    setup.level.spawns[0] = (200, 130);
    let mut s = Sim::new(tables(), &setup).unwrap();
    for _ in 0..8 {
        tick(&mut s);
    }
    let y = s.artificers()[0].pos.y;
    cut(&mut s, 177, 126, 1, 12);
    cut(&mut s, 230, 118, 1, 10);
    for _ in 0..24 {
        tick(&mut s);
    }
    let a = s.artificers()[0];
    assert!(a.pos.y >= y + 16 && a.grounded, "{a:?}");
    s.tick(
        TickInput {
            buttons: buttons::HOVER,
            ..Default::default()
        },
        &mut Vec::new(),
    );
    assert!(s.artificers()[0].vy < 0);
    assert!(!s.artificers()[0].grounded);
}

#[test]
fn a_crowd_takes_one_direct_impact_each() {
    let mut s = world(GALLOWS);
    for x in [250, 261] {
        s.tick(
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y: 117 })),
                ..Default::default()
            },
            &mut vec![],
        );
    }
    cut(&mut s, 238, 95, 2, 1);
    let mut hits = vec![];
    for _ in 0..50 {
        for e in tick(&mut s) {
            if let SimEvent::Damage {
                artificer,
                kind: sim::DamageKind::Impact,
                cause: sim::DamageCause::Crush,
                ticked: false,
                by: None,
                ..
            } = e
            {
                hits.push(artificer.0);
            }
        }
    }
    assert_eq!(hits, [1, 2]);
}

#[test]
fn a_heavy_brazier_is_not_capped_at_one_health_bar() {
    let mut s = world(FIRE);
    for x in 70..94 {
        s.paint_cell(x, 173, MatId(2));
    }
    s.tick(
        TickInput {
            act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x: 82, y: 172 })),
            ..Default::default()
        },
        &mut vec![],
    );
    cut(&mut s, 68, 88, 2, 1);
    cut(&mut s, 92, 86, 2, 1);
    for _ in 0..60 {
        for e in tick(&mut s) {
            if let SimEvent::Damage {
                cause: sim::DamageCause::Crush,
                amount,
                ..
            } = e
            {
                assert!(amount > 120, "{amount}");
                return;
            }
        }
    }
    panic!("the brazier missed the staged target");
}

#[test]
fn all_supports_can_fail_together_within_the_join_budget() {
    let t = tables();
    for (name, map) in content::builtin::levels().unwrap() {
        let mut setup = init(&map);
        let Some(set) = t
            .piece_sets
            .iter()
            .find(|set| Some(set.level) == setup.level.piece_set)
        else {
            continue;
        };
        setup.config.mode = MatchMode::Live;
        setup.config.hp = 30_000;
        let mut s = Sim::new(t.clone(), &setup).unwrap();
        for _ in 0..120 {
            tick(&mut s);
        }
        for piece in &set.pieces {
            for support in &piece.supports {
                let strip = &support.strip;
                for (i, &m) in strip.cells.iter().enumerate() {
                    if m != MatId::AIR {
                        let (x, y) = strip.position(i);
                        s.paint_cell(x, y, MatId::AIR);
                    }
                }
            }
        }
        let first = tick(&mut s);
        assert_eq!(
            first
                .iter()
                .filter(|e| matches!(e, SimEvent::SupportLost { .. }))
                .count(),
            set.pieces.len(),
            "{name}"
        );
        assert_eq!(s.piece_counts(), [0, set.pieces.len() as u8, 0], "{name}");
        let mut other = Sim::restore(t.clone(), &s.snapshot()).unwrap();
        let mut raw_max = 0;
        let mut zip_max = 0;
        let mut moving = 0;
        for frame in 0..260 {
            if frame % 32 == 0 || frame == 1 {
                let raw = s.snapshot();
                raw_max = raw_max.max(raw.len() + 20);
                let mut message = Vec::from(*b"ARH\x01");
                message.extend_from_slice(&set.level.0.to_le_bytes());
                message.extend_from_slice(&raw);
                zip_max =
                    zip_max.max(miniz_oxide::deflate::compress_to_vec_zlib(&message, 6).len());
            }
            moving += u32::from(s.piece_counts()[1] > 0);
            assert_eq!(tick(&mut s), tick(&mut other), "{name} {frame}");
            assert_eq!(s.state_hash(), other.state_hash(), "{name} {frame}");
            s.check_cells().unwrap();
            s.check_actors().unwrap();
        }
        println!(
            "{name} pieces={} moving={moving} raw={raw_max} zipped={zip_max}",
            set.pieces.len()
        );
        assert_eq!(s.piece_counts()[1], 0, "{name}");
        assert!(raw_max <= content::snapshot::MAX_RAW_BYTES);
        assert!(zip_max <= content::snapshot::MAX_COMPRESSED_BYTES);
    }
}

#[test]
fn a_forged_map_header_cannot_install_a_rig_on_another_map() {
    let map = level(GALLOWS);
    let mut setup = init(&map);
    setup.config.mode = MatchMode::Sandbox;
    let world = Sim::new_open_sandbox(tables(), &setup).unwrap();
    let forged = sim::BlobHash(42);
    let bytes = content::snapshot::encode_open(&world, forged).unwrap();
    assert!(content::snapshot::restore_open(tables(), &bytes, forged, world.size()).is_err());
}

#[test]
fn the_supported_stub_cannot_hold_a_severed_piece() {
    let mut s = world(GALLOWS);
    cut(&mut s, 242, 74, 2, 26);
    tick(&mut s);
    assert_eq!(s.piece_counts(), [6, 1, 0]);
    for _ in 0..10 {
        tick(&mut s);
    }
    assert_eq!(s.cells()[76 * 512 + 240].mat, MatId(4));
    assert_ne!(s.cells()[76 * 512 + 250].mat, MatId(4));

    let mut s = world(GALLOWS);
    cut(&mut s, 200, 120, 2, 20);
    for _ in 0..10 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [7, 0, 0], "both halves are still held");
    cut(&mut s, 230, 118, 1, 10);
    for _ in 0..10 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [6, 1, 0]);
    assert_eq!(s.cells()[133 * 512 + 190].mat, MatId(4));
    assert_ne!(s.cells()[131 * 512 + 209].mat, MatId(4));
    let mut resumed = Sim::restore(tables(), &s.snapshot()).unwrap();
    for world in [&mut s, &mut resumed] {
        cut(world, 177, 126, 1, 12);
        let events = tick(world);
        assert_ne!(
            world.cells()[133 * 512 + 190].mat,
            MatId(4),
            "the cut stub crumbles"
        );
        assert!(
            !events
                .iter()
                .any(|e| matches!(e, SimEvent::SupportLost { .. }))
        );
    }
    assert_eq!(s.state_hash(), resumed.state_hash());
}

#[test]
fn fire_releases_the_beam_and_span_without_embers_propping_them_up() {
    // The span starts at row 135 and is all on fire: it falls a while and then frays into embers.
    for (x, rects, goal, body) in [
        (
            181,
            [(178, 124, 50, 4), (185, 128, 20, 3)],
            145,
            (181..227, 123..176),
        ),
        (
            240,
            [(238, 72, 34, 4), (236, 84, 2, 20)],
            108,
            (240..274, 76..108),
        ),
    ] {
        let mut s = world(GALLOWS);
        for (left, top, w, h) in rects {
            for j in top..top + h {
                for i in left..left + w {
                    s.paint_cell(i, j, MatId(26));
                }
            }
        }
        let mut bottom = 0;
        for _ in 0..500 {
            tick(&mut s);
            if let Some((_, _, y)) = s
                .falling_pieces()
                .find(|&(lo, _, _)| (x..x + 46).contains(&lo))
            {
                bottom = bottom.max(y);
            } else if bottom != 0 {
                break;
            }
        }
        assert!(bottom >= goal, "{x} stopped at {bottom}");
        for _ in 0..200 {
            tick(&mut s);
        }
        assert_eq!(
            count_in(&s, body.0, body.1, &[4]),
            0,
            "wood of {x} hangs on"
        );
    }
}

#[test]
fn flying_shards_and_a_holed_powder_barrel_do_not_act_as_ground() {
    for (id, hook, y, damage, goal) in [
        (GALLOWS, 91, 79, (92, 0, 1, 12), 137),
        (GALLOWS, 91, 79, (92, 9, 1, 12), 137),
        (GALLOWS, 91, 79, (88, -2, 1, 14), 137),
        (SHELF, 209, 26, (209, 3, 4, 0), 162),
    ] {
        let mut s = world(id);
        cut(&mut s, hook, y, 2, 1);
        for _ in 0..12 {
            tick(&mut s);
        }
        let mut row = s.falling_pieces().next().unwrap().2;
        let (x, up, h, material) = damage;
        for j in 0..h {
            s.paint_cell(x, row.wrapping_add_signed(-up) + j, MatId(material));
        }
        for _ in 0..120 {
            tick(&mut s);
            if let Some((_, _, y)) = s.falling_pieces().next() {
                row = y;
            } else {
                break;
            }
        }
        assert!(row >= goal, "{damage:?} stopped at {row}");
    }
}

#[test]
fn the_foundry_bell_rings_once_clear_of_the_clock() {
    let mut s = world("belltower_foundry");
    cut(&mut s, 377, 128, 15, 1);
    let mut bells = 0;
    let mut distance = 0;
    for _ in 0..105 {
        for e in tick(&mut s) {
            if matches!(e, SimEvent::SupportLost { bell: true, .. }) {
                bells += 1;
            }
        }
        if let Some((_, _, bottom)) = s.falling_pieces().find(|&(x, _, _)| x == 332) {
            distance = bottom - 215;
        }
    }
    assert_eq!(bells, 1);
    assert!(distance > 100, "bell fell only {distance} px");
    assert_eq!(s.cells()[117 * 768 + 384].mat, MatId(5));
}

#[test]
fn orchard_fruit_drop_one_at_a_time_and_old_copies_are_unchanged() {
    let old = content::builtin::former_levels()
        .unwrap()
        .into_iter()
        .find(|(name, _)| *name == "sunken_orchard")
        .unwrap()
        .1;
    assert!(init(&old).level.piece_set.is_none());
    let new = level("sunken_orchard");
    assert_eq!(old.meta, new.meta);
    for (i, (before, after)) in old.cells.iter().zip(&new.cells).enumerate() {
        if before != after {
            assert!((224..=283).contains(&(i / 1024)));
            assert!(i % 1024 <= 54 || i % 1024 >= 969);
        }
    }
    for (x, y, w) in [(36, 238, 5), (983, 238, 5), (301, 270, 9), (714, 270, 9)] {
        let mut s = world("sunken_orchard");
        cut(&mut s, x, y, w, 1);
        let mut row = 0;
        for _ in 0..45 {
            tick(&mut s);
            if let Some((_, _, bottom)) = s.falling_pieces().next() {
                row = bottom;
            }
        }
        if y == 238 {
            assert!(row >= 284, "outside fruit stopped at {row}");
        }
        assert_eq!(s.piece_counts(), [3, 0, 1], "stem at {x}");
    }
}

#[test]
fn a_chip_cannot_spend_the_bells_drop_or_its_sound() {
    let mut s = world("belltower_foundry");
    cut(&mut s, 344, 178, 2, 16);
    for _ in 0..10 {
        assert!(
            !tick(&mut s)
                .iter()
                .any(|e| matches!(e, SimEvent::SupportLost { bell: true, .. }))
        );
    }
    assert_eq!(s.piece_counts(), [5, 0, 0]);
    cut(&mut s, 377, 128, 15, 1);
    assert!(
        tick(&mut s)
            .iter()
            .any(|e| matches!(e, SimEvent::SupportLost { bell: true, .. }))
    );
    assert_eq!(s.piece_counts(), [4, 1, 0]);
}

/// The bell's clapper hangs in lava, sealed off from the frame. It must not float once the lava
/// around it has run out, whether or not the frame has a hole.
#[test]
fn a_clapper_does_not_float_without_its_bell() {
    for nick in [true, false] {
        let at = |s: &Sim| s.cells()[170 * 768 + 384].mat;
        let mut s = world("belltower_foundry");
        let start = at(&s);
        assert_ne!(start, MatId::AIR);
        if nick {
            // A nick in the rim leaves the lava and the clapper alone.
            cut(&mut s, 334, 185, 2, 2);
            for _ in 0..30 {
                tick(&mut s);
            }
            assert_eq!(at(&s), start);
        }
        // Empty the lava around it.
        for y in 155..184 {
            for x in 350..420 {
                if s.cells()[y * 768 + x].mat == MatId(18) {
                    s.paint_cell(x as u16, y as u16, MatId::AIR);
                }
            }
        }
        tick(&mut s);
        let t = tables();
        let solids = (158..181)
            .flat_map(|y| (366..403).map(move |x| (x, y)))
            .filter(|&(x, y)| t.mat(s.cells()[y * 768 + x].mat).unwrap().phase == Phase::Solid)
            .count();
        assert_eq!(solids, 0, "nick {nick}");
        assert_eq!(s.piece_counts(), [5, 0, 0]);
    }
}

fn count_in(s: &Sim, x: std::ops::Range<usize>, y: std::ops::Range<usize>, mats: &[u8]) -> usize {
    let w = usize::from(s.size().0);
    y.flat_map(|y| x.clone().map(move |x| y * w + x))
        .filter(|&i| mats.contains(&s.cells()[i].mat.0))
        .count()
}

#[test]
fn only_one_half_falls_when_both_ends_of_a_split_span_go_at_once() {
    let mut s = world(GALLOWS);
    cut(&mut s, 200, 120, 2, 20);
    for _ in 0..5 {
        tick(&mut s);
    }
    assert_eq!(s.piece_counts(), [7, 0, 0]);
    cut(&mut s, 177, 126, 1, 12);
    cut(&mut s, 230, 118, 1, 10);
    tick(&mut s);
    assert_eq!(s.piece_counts(), [6, 1, 0]);
    let (lo, hi, _) = s.falling_pieces().next().unwrap();
    assert!((lo, hi) == (202, 226), "{lo} to {hi}");
    assert_eq!(
        count_in(&s, 181..200, 120..140, &[4]),
        0,
        "the other half crumbles"
    );
}

#[test]
fn a_last_pixel_of_the_bell_neither_rings_nor_falls() {
    let t = tables();
    let mut s = world("belltower_foundry");
    let key = s.piece_set().unwrap();
    let set = t.piece_sets.iter().find(|set| set.level == key).unwrap();
    let bell = set.pieces.iter().find(|p| p.bell).unwrap();
    let last = bell.supports[0].joints[0].1;
    for &i in &bell.occupied {
        if i != last {
            let (x, y) = bell.body.position(usize::from(i));
            s.paint_cell(x, y, MatId::AIR);
        }
    }
    cut(&mut s, 377, 128, 15, 1);
    let events = tick(&mut s);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, SimEvent::SupportLost { .. }))
    );
    assert_eq!(s.piece_counts(), [4, 0, 1]);
    let (x, y) = bell.body.position(usize::from(last));
    let at = s.cells()[usize::from(y) * 768 + usize::from(x)].mat;
    assert_ne!(at, bell.body.cells[usize::from(last)], "it hangs on");
}

/// What is left of a rope below the cut goes too, also while the piece hangs on another support.
#[test]
fn cut_off_ends_of_a_support_do_not_float() {
    for (id, (x, y, w, h), below) in [
        ("belltower_foundry", (377, 128, 15, 1), (377..392, 129..132)),
        (GALLOWS, (238, 95, 2, 1), (238..240, 76..95)),
        (SHELF, (209, 26, 2, 1), (209..211, 27..33)),
        (FIRE, (68, 88, 2, 1), (68..70, 87..88)),
    ] {
        let mut s = world(id);
        let solids = [2, 3, 4, 5, 6, 7];
        let all = below.0.len() * below.1.len();
        assert_eq!(
            count_in(&s, below.0.clone(), below.1.clone(), &solids),
            all,
            "{id}"
        );
        cut(&mut s, x, y, w, h);
        tick(&mut s);
        let left = count_in(&s, below.0, below.1, &solids);
        // The brazier's chain keeps its upper end: that hangs from the roof.
        assert_eq!(left, if id == FIRE { all } else { 0 }, "{id}");
    }
}

#[test]
fn a_falling_part_takes_only_its_own_contents() {
    let mut s = world(SHELF);
    let oil = |s: &Sim| count_in(s, 217..230, 33..48, &[16]);
    assert_eq!(oil(&s), 44);
    cut(&mut s, 202, 44, 1, 3);
    cut(&mut s, 217, 44, 1, 3);
    tick(&mut s);
    assert_eq!(s.piece_counts(), [3, 1, 0]);
    let (lo, hi, _) = s.falling_pieces().next().unwrap();
    assert!(lo == 190 && hi < 202, "{lo} to {hi}");
    // The middle still hangs, the right end is rubble and its oil is on its own.
    assert_eq!(count_in(&s, 203..217, 44..47, &[4]), 42);
    assert_eq!(count_in(&s, 218..230, 33..47, &[4, 7]), 0);
}

#[test]
fn a_clapper_does_not_outlast_the_whole_frame() {
    let t = tables();
    let mut s = world("belltower_foundry");
    let key = s.piece_set().unwrap();
    let set = t.piece_sets.iter().find(|set| set.level == key).unwrap();
    let bell = set.pieces.iter().find(|p| p.bell).unwrap();
    for (i, _) in bell.frame.iter().enumerate().filter(|(_, frame)| **frame) {
        let (x, y) = bell.body.position(i);
        s.paint_cell(x, y, MatId::AIR);
    }
    tick(&mut s);
    assert_eq!(s.piece_counts(), [4, 0, 1]);
    assert_ne!(s.cells()[170 * 768 + 384].mat, MatId(6));
    let solid = |m: MatId| t.mat(m).unwrap().phase == Phase::Solid;
    let left = bell.occupied.iter().filter(|&&i| {
        let (x, y) = bell.body.position(usize::from(i));
        solid(s.cells()[usize::from(y) * 768 + usize::from(x)].mat)
    });
    assert_eq!(left.count(), 0);
}

#[test]
fn a_falling_bath_takes_along_who_stands_in_it() {
    let mut s = world("acid_catacombs");
    let floor = 46 + 22;
    s.tick(
        TickInput {
            act: Some(Act::Sandbox(SandboxOp::SpawnDummy {
                x: 80,
                y: floor - 1,
            })),
            ..Default::default()
        },
        &mut vec![],
    );
    for _ in 0..5 {
        tick(&mut s);
    }
    let start = s.artificers()[1].pos.y;
    cut(&mut s, 66, 30, 2, 1);
    cut(&mut s, 92, 30, 2, 1);
    for _ in 0..30 {
        let events = tick(&mut s);
        let crush = |e: &SimEvent| {
            matches!(
                e,
                SimEvent::Damage {
                    cause: sim::DamageCause::Crush,
                    ..
                }
            )
        };
        assert!(!events.iter().any(crush));
        s.check_actors().unwrap();
    }
    let (_, _, bottom) = s.falling_pieces().next().unwrap();
    let drop = i32::from(bottom) - (46 + 27);
    let moved = s.artificers()[1].pos.y - start;
    assert!(
        drop > 20 && (drop - moved).abs() <= 2,
        "bath {drop}, player {moved}"
    );
}

/// The powder lamp hangs beside and above the bell. Its fall must not keep the bell up, however
/// close together the two are cut.
#[test]
fn a_falling_lamp_does_not_hold_the_bell() {
    let rings = |s: &mut Sim| {
        let events = tick(s);
        let bell = |e: &SimEvent| matches!(e, SimEvent::SupportLost { bell: true, .. });
        events.iter().any(bell)
    };
    for trimmed in [false, true] {
        for wait in [0, 1, 2, 12, 30, 45] {
            let mut s = world("belltower_foundry");
            if trimmed {
                // Without this edge the lamp falls clear of the bell.
                cut(&mut s, 431, 127, 6, 25);
            }
            cut(&mut s, 442, 115, 3, 1);
            for _ in 0..wait {
                assert!(!rings(&mut s));
            }
            assert_eq!(s.piece_counts()[0], if wait == 0 { 5 } else { 4 });
            cut(&mut s, 377, 128, 15, 1);
            assert!(rings(&mut s), "trimmed {trimmed}, {wait} ticks later");
            assert_eq!(s.piece_counts()[0], 3);
            // Mending the hanger behind it is too late.
            s.paint_cell(384, 128, MatId(4));
            for _ in 0..120 {
                assert!(!rings(&mut s));
                s.check_cells().unwrap();
            }
            assert_eq!(s.piece_counts(), [3, 0, 2]);
        }
    }
}

/// Seen in play: the upper shelf sinks onto somebody at the bottom of the lake and does no harm. Is that its ash?
#[test]
fn shelf_on_somebody_in_the_lake() {
    let mut said = String::new();
    for (case, x) in [("as it is", 60u16), ("way free", 60), ("way free", 75), ("way free", 95), ("way free", 85)] {
        let mut s = world(SHELF);
        s.tick(
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y: 262 })),
                ..Default::default()
            },
            &mut vec![],
        );
        if case == "way free" {
            cut(&mut s, 80, 72, 110, 110); // the lower shelf
            cut(&mut s, 40, 72, 20, 188); // the shore
        }
        for _ in 0..90 {
            tick(&mut s);
        }
        let before = s.artificers()[1].hp;
        if case == "ends cut" {
            cut(&mut s, 92, 50, 12, 22);
            cut(&mut s, 46, 50, 4, 22);
            cut(&mut s, 52, 50, 3, 12); // the rope still holds the plank at 50 and 51
        }
        cut(&mut s, 50, 30, 2, 3);
        said += &format!("\n== {case}, dummy at {x}, hp {before}:");
        let mut last = None;
        for t in 0..260 {
            for e in tick(&mut s) {
                if let SimEvent::Damage { artificer, amount, cause, .. } = e {
                    said += &format!(" [t{t} W{} -{amount} {cause:?}]", artificer.0 + 1);
                }
            }
            let now = s.falling_pieces().next();
            if last.is_some() && now.is_none() {
                said += &format!(" t{t}: the fall ends, last at {last:?}");
            }
            last = now;
        }
        let a = &s.artificers()[1];
        said += &format!(" at the end: pieces {:?}, dummy at {:?} hp {}", s.piece_counts(), a.pos, a.hp);
    }
    panic!("{said}");
}
