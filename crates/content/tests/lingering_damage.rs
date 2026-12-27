//! Standing in something nasty hurts and makes you move, but leaves time to react.
use sim::{
    DamageCause, DamageKind, Level, MatId, MatchInit, MatchMode, Sim, SimEvent, SuddenDeath,
    Tables, TickInput, WindPreset, tables::StatusMod,
};
use std::sync::Arc;

const HEALTH: u16 = 120;

fn tables() -> Tables {
    content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap()
}

fn mat(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

/// One player on a stone floor whose hitbox is refilled with `cells`, checkerboard, every tick.
/// Air itself keeps `coat` on them. Returns ticks until `HEALTH` is gone to lingering damage,
/// without the burst of an Oiled coat catching fire, or `None` after `limit` ticks. Only `kinds` count, if there
/// are any.
fn lasts(
    t: &Tables,
    coat: Option<sim::tables::StatusKind>,
    cells: &[MatId],
    kinds: &[DamageKind],
    limit: u32,
) -> Option<u32> {
    let mut t = t.clone();
    t.materials[0].stain = coat.map(|kind| sim::tables::StainProps { kind, rate: 100 });
    // Statuses are looked at on their own.
    for s in &mut t.statuses {
        s.modifiers
            .retain(|m| !matches!(m, StatusMod::DamagePerTick(_)));
    }
    let stone = mat(&t, "Stone");
    let mut init = MatchInit::duel(3, &t);
    init.config.mode = MatchMode::Live;
    init.config.hp = 1_000;
    init.config.wind = WindPreset::Calm;
    init.config.sudden_death = SuddenDeath {
        calamity: None,
        start_round: 8,
    };
    init.level = Level::flat(512, 288);
    init.level.spawns = vec![(100, 199), (400, 199)];
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(if y >= 200 { stone } else { MatId::AIR });
    }
    let mut sim = Sim::new(Arc::new(t), &init).unwrap();
    let mut lost = 0;
    let mut events = vec![];
    // Past the spawn shield.
    for _ in 0..180 {
        sim.tick_multi(&[TickInput::default(); 2], &mut events);
    }
    for tick in 1..=limit {
        let at = sim.artificers()[0].pos;
        for y in at.y - 6..at.y + 6 {
            for x in at.x - 3..at.x + 3 {
                // Leave some air, which carries the coat.
                if (x + y) % 3 != 0 {
                    let k =
                        (x.unsigned_abs() as usize + y.unsigned_abs() as usize / 2) % cells.len();
                    sim.paint_cell(x as u16, y as u16, cells[k]);
                }
            }
        }
        events.clear();
        sim.tick_multi(&[TickInput::default(); 2], &mut events);
        for e in &events {
            if let SimEvent::Damage {
                artificer,
                amount,
                kind,
                cause: DamageCause::Contact { .. } | DamageCause::Status { .. },
                ..
            } = e
                && artificer.0 == 0
                && (kinds.is_empty() || kinds.contains(kind))
            {
                lost += amount;
            }
        }
        if lost >= HEALTH {
            return Some(tick);
        }
    }
    None
}

/// The rule for tuning: no single source takes a full health bar within one turn from a player without a coat.
/// Several kinds at once may.
#[test]
fn no_source_alone_takes_full_health_in_a_turn() {
    let t = tables();
    let cells = t
        .materials
        .iter()
        .filter_map(|m| Some((m.name.as_str(), m.contact_damage?)))
        .map(|(n, d)| (n, d.per_tick, d.kind));
    let ticks = u32::from(sim::WORLD_TICKS_PER_TURN) / sim::DAMAGE_TICK;
    let mut seen = 0;
    for (name, hit, _) in cells.chain(sim::CLOUD_DAMAGE) {
        assert!(
            u32::from(hit) * ticks < u32::from(HEALTH),
            "{name}: {hit} a tick"
        );
        seen += 1;
    }
    assert_eq!(seen, 9, "six cells and three clouds");
    // Lava is the worst thing to stand in.
    let lava = t.materials[usize::from(mat(&t, "Lava").0)].contact_damage;
    let lava = lava.unwrap().per_tick;
    let rest = t.materials.iter().filter(|m| m.name != "Lava");
    let rest = rest.filter_map(|m| Some(m.contact_damage?.per_tick));
    assert!(rest.chain(sim::CLOUD_DAMAGE.map(|c| c.1)).all(|n| n < lava));
}

