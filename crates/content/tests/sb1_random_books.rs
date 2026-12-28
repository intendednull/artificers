//! SB-1 required stress test (`artificer-spec.md` §5):
//! 10 000 seeded random seven-spell books, every slot cast in the flood scene.
//! Verifies no panic, no integer overflow (all stacked `*Pct` arithmetic saturates), every
//! invariant holds (INV-4/5/6/8), and reports worst tick time and peak body count against
//! `MAX_BODIES` (600).

use std::sync::Arc;
use std::time::Instant;

use sim::rng::rng;
use sim::tables::{DeliveryKind, ModuleKind};
use sim::{
    Act, ArtificerId, Level, MatId, MatchConfig, MatchInit, MatchMode, ModuleRef, SandboxOp,
    SeatInit, ShotPreview, Sim, SimEvent, SpellRef, Spellbook, Tables, TeamId, TickInput,
    TombstoneMask, UtilityId,
};

const FULL_W: u16 = 512;
const FULL_H: u16 = 288;
const COMPACT_W: u16 = 224;
const COMPACT_H: u16 = 128;
const MAX_BODIES: usize = 600;
const BOOK_COUNT: usize = 10_000;

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn mat_id(t: &Tables, name: &str) -> MatId {
    t.materials
        .iter()
        .position(|m| m.name == name)
        .map_or(MatId::AIR, |i| MatId(i as u8))
}

/// Flood scene (`harness::arena::Scene::Flood`: ~65 % mixed loose matter above terrain, every
/// chunk awake), parameterized by `(w, h)` so we can run both the full 512×288 worst-case flood
/// and all 10 000 random books (70 000 casts) inside CI time budgets.
fn flood_level(t: &Tables, w: u16, h: u16, seed: u64, seat_count: usize) -> Level {
    let m = |n| mat_id(t, n);
    let (bedrock, stone, dirt, wood, metal, ice, gunpowder) = (
        m("Bedrock"),
        m("Stone"),
        m("Dirt"),
        m("Wood"),
        m("Metal"),
        m("Ice"),
        m("Gunpowder"),
    );
    let (water, oil, acid, lava) = (m("Water"), m("Oil"), m("Acid"), m("Lava"));
    let loose = [
        (water, 30u32),
        (oil, 10),
        (acid, 6),
        (lava, 6),
        (gunpowder, 12),
        (m("Ember"), 6),
        (m("Smoke"), 10),
        (m("Steam"), 8),
        (m("Fire"), 8),
        (m("Electricity"), 4),
    ];
    let total: u32 = loose.iter().map(|(_, wt)| wt).sum();
    let pick = |r: u32| {
        let mut k = r % total;
        for (mat, wt) in loose {
            if k < wt {
                return mat;
            }
            k -= wt;
        }
        MatId::AIR
    };

    let (wu, hu) = (usize::from(w), usize::from(h));
    let mut cells = vec![MatId::AIR; wu * hu];
    let base_ground = h * 3 / 5;
    let knot = |k: u16| base_ground + (rng(seed, 0, k, 0, 1) % u32::from((h / 4).max(1))) as u16;
    let ground = |x: u16| {
        let (k, f) = (x / 32, x % 32);
        (knot(k) * (32 - f) + knot(k + 1) * f) / 32
    };
    for y in 0..h {
        for x in 0..w {
            let i = usize::from(y) * wu + usize::from(x);
            let g = ground(x);
            let r = rng(seed, 0, x, y, 2);
            cells[i] = if y >= h - 3 || !(2..w - 2).contains(&x) {
                bedrock
            } else if y >= g {
                if (x + 2 * y) % 61 < 2 {
                    metal
                } else if r.is_multiple_of(97) || (y > g + 8 && (x / 16 + y / 16) % 7 == 0) {
                    gunpowder
                } else if y < g + 6 {
                    dirt
                } else {
                    stone
                }
            } else if y >= h * 4 / 5 && x < w * 3 / 4 {
                if y < h * 4 / 5 + 3 { oil } else { water }
            } else if x >= w * 3 / 4 && x < w * 7 / 8 && y + 5 >= g {
                lava
            } else if y == h * 5 / 12
                && (x >= w / 8 && x < w / 3 || x >= w * 3 / 5 && x < w * 3 / 4)
            {
                wood
            } else if y == h / 2 && x >= w * 2 / 5 && x < w * 3 / 5 {
                metal
            } else if y == h / 3 && x >= w * 5 / 6 && x < w - 4 {
                ice
            } else if y >= 16 && r % 100 < 65 {
                pick(r >> 8)
            } else {
                MatId::AIR
            };
        }
    }
    let step = (w.saturating_sub(24)) / (seat_count as u16).max(1);
    let sy = (h / 3).max(28);
    let spawns: Vec<(u16, u16)> = (0..seat_count)
        .map(|s| (12 + step / 2 + step * s as u16, sy))
        .collect();
    for &(sx, sy) in &spawns {
        // Bedrock shelf with open sky above (no bedrock roof near y=0 that would trap unstick).
        for dy in -22i32..=0 {
            for dx in -8i32..=8 {
                let (xx, yy) = (i32::from(sx) + dx, i32::from(sy) + dy);
                if xx > 2 && xx < i32::from(w) - 2 && yy > 2 && yy < i32::from(h) - 3 {
                    cells[yy as usize * wu + xx as usize] = MatId::AIR;
                }
            }
        }
        for dx in -8i32..=8 {
            let xx = (i32::from(sx) + dx) as usize;
            cells[usize::from(sy + 1) * wu + xx] = bedrock;
        }
    }
    Level {
        piece_set: None,
        w,
        h,
        cells,
        spawns,
    }
}

