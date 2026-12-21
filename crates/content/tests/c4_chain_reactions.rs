//! C4 chain reaction overdrive tests & required 64×64 gunpowder block fixture
//! (docs/handoff/playtest-iter-1.md, tech §3.2).

use std::sync::Arc;
use std::time::Instant;

use sim::{
    Act, ArtificerId, CellFlags, DamageCause, DamageKind, Level, MatId, MatchConfig, MatchInit,
    MatchMode, ModuleRef, SeatId, SeatInit, Sim, SimEvent, SpellRef, Spellbook, Tables, TeamId,
    TickInput, TombstoneMask, TurnPhase, UtilityId, WindPreset,
};

const W: u16 = 512;
const H: u16 = 288;

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn mat(t: &Tables, name: &str) -> MatId {
    let i = t.materials.iter().position(|m| m.name == name);
    MatId(u8::try_from(i.expect("material exists")).expect("< 64"))
}

fn module(t: &Tables, id: &str) -> u8 {
    let i = t.modules.iter().position(|m| m.id == id);
    u8::try_from(i.expect("module exists")).expect("< 256")
}

fn bomb_book(t: &Tables) -> Spellbook {
    let bomb = SpellRef(vec![ModuleRef {
        module: module(t, "lobbed_bomb"),
        material: None,
    }]);
    let spark = SpellRef(vec![ModuleRef {
        module: module(t, "spark_bolt"),
        material: None,
    }]);
    let b = Spellbook {
        name: "BombTest".into(),
        spell_names: Default::default(),
        spells: [
            bomb,
            spark.clone(),
            spark.clone(),
            spark.clone(),
            spark.clone(),
        ],
        ultimates: [spark.clone(), spark],
        swift: UtilityId(0),
    };
    sim::validate_spellbook(t, &b).expect("valid book");
    b
}

fn fill(t: &Tables, lv: &mut Level, x0: u16, y0: u16, x1: u16, y1: u16, name: &str) {
    let m = mat(t, name);
    for y in y0..=y1 {
        for x in x0..=x1 {
            lv.cells[usize::from(y) * usize::from(W) + usize::from(x)] = m;
        }
    }
}