/// In play, for every pair of cells that hurt: two of one kind are as bad as the worse one, two kinds add up.
#[test]
fn pairs_of_cells_add_up_by_kind() {
    let t = tables();
    let hurts: Vec<_> = (0..t.materials.len() as u8)
        .map(MatId)
        .filter_map(|m| Some((m, t.materials[usize::from(m.0)].contact_damage?)))
        .collect();
    let mut added = 0;
    for (i, (a, da)) in hurts.iter().enumerate() {
        for (b, db) in &hurts[i + 1..] {
            let hit = if da.kind == db.kind {
                da.per_tick.max(db.per_tick)
            } else {
                added += 1;
                da.per_tick + db.per_tick
            };
            // Reactions between the two can only take some of it away. They may leave something else that hurts:
            // charged toxic gas explodes and burns on, which is a third kind and not counted here.
            let least = u32::from(HEALTH.div_ceil(hit) - 1) * sim::DAMAGE_TICK;
            if let Some(ticks) = lasts(&t, None, &[*a, *b], &[da.kind, db.kind], 600) {
                assert!(
                    ticks >= least,
                    "{a:?} and {b:?}: {ticks} ticks, not {least}"
                );
            }
        }
    }
    assert!(added > 5);
    let lava = mat(&t, "Lava");
    let ticks = lasts(&t, None, &[lava], &[], 600).expect("Lava takes a full health bar");
    assert!((570..=600).contains(&ticks), "20 ticks of 6: {ticks}");
}

/// Waits and prices never follow damage. The digest is v0.36.3's, over every rune with every
/// material it accepts, alone and behind each way of delivering it.
#[test]
fn no_wait_or_price_has_changed_and_none_follows_damage() {
    let t = tables();
    let digest = |t: &Tables| {
        let (mut sum, mut n) = (0xcbf2_9ce4_8422_2325_u64, 0);
        for way in [
            "",
            "ball ",
            "line ",
            "brush ",
            "liquid ",
            "ball on_impact line ",
        ] {
            for rune in &t.modules {
                let names = rune.materials.iter().filter_map(|m| t.mat(*m));
                let mut forms = vec![rune.id.clone()];
                forms.extend(names.map(|m| format!("{}:{}", rune.id, m.name)));
                for form in forms {
                    let Ok(spell) = content::starter::recipe(t, 0, &format!("{way}{form}")) else {
                        continue;
                    };
                    let points = sim::spell_points(t, &spell.0);
                    let ticks = sim::spell_cooldown_ticks(t, &spell.0);
                    for v in [u64::from(points), u64::from(ticks)] {
                        sum = (sum ^ v).wrapping_mul(0x0000_0100_0000_01b3);
                    }
                    n += 1;
                }
            }
        }
        (n, sum)
    };
    let now = digest(&t);
    assert_eq!(now, V0363, "a wait or a price has changed");
    for hps in [1, 200] {
        let mut tuned = t.clone();
        for m in &mut tuned.materials {
            if let Some(d) = &mut m.contact_damage {
                d.per_tick = hps;
            }
        }
        assert_eq!(digest(&tuned), now, "{hps} a tick");
    }
}

const V0363: (i32, u64) = (408, 8_469_154_768_279_787_271);

/// Lava got slower; the tide did not.
#[test]
fn the_tide_keeps_its_own_rate() {
    let t = tables();
    let Some(sim::tables::CalamityProps::LavaTide { per_tick, .. }) =
        t.calamity(sim::Calamity::LavaTide)
    else {
        panic!("no tide");
    };
    assert_eq!(*per_tick, 15);
}