struct Rng64(u64);

impl Rng64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn pick<T: Copy>(&mut self, slice: &[T]) -> T {
        slice[(self.next() as usize) % slice.len()]
    }
}

struct Pools {
    std_mods: Vec<u8>,
    std_dels: Vec<u8>,
    std_trigs: Vec<u8>,
    ult_mods: Vec<u8>,
    ult_dels: Vec<u8>,
    apex_mods: Vec<u8>,
    apex_dels: Vec<u8>,
}

impl Pools {
    fn from_tables(t: &Tables) -> Self {
        let mut p = Pools {
            std_mods: Vec::new(),
            std_dels: Vec::new(),
            std_trigs: Vec::new(),
            ult_mods: Vec::new(),
            ult_dels: Vec::new(),
            apex_mods: Vec::new(),
            apex_dels: Vec::new(),
        };
        for (i, m) in t.modules.iter().enumerate() {
            if m.id == "stamp_row" {
                continue;
            }
            let id = i as u8;
            match m.kind {
                ModuleKind::Modifier => {
                    p.ult_mods.push(id);
                    if m.ultimate_only {
                        p.apex_mods.push(id);
                    } else {
                        p.std_mods.push(id);
                    }
                }
                ModuleKind::Delivery(_) => {
                    p.ult_dels.push(id);
                    if m.ultimate_only {
                        p.apex_dels.push(id);
                    } else {
                        p.std_dels.push(id);
                    }
                }
                ModuleKind::Trigger(_) => p.std_trigs.push(id),
            }
        }
        p
    }
}

fn make_mref(t: &Tables, module: u8, r: &mut Rng64) -> ModuleRef {
    let mats = &t.modules[usize::from(module)].materials;
    let material = if mats.is_empty() {
        None
    } else {
        Some(r.pick(mats))
    };
    ModuleRef { module, material }
}

/// Sample spell templates of length 1..=5: 0 = Modifier, 1 = Delivery, 2 = Trigger.
const TEMPLATES: &[&[u8]] = &[
    &[1],
    &[0, 1],
    &[0, 0, 1],
    &[0, 0, 0, 1],
    &[0, 0, 0, 0, 1],
    &[1, 2, 1],
    &[0, 1, 2, 1],
    &[1, 2, 0, 1],
    &[0, 0, 1, 2, 1],
    &[0, 1, 2, 0, 1],
    &[1, 2, 0, 0, 1],
    &[1, 2, 1, 2, 1],
    &[0, 1, 1],
    &[1, 0, 1],
    &[1, 2, 0, 1, 1],
    &[2, 1, 2, 1, 0],
];