/// Required C4 fixture (Fable's ruling): a 64×64 Gunpowder block detonated by a `lobbed_bomb`,
/// with a target artificer standing 10 px away from the block's edge.
///
/// Tests two positions of the bystander (centre 10 px from the block face):
/// 1. Same side as bomb impact (artificer at x = 190, block x = 200..=263, bomb hits x = 200, y = 252)
/// 2. Opposite side from bomb impact (artificer at x = 273, block x = 200..=263, bomb hits x = 200, y = 252)
///
/// Measures and reports:
/// - max / p99 / mean tick time (µs)
/// - max effect queue length
/// - ticks to drain (from first explosion until queue empty and all Gunpowder gone)
/// - total damage (and Blast/Burn breakdown + `by` seat attribution) to the artificer 10 px away.
#[test]
fn gunpowder_64x64_block_detonated_by_bomb() {
    let t = tables();
    for (label, shooter_x, wiz1_x, require_seat0) in [
        (
            "same-side wizard 10 px from impact face",
            110u16,
            190u16,
            true,
        ),
        (
            "far-side wizard 10 px from opposite face",
            110u16,
            273u16,
            false,
        ),
    ] {
        let mut lv = Level::flat(W, H);
        fill(&t, &mut lv, 0, H - 1, W - 1, H - 1, "Bedrock");
        // Solid bedrock floor under the 64×64 block and artificers so nobody falls into the abyss.
        fill(&t, &mut lv, 40, 260, 460, H - 2, "Bedrock");
        // 1-px Wood side casing keeps the 64×64 Gunpowder powder block crisp (not slumped)
        // until the bomb hits; hardness 40 is trivially broken by bomb (120) & gunpowder (80).
        fill(&t, &mut lv, 199, 196, 199, 259, "Wood");
        fill(&t, &mut lv, 264, 196, 264, 259, "Wood");
        // 64×64 Gunpowder block: x in 200..=263, y in 196..=259 (exact 4096 cells).
        fill(&t, &mut lv, 200, 196, 263, 259, "Gunpowder");
        lv.spawns = vec![(shooter_x, 259), (wiz1_x, 259)];

        let book = bomb_book(&t);
        let init = MatchInit {
            seed: 2, // first_seat(2, 2) == seat 0
            config: MatchConfig {
                hp: 10_000, // high HP so the full cumulative chain damage is measured
                wind: WindPreset::Calm,
                ..MatchConfig::duel()
            },
            level: lv,
            seats: vec![
                SeatInit {
                    team: TeamId(0),
                    artificers: 1,
                    spellbook: book.clone(),
                    tombstone: TombstoneMask::SOLID,
                },
                SeatInit {
                    team: TeamId(1),
                    artificers: 1,
                    spellbook: book,
                    tombstone: TombstoneMask::SOLID,
                },
            ],
        };
        let mut sim = Sim::new(t.clone(), &init).expect("valid init");
        let gp = mat(&t, "Gunpowder");
        let initial_gp = sim.cells().iter().filter(|c| c.mat == gp).count();
        assert_eq!(initial_gp, 64 * 64);

        let mut ev = Vec::new();
        while sim.turn().phase != TurnPhase::Action {
            sim.tick(TickInput::default(), &mut ev);
        }
        assert_eq!(sim.turn().active_seat, Some(SeatId(0)));

        // Aim bomb to hit the left face of the 64×64 block at (199, 240), arching cleanly over
        // artificer 1 when artificer 1 stands at x = 190 (head top is y = 246).
        let mut prev = sim::ShotPreview::default();
        let mut best_aim = 0u16;
        let mut best_power = 100u8;
        let mut best_dist = i32::MAX;
        for deg in 10..=60i32 {
            let aim = (deg * 65_536 / 360) as u16;
            for power in (30..=100u8).step_by(2) {
                if sim
                    .preview_shot(ArtificerId(0), 0, aim, power, 600, &mut prev)
                    .is_ok()
                    && let Some(imp) = prev.impact
                    && matches!(imp.hit, sim::PreviewHit::Terrain(_))
                {
                    let d = (imp.at.x - 199).abs() + (imp.at.y - 240).abs();
                    if d < best_dist {
                        best_dist = d;
                        best_aim = aim;
                        best_power = power;
                    }
                }
            }
        }
        sim.tick(
            TickInput {
                buttons: 0,
                aim: best_aim,
                act: Some(Act::Cast {
                    slot: 0,
                    power: best_power,
                }),
            },
            &mut ev,
        );

        let mut first_explosion_tick: Option<u32> = None;
        let mut drain_tick: Option<u32> = None;
        let mut max_queue: u32 = 0;
        let mut total_explosions: u32 = 0;
        let mut tick_times_us: Vec<u128> = Vec::new();
        let mut wiz1_blast_dmg: u32 = 0;
        let mut wiz1_burn_dmg: u32 = 0;
        let mut wiz1_attributed_seat0: u32 = 0;
        let mut wiz1_unattributed: u32 = 0;
        let mut wiz1_blast_hits: u32 = 0;

        for _ in 0..800 {
            ev.clear();
            let t0 = Instant::now();
            sim.tick(TickInput::default(), &mut ev);
            let dt_us = t0.elapsed().as_micros();

            sim.check_cells().expect("INV-4");
            sim.check_actors().expect("INV-5/6/8");

            let exps = ev
                .iter()
                .filter(|e| matches!(e, SimEvent::Explosion { .. }))
                .count() as u32;
            total_explosions += exps;
            if first_explosion_tick.is_none() && exps > 0 {
                first_explosion_tick = Some(sim.tick_count());
            }

            if first_explosion_tick.is_some() {
                tick_times_us.push(dt_us);
                let q = sim.effects_queued();
                max_queue = max_queue.max(q);
                for e in &ev {
                    if let SimEvent::Damage {
                        artificer: ArtificerId(1),
                        amount,
                        kind,
                        by,
                        ..
                    } = *e
                    {
                        match kind {
                            DamageKind::Blast => {
                                wiz1_blast_dmg += u32::from(amount);
                                wiz1_blast_hits += 1;
                            }
                            DamageKind::Burn => wiz1_burn_dmg += u32::from(amount),
                            _ => {}
                        }
                        if by == Some(SeatId(0)) {
                            wiz1_attributed_seat0 += u32::from(amount);
                        } else if by.is_none() {
                            wiz1_unattributed += u32::from(amount);
                        }
                    }
                }
                let gp_left = sim.cells().iter().filter(|c| c.mat == gp).count();
                if q == 0 && gp_left == 0 && exps == 0 {
                    drain_tick = Some(sim.tick_count());
                    break;
                }
            }
        }

        let first = first_explosion_tick.expect("bomb detonated the 64×64 gunpowder block");
        let drained = drain_tick.expect("chain drained within 800 ticks");
        let ticks_to_drain = drained - first;
        let gp_left = sim.cells().iter().filter(|c| c.mat == gp).count();

        tick_times_us.sort_unstable();
        let max_us = tick_times_us.last().copied().unwrap_or(0);
        let p99_us = tick_times_us
            .get(tick_times_us.len().saturating_mul(99) / 100)
            .copied()
            .unwrap_or(0);
        let mean_us = if tick_times_us.is_empty() {
            0
        } else {
            tick_times_us.iter().sum::<u128>() / tick_times_us.len() as u128
        };
        let w1 = sim.artificers()[1];

        eprintln!(
            "=== 64x64 GUNPOWDER FIXTURE [{label}] ===\n\
             explosions: {total_explosions}, gunpowder remaining: {gp_left}/{initial_gp}\n\
             max queue length: {max_queue}\n\
             ticks to drain: {ticks_to_drain} (first explosion tick {first}, drained tick {drained})\n\
             tick time (us): mean {mean_us}, p99 {p99_us}, max {max_us} ({:.2} ms)\n\
             wizard 1 (10 px away): total_dmg={} (blast={} over {} hits, burn={}), \
             attributed seat0={}, unattributed={}, final_pos=({}, {}), hp={}/{}",
            max_us as f64 / 1000.0,
            10_000 - w1.hp,
            wiz1_blast_dmg,
            wiz1_blast_hits,
            wiz1_burn_dmg,
            wiz1_attributed_seat0,
            wiz1_unattributed,
            w1.pos.x,
            w1.pos.y,
            w1.hp,
            w1.max_hp,
        );

        assert_eq!(gp_left, 0, "{label}: all 4096 gunpowder cells detonated");
        assert!(total_explosions >= 100, "{label}: massive secondary chain");
        assert!(
            ticks_to_drain < 600,
            "{label}: INV-8 queue drained in {ticks_to_drain} ticks (< 600)"
        );
        assert!(
            max_queue <= 4096,
            "{label}: queue stayed within EFFECT_QUEUE_CAP"
        );
        if require_seat0 {
            assert!(
                wiz1_attributed_seat0 > 0,
                "{label}: secondary blasts inherited `by = Some(SeatId(0))`"
            );
        }
    }
}

