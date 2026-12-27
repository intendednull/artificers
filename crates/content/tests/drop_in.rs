//! Where a Live Trial puts somebody who doesn't choose: on ground that holds, away from what hurts.
use sim::{
    ArtificerId, DamageKind, Level, MatId, MatchInit, MatchMode, Needs, Sim, SimEvent, Tables,
    TeamId, TickInput, WindPreset,
};
use std::{collections::BTreeMap, sync::Arc};

const ME: ArtificerId = ArtificerId(0);
/// How long after the shield a landing is watched.
const WATCHED: u32 = 3 * sim::TICKS_PER_SECOND;

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

fn mat(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: u32) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 20) % u64::from(sides)) as u32
    }
}

fn trial(t: &Arc<Tables>, level: Level, seed: u64) -> Sim {
    let mut init = MatchInit::duel(seed, t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.sudden_death.calamity = None;
    init.level = level;
    init.seats.resize(3, init.seats[0].clone());
    for (i, s) in init.seats.iter_mut().enumerate() {
        s.team = TeamId(i as u8);
    }
    Sim::new(t.clone(), &init).unwrap()
}

fn tick(sim: &mut Sim) -> Vec<SimEvent> {
    let mut events = vec![];
    if !matches!(sim.needs(), Needs::Finished(_)) {
        sim.tick_multi(&[TickInput::default(); 3], &mut events);
    }
    events
}

fn disc(sim: &mut Sim, (x, y, r): (i32, i32, i32), m: MatId) {
    let (w, h) = sim.size();
    for (dx, dy) in (-r..=r).flat_map(|dx| (-r..=r).map(move |dy| (dx, dy))) {
        let (x, y) = (x + dx, y + dy);
        let inside = (0..i32::from(w)).contains(&x) && (0..i32::from(h) - 4).contains(&y);
        if dx * dx + dy * dy <= r * r && inside {
            sim.paint_cell(x as u16, y as u16, m);
        }
    }
}

/// What a match leaves behind: craters, and lava, acid, fire and water in some of them.
fn ruin(sim: &mut Sim, dice: &mut Dice) {
    let t = sim.tables().clone();
    let (w, h) = sim.size();
    let holes = u32::from(w) * u32::from(h) / 6_000;
    for n in 0..holes {
        let at = (
            dice.roll(u32::from(w)) as i32,
            dice.roll(u32::from(h)) as i32,
        );
        let (name, r) = match n % 8 {
            0 => ("Lava", 4 + dice.roll(4)),
            1 | 2 => ("Acid", 4 + dice.roll(5)),
            3 => ("Fire", 3 + dice.roll(4)),
            4 => ("Water", 5 + dice.roll(4)),
            _ => ("Air", 8 + dice.roll(14)),
        };
        let m = if name == "Air" {
            MatId::AIR
        } else {
            mat(&t, name)
        };
        disc(sim, (at.0, at.1, r as i32), m);
    }
}

/// Where somebody came down, what they lost after the shield, and whether they left the map.
type Landing = ((i32, i32), BTreeMap<DamageKind, u32>, bool);

/// Knocks the first player out and lets the match choose. Then what hurt them in the time after the shield.
fn landing(sim: &mut Sim) -> Option<Landing> {
    let t = sim.tables().clone();
    let (lava, air) = (mat(&t, "Lava"), MatId::AIR);
    let down = |sim: &Sim| sim.live_life(ME).is_none_or(|l| l.down > 0 || l.lives == 0);
    for _ in 0..1_200 {
        if down(sim) {
            break;
        }
        let me = sim.artificers().into_iter().find(|a| a.id == ME)?;
        for (x, y) in (-3..3).flat_map(|x| (-5..5).map(move |y| (x, y))) {
            sim.paint_cell(
                (me.pos.x + x).max(0) as u16,
                (me.pos.y + y).max(0) as u16,
                lava,
            );
        }
        tick(sim);
        for (x, y) in (-8..8).flat_map(|x| (-10..12).map(move |y| (x, y))) {
            let (x, y) = ((me.pos.x + x).max(0), (me.pos.y + y).max(0));
            let (w, h) = sim.size();
            let at = usize::try_from(y).unwrap() * usize::from(w) + usize::try_from(x).unwrap();
            if x < i32::from(w) && y < i32::from(h) && sim.cells()[at].mat == lava {
                sim.paint_cell(x as u16, y as u16, air);
            }
        }
    }
    let at = (0..900).find_map(|_| {
        tick(sim).into_iter().find_map(|e| match e {
            SimEvent::Respawned {
                artificer: ME, at, ..
            } => Some((at.x, at.y)),
            _ => None,
        })
    })?;
    let shield = u32::from(sim.live_life(ME)?.shield);
    let (mut lost, mut out) = (BTreeMap::new(), false);
    for n in 0..shield + WATCHED {
        for e in tick(sim) {
            match e {
                SimEvent::Damage {
                    artificer: ME,
                    amount,
                    kind,
                    ..
                } if n >= shield => {
                    *lost.entry(kind).or_default() += u32::from(amount);
                }
                SimEvent::RingOut { artificer: ME, .. } => out = true,
                _ => {}
            }
        }
    }
    Some((at, lost, out))
}

/// The scene of a film: what was left of a jar on The Drowned Apothecary hung in the air, far from everybody, over
/// acid. It is as wide as a player, but they fall through it.
#[test]
fn the_shell_of_a_broken_jar_is_no_ground() {
    let t = tables();
    let levels = content::builtin::levels().unwrap();
    let (_, level) = levels.iter().find(|l| l.0 == "drowned_apothecary").unwrap();
    let mut level = level.to_sim();
    let (glass, acid) = (mat(&t, "Crystal"), mat(&t, "Acid"));
    let hole = 84..132;
    for y in 20..280_usize {
        for x in hole.clone() {
            let (dx, dy) = (x as i32 - 108, y as i32 - 97);
            // One cell of glass all round, open at the bottom.
            let shell = (30..=42).contains(&(dx * dx + dy * dy)) && dy < 5;
            level.cells[y * 512 + x] = match () {
                () if shell => glass,
                () if y >= 262 => acid,
                () => MatId::AIR,
            };
        }
    }
    let mut sim = trial(&t, level, 5);
    for _ in 0..30 {
        tick(&mut sim);
    }
    let mut spots = vec![];
    sim.respawn_spots(ME, &mut spots);
    assert!(spots.len() >= 4, "{spots:?}");
    let over = |x: i32| (hole.start as i32..hole.end as i32).contains(&x);
    assert!(!spots.iter().any(|s| over(s.x.into())), "{spots:?}");
    let (at, lost, out) = landing(&mut sim).unwrap();
    assert!(!over(at.0) && lost.is_empty() && !out, "{at:?} {lost:?}");
}

/// On every map, in ruins, whoever does nothing lands somewhere they can stay for a while. Before SIM 44 one landing in
/// eleven hurt within three seconds of the shield.
#[test]
fn a_drop_into_a_ruined_map_seldom_hurts() {
    let t = tables();
    let (mut all, mut hurt) = (0, vec![]);
    for (n, (id, level)) in content::builtin::levels().unwrap().iter().enumerate() {
        let seed = n as u64 + 1;
        let mut sim = trial(&t, level.to_sim(), seed);
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
        for _ in 0..3 {
            ruin(&mut sim, &mut dice);
            for _ in 0..90 {
                tick(&mut sim);
            }
            let Some((at, lost, out)) = landing(&mut sim) else {
                break;
            };
            all += 1;
            if out || !lost.is_empty() {
                hurt.push(format!("{id} at {at:?}: {lost:?}"));
            }
        }
    }
    assert!(all >= 40, "{all} landings");
    assert!(hurt.len() <= 1, "{} of {all}: {hurt:?}", hurt.len());
}