fn random_spell(t: &Tables, p: &Pools, r: &mut Rng64) -> SpellRef {
    // Bias some recipes toward Apex combinations independently of the storage index.
    let favor_apex = r.next() % 7 < 2;
    let tmpl = r.pick(TEMPLATES);
    let mut refs = Vec::with_capacity(tmpl.len());

    for &kind in tmpl {
        let id = match kind {
            0 => {
                if favor_apex && !p.apex_mods.is_empty() && r.next() % 100 < 65 {
                    r.pick(&p.apex_mods)
                } else if favor_apex {
                    r.pick(&p.ult_mods)
                } else {
                    r.pick(&p.std_mods)
                }
            }
            1 => {
                if favor_apex && !p.apex_dels.is_empty() && r.next() % 100 < 55 {
                    r.pick(&p.apex_dels)
                } else if favor_apex {
                    r.pick(&p.ult_dels)
                } else {
                    r.pick(&p.std_dels)
                }
            }
            _ => r.pick(&p.std_trigs),
        };

        let index = refs.len();
        refs.push(make_mref(t, id, r));
        if t.modules[usize::from(id)].id == "create_terrain" {
            sim::set_terrain_stamp(t, &mut refs, index, r.next());
        }
    }
    SpellRef(refs)
}

fn random_legal_book(t: &Tables, p: &Pools, seed: u64) -> Spellbook {
    let mut r = Rng64(seed.wrapping_mul(0xD1B5_4A32_D192_ED03) ^ 0x5B10_0001);
    // Keep all seven casts random. Reject on price alone, so any other
    // validation error still fails the test and names the offending seed.
    let book = (0..128)
        .map(|_| Spellbook {
            name: format!("Rnd{seed}"),
            spell_names: Default::default(),
            spells: core::array::from_fn(|_| random_spell(t, p, &mut r)),
            ultimates: core::array::from_fn(|_| random_spell(t, p, &mut r)),
            swift: UtilityId((r.next() as usize % t.utilities.len()) as u8),
        })
        .find(|book| sim::book_points(t, book) <= sim::BOOK_MAX_PTS)
        .unwrap_or_else(|| panic!("no affordable book for seed {seed}"));
    sim::validate_spellbook(t, &book)
        .unwrap_or_else(|e| panic!("invalid random book for seed {seed}: {e:?}"));
    book
}

fn by_id(t: &Tables, id: &str) -> u8 {
    t.modules
        .iter()
        .position(|m| m.id == id)
        .unwrap_or_else(|| panic!("module {id}")) as u8
}

#[derive(Default)]
struct Metrics {
    worst_tick_us: u128,
    peak_bodies: usize,
    casts: usize,
    ticks: usize,
}

impl Metrics {
    fn merge(&mut self, other: Metrics) {
        self.worst_tick_us = self.worst_tick_us.max(other.worst_tick_us);
        self.peak_bodies = self.peak_bodies.max(other.peak_bodies);
        self.casts += other.casts;
        self.ticks += other.ticks;
    }
}