/// Secondary chain-blast `by` attribution: seat 0 shoots a bomb at a gunpowder fuse/keg;
/// a target standing beyond the primary bomb's reach takes secondary Blast damage attributed to seat 0.
#[test]
fn secondary_chain_blast_inherits_by_seat() {
    let t = tables();
    let mut lv = Level::flat(W, H);
    fill(&t, &mut lv, 0, H - 1, W - 1, H - 1, "Bedrock");
    fill(&t, &mut lv, 60, 260, 320, H - 2, "Bedrock");
    // A 30 px gunpowder strip from x = 180 to x = 210, 4 px tall.
    fill(&t, &mut lv, 180, 256, 210, 259, "Gunpowder");
    // Seat 0 shoots at x = 182 (primary bomb reach = 11 + 8 = 19 px, max x ~201).
    // Target artificer stands at x = 216 (centre 216, outside primary bomb's 19 px reach, right next
    // to the far end of the gunpowder strip at x = 210!).
    lv.spawns = vec![(100, 259), (216, 259)];
    let book = bomb_book(&t);
    let init = MatchInit {
        seed: 2,
        config: MatchConfig {
            hp: 500,
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: book.clone(),
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: book,
                tombstone: TombstoneMask::SOLID,
            },
        ],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("valid init");
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action {
        sim.tick(TickInput::default(), &mut ev);
    }
    // Aim bomb via preview_shot right at the left edge of the gunpowder strip (x = 182, y = 257).
    let mut prev = sim::ShotPreview::default();
    let mut best_aim = 0u16;
    let mut best_power = 100u8;
    let mut best_dist = i32::MAX;
    for deg in 0..=45i32 {
        let aim = (deg * 65_536 / 360) as u16;
        for power in (20..=100u8).step_by(5) {
            if sim
                .preview_shot(ArtificerId(0), 0, aim, power, 600, &mut prev)
                .is_ok()
                && let Some(imp) = prev.impact
            {
                let d = (imp.at.x - 182).abs() + (imp.at.y - 257).abs();
                if d < best_dist {
                    best_dist = d;
                    best_aim = aim;
                    best_power = power;
                }
            }
        }
    }
    sim.tick(
        TickInput {
            buttons: 0,
            aim: best_aim,
            act: Some(Act::Cast {
                slot: 0,
                power: best_power,
            }),
        },
        &mut ev,
    );
    let mut blast_by_seat0 = 0u32;
    let mut explosions = 0u32;
    for _ in 0..200 {
        ev.clear();
        sim.tick(TickInput::default(), &mut ev);
        sim.check_cells().expect("INV-4");
        sim.check_actors().expect("INV-5/6/8");
        for e in &ev {
            match *e {
                SimEvent::Explosion { .. } => explosions += 1,
                SimEvent::Damage {
                    artificer: ArtificerId(1),
                    amount,
                    kind: DamageKind::Blast,
                    cause: DamageCause::Blast,
                    by: Some(SeatId(0)),
                    ..
                } => blast_by_seat0 += u32::from(amount),
                _ => {}
            }
        }
    }
    assert!(explosions >= 5, "chain explosions fired: {explosions}");
    assert!(
        blast_by_seat0 > 0,
        "secondary chain blasts credited seat 0: {blast_by_seat0}"
    );
}