fn run_batch(
    t: &Arc<Tables>,
    base_level: &Level,
    books: &[Spellbook],
    seed_base: u64,
    settle_ticks: usize,
    do_preview: bool,
) -> Metrics {
    let mut m = Metrics::default();
    let mut ev = Vec::new();
    let mut preview = ShotPreview::default();

    let make_sim = |level_seed: u64| -> Sim {
        let mut lv = base_level.clone();
        lv.spawns.truncate(books.len());
        let seats = books
            .iter()
            .enumerate()
            .map(|(s, b)| SeatInit {
                team: TeamId(s as u8),
                artificers: 1,
                spellbook: b.clone(),
                tombstone: TombstoneMask::SOLID,
            })
            .collect();
        let init = MatchInit {
            seed: level_seed,
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
            level: lv,
            seats,
        };
        let mut sim = Sim::new(t.clone(), &init).expect("flood batch init");
        let mut tmp = Vec::new();
        sim.tick(
            TickInput {
                act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
                ..TickInput::default()
            },
            &mut tmp,
        );
        sim
    };

    let mut sim = make_sim(seed_base + 1);
    for seat in 0..books.len() {
        let aid = ArtificerId(seat as u8);
        for slot in 0..sim::SLOTS as u8 {
            let r = rng(seed_base + seat as u64, u32::from(slot), 0, 0, 0x5B);
            let aim = (r & 0xFFFF) as u16;
            let power = 35 + ((r >> 16) % 66) as u8;

            // Retry once on a fresh flood arena if earlier chaos killed or polymorphed this caster.
            let mut cast_ok = false;
            for attempt in 0..2u64 {
                let ready = sim.artificers().iter().any(|w| {
                    w.id == aid
                        && w.alive
                        && w.stains[sim::tables::StatusKind::Polymorphed as usize] == 0
                });
                if !ready || attempt > 0 {
                    sim = make_sim(
                        (seed_base + 1)
                            .wrapping_mul(17)
                            .wrapping_add(u64::from(slot) * 3 + attempt),
                    );
                }
                if sim.turn().active_artificer != Some(aid) {
                    ev.clear();
                    let t0 = Instant::now();
                    sim.tick(
                        TickInput {
                            act: Some(Act::Sandbox(SandboxOp::Control { artificer: aid })),
                            ..TickInput::default()
                        },
                        &mut ev,
                    );
                    m.worst_tick_us = m.worst_tick_us.max(t0.elapsed().as_micros());
                    m.ticks += 1;
                }
                if do_preview && attempt == 0 {
                    let _ = sim.preview_shot(aid, slot, aim, power, 60, &mut preview);
                }
                ev.clear();
                let t0 = Instant::now();
                sim.tick(
                    TickInput {
                        aim,
                        act: Some(Act::Cast { slot, power }),
                        ..TickInput::default()
                    },
                    &mut ev,
                );
                m.worst_tick_us = m.worst_tick_us.max(t0.elapsed().as_micros());
                m.ticks += 1;
                if ev
                    .iter()
                    .any(|e| matches!(e, SimEvent::Cast { slot: s, .. } if *s == slot))
                {
                    cast_ok = true;
                    break;
                }
            }
            assert!(
                cast_ok,
                "book {} slot {slot} failed to cast after fresh flood reset: {ev:?}",
                seed_base + seat as u64
            );
            m.casts += 1;
            m.peak_bodies = m.peak_bodies.max(sim.bodies().len());
            assert!(sim.bodies().len() <= MAX_BODIES);
        }
    }
    for _ in 0..settle_ticks {
        ev.clear();
        let t0 = Instant::now();
        sim.tick(TickInput::default(), &mut ev);
        m.worst_tick_us = m.worst_tick_us.max(t0.elapsed().as_micros());
        m.ticks += 1;
        m.peak_bodies = m.peak_bodies.max(sim.bodies().len());
        assert!(sim.bodies().len() <= MAX_BODIES);
    }
    sim.check_cells().expect("INV-4");
    if let Err(e) = sim.check_actors() {
        let arts: Vec<_> = sim
            .artificers()
            .into_iter()
            .map(|w| (w.id, w.alive, w.pos, w.hp))
            .collect();
        panic!(
            "INV-5/6/8 (seed_base={seed_base}, size={:?}): {e}; arts={arts:?}",
            sim.size()
        );
    }
    m
}

/// Also exercise the generator and stencil codec without running an arena.
#[test]
fn generated_books_use_every_shortcut_within_the_shared_budget() {
    let t = tables();
    let pools = Pools::from_tables(&t);
    let row = by_id(&t, "stamp_row");
    let mut stamped = 0;
    for seed in 0..BOOK_COUNT as u64 {
        let book = random_legal_book(&t, &pools, seed);
        assert!(sim::book_points(&t, &book) <= sim::BOOK_MAX_PTS);
        let mut spells = book.spells.iter().chain(&book.ultimates);
        assert!(spells.clone().all(|s| !s.0.is_empty()));
        if spells.any(|s| s.0.iter().any(|r| r.module == row)) {
            let bytes = content::spellbook_bytes(&book);
            assert_eq!(content::spellbook_from_bytes(&bytes, &t), Ok(book));
            stamped += 1;
        }
    }
    assert!(stamped > 0);
}

#[test]
fn ten_thousand_random_legal_books_cast_in_flood_scene_hold_invariants() {
    let t = tables();
    let pools = Pools::from_tables(&t);

    // 1. Full 512×288 Flood scene: extreme stacked Ultimates (240 ticks each) + shipped starter
    //    books + 60 random books, so we measure real 512×288 worst tick and peak body count.
    let full_level_6 = flood_level(&t, FULL_W, FULL_H, 42, 6);
    let mut full_metrics = Metrics::default();

    let extreme_ults: Vec<SpellRef> = vec![
        // 4× cataclysm_charge + meteor_orb = 20 pts (CraterPct 937%, ImpulsePct 1169%, DmgPct 285%)
        SpellRef(vec![
            ModuleRef {
                module: by_id(&t, "cataclysm_charge"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cataclysm_charge"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cataclysm_charge"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cataclysm_charge"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "meteor_orb"),
                material: None,
            },
        ]),
        // cluster_nova + flask[Gunpowder] + on_impact + cluster_nova + meteor_orb = 20 pts (5 -> 25)
        SpellRef(vec![
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "flask"),
                material: Some(mat_id(&t, "Gunpowder")),
            },
            ModuleRef {
                module: by_id(&t, "on_impact"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "meteor_orb"),
                material: None,
            },
        ]),
        // cluster_nova + canister + on_impact + cluster_nova + alchemical_deluge[Lava] = 15 pts
        SpellRef(vec![
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "canister"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "on_impact"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "alchemical_deluge"),
                material: Some(mat_id(&t, "Lava")),
            },
        ]),
        // cluster_nova + ricochet_saw + on_impact + cluster_nova + lightning_arc = 15 pts
        SpellRef(vec![
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "ricochet_saw"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "on_impact"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "lightning_arc"),
                material: None,
            },
        ]),
        // cataclysm_charge + cluster_nova + brimstone_wake[Lava] + abyssal_homing + meteor_orb = 18 pts
        SpellRef(vec![
            ModuleRef {
                module: by_id(&t, "cataclysm_charge"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "brimstone_wake"),
                material: Some(mat_id(&t, "Lava")),
            },
            ModuleRef {
                module: by_id(&t, "abyssal_homing"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "meteor_orb"),
                material: None,
            },
        ]),
        // cluster_nova + alchemical_deluge[Acid] + on_impact + cluster_nova + material_brush[ToxicGas] = 16 pts
        SpellRef(vec![
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "alchemical_deluge"),
                material: Some(mat_id(&t, "Acid")),
            },
            ModuleRef {
                module: by_id(&t, "on_impact"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "cluster_nova"),
                material: None,
            },
            ModuleRef {
                module: by_id(&t, "material_brush"),
                material: Some(mat_id(&t, "ToxicGas")),
            },
        ]),
    ];
    let extreme_books: Vec<Spellbook> = extreme_ults
        .into_iter()
        .enumerate()
        .map(|(i, ult)| {
            let mut b = t.default_spellbook.clone();
            b.name = format!("Ext{i}");
            // The book is full. The free Ball in one shortcut pays for the two heavy spells.
            b.spells[3].0.clear();
            b.ultimates[0] = ult.clone();
            b.ultimates[1] = ult;
            sim::validate_spellbook(&t, &b).expect("extreme book valid");
            b
        })
        .collect();
    // Cast all 6 extreme books (6 × 7 = 42 slots, incl. 12 extreme Ultimates) simultaneously in
    // one 512×288 flood arena and run 240 ticks to peak body count & chain detonation.
    full_metrics.merge(run_batch(
        &t,
        &full_level_6,
        &extreme_books,
        90_000,
        240,
        true,
    ));

    // Also run all shipped starter books in full 512×288 flood.
    let set = content::load(&content::builtin::files()).expect("content loads");
    let shipped_books = content::spellbooks(&set, &t).expect("shipped books");
    full_metrics.merge(run_batch(
        &t,
        &full_level_6,
        &shipped_books,
        95_000,
        120,
        true,
    ));

    // 2. All 10 000 seeded random legal books (70 000 casts total):
    //    First 60 books on full 512×288 flood, remaining 9 940 on compact 224×128 flood (same
    //    65 % mixed reactive loose-matter fill, all chunks awake, 3 seats per arena) across 2
    //    threads so CI stays fast while genuinely casting every single one of the 70 000 slots.
    let compact_level_3 = flood_level(&t, COMPACT_W, COMPACT_H, 42, 3);
    let mut all_books: Vec<Spellbook> = Vec::with_capacity(BOOK_COUNT);
    for seed in 0..BOOK_COUNT as u64 {
        let book = random_legal_book(&t, &pools, seed);
        if seed % 200 == 0 {
            let bytes = content::spellbook_bytes(&book);
            assert_eq!(content::spellbook_from_bytes(&bytes, &t), Ok(book.clone()));
        }
        all_books.push(book);
    }

    for (bi, chunk) in all_books[..60].chunks(6).enumerate() {
        full_metrics.merge(run_batch(
            &t,
            &full_level_6,
            chunk,
            (bi * 6) as u64,
            12,
            bi % 5 == 0,
        ));
    }

    let rest = &all_books[60..];
    let mid = (rest.len() / 2 / 3) * 3;
    let (left, right) = rest.split_at(mid);
    let (m_left, m_right) = std::thread::scope(|s| {
        let h1 = s.spawn(|| {
            let mut acc = Metrics::default();
            for (bi, chunk) in left.chunks(3).enumerate() {
                let settle = if bi % 60 == 0 { 12 } else { 2 };
                acc.merge(run_batch(
                    &t,
                    &compact_level_3,
                    chunk,
                    60 + (bi * 3) as u64,
                    settle,
                    bi % 80 == 0,
                ));
            }
            acc
        });
        let h2 = s.spawn(|| {
            let mut acc = Metrics::default();
            for (bi, chunk) in right.chunks(3).enumerate() {
                let settle = if bi % 60 == 0 { 12 } else { 2 };
                acc.merge(run_batch(
                    &t,
                    &compact_level_3,
                    chunk,
                    60 + (mid + bi * 3) as u64,
                    settle,
                    bi % 80 == 0,
                ));
            }
            acc
        });
        (h1.join().expect("worker 1"), h2.join().expect("worker 2"))
    });

    let mut compact_metrics = Metrics::default();
    compact_metrics.merge(m_left);
    compact_metrics.merge(m_right);

    let random_casts = (60 * sim::SLOTS) + compact_metrics.casts;
    assert_eq!(random_casts, BOOK_COUNT * sim::SLOTS);
    let peak_bodies = full_metrics.peak_bodies.max(compact_metrics.peak_bodies);
    assert!(peak_bodies <= MAX_BODIES);
    assert!(
        t.modules
            .iter()
            .any(|m| matches!(m.kind, ModuleKind::Delivery(DeliveryKind::Lob)) && m.ultimate_only)
    );
    eprintln!(
        "SB-1 random-book flood stress: books={BOOK_COUNT}, random_casts={random_casts}, \
         512x288_flood(casts={}, ticks={}, peak_bodies={}/{MAX_BODIES}, worst_tick_us={}), \
         224x128_flood(casts={}, ticks={}, peak_bodies={}/{MAX_BODIES}, worst_tick_us={})",
        full_metrics.casts,
        full_metrics.ticks,
        full_metrics.peak_bodies,
        full_metrics.worst_tick_us,
        compact_metrics.casts,
        compact_metrics.ticks,
        compact_metrics.peak_bodies,
        compact_metrics.worst_tick_us,
    );
}