/// C4: `CONDUCT_RADIUS` raised from 90 → 120 px. Electricity at x = 100 charges a Metal rail
/// past x = 210 (distance 110 px > old 90 px, <= new 120 px).
#[test]
fn conduct_radius_reaches_120_px() {
    let t = tables();
    let mut lv = Level::flat(W, H);
    fill(&t, &mut lv, 0, H - 1, W - 1, H - 1, "Bedrock");
    // Horizontal Metal rail from x = 100 to x = 235 at y = 200.
    fill(&t, &mut lv, 100, 200, 235, 200, "Metal");
    // Electricity cell touching the left end at (100, 199).
    fill(&t, &mut lv, 100, 199, 100, 199, "Electricity");
    lv.spawns = vec![(20, H - 2)];
    let init = MatchInit {
        seed: 7,
        config: MatchConfig {
            mode: MatchMode::Sandbox,
            ..MatchConfig::duel()
        },
        level: lv,
        seats: vec![SeatInit {
            team: TeamId(0),
            artificers: 1,
            spellbook: t.default_spellbook.clone(),
            tombstone: TombstoneMask::SOLID,
        }],
    };
    let mut sim = Sim::new(t.clone(), &init).expect("valid init");
    let mut ev = Vec::new();
    let mut max_charged_x = 0u16;
    for _ in 0..10 {
        ev.clear();
        sim.tick(TickInput::default(), &mut ev);
        for x in 100..=235u16 {
            let c = sim.cells()[200 * usize::from(W) + usize::from(x)];
            if c.flags.contains(CellFlags::CHARGED) {
                max_charged_x = max_charged_x.max(x);
            }
        }
    }
    assert!(
        max_charged_x >= 215,
        "expected conduction >= 115 px (to x >= 215), reached x = {max_charged_x}"
    );
    assert!(
        max_charged_x <= 220,
        "expected conduction capped at 120 px (x <= 220), reached x = {max_charged_x}"
    );
}
