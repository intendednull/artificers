//! The card against the world: a player stands in two hazards at once, and what the sim takes from them
//! in each damage tick has to be what the card says per second.
use super::Comparison;
use sim::{
    Act, DamageKind, Level, MatId, MatchInit, MatchMode, SandboxOp, Sim, SimEvent, Tables,
    TickInput, WindPreset,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

/// Cells or a cloud of a material.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hazard {
    Cells(&'static str),
    Cloud(&'static str),
}
use Hazard::{Cells, Cloud};

impl Hazard {
    fn stage(self) -> String {
        match self {
            Cells(m) => format!("ball element:{m}"),
            Cloud(m) => format!("gas element:{m}"),
        }
    }
}

const ALL: [Hazard; 11] = [
    Cells("Lava"),
    Cells("Fire"),
    Cells("Acid"),
    Cells("Electricity"),
    Cells("Water"),
    Cells("Oil"),
    Cloud("Fire"),
    Cloud("Water"),
    Cloud("Slime"),
    Cloud("Acid"),
    Cloud("Electricity"),
];

/// Where the training dummies stand: in the way of a cloud, near its caster and further off.
const DUMMIES: [u16; 4] = [52, 68, 84, 100];

type Tick = BTreeMap<DamageKind, u16>;

/// Per dummy, damage tick and kind, what is lost by staying in both.
fn lost(t: &Arc<Tables>, both: [Hazard; 2]) -> [Vec<Tick>; DUMMIES.len()] {
    let mat = |name: &str| MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8);
    let mut init = MatchInit::duel(33, t);
    init.config.mode = MatchMode::Sandbox;
    init.config.wind = WindPreset::Calm;
    init.config.hp = 1_000;
    // A hall, so that a cloud stays in it.
    init.level = Level::flat(512, 288);
    let (stone, air) = (mat("Stone"), MatId::AIR);
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(stone);
        if (140..181).contains(&y) {
            row[16..160].fill(air);
        }
    }
    init.level.spawns = vec![(32, 180)];
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for slot in book.spells.iter_mut().chain(&mut book.ultimates) {
        slot.0.clear();
    }
    // A book may not be empty.
    book.spells[4] = content::starter::recipe(t, 4, "ball").unwrap();
    let mut clouds = vec![];
    for (slot, h) in both.into_iter().enumerate() {
        if let Cloud(_) = h {
            let spell = format!("{} duration_up", h.stage());
            book.spells[slot] = content::starter::recipe(t, slot, &spell).unwrap();
            clouds.push(slot as u8);
        }
    }
    // Ticks between two casts: flames and steam rise and are soon gone, but a fast row of plumes blows a
    // mist away again.
    let every = if clouds.len() == 1 && both.into_iter().any(mist) {
        90
    } else {
        15
    };
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut ticks = DUMMIES.map(|_| vec![]);
    for n in 0..360_usize {
        // Take away what was painted before, or liquids would fill the hall and push the clouds out.
        for y in 140..181_u16 {
            for x in 16..160_u16 {
                if sim.cells()[usize::from(y) * 512 + usize::from(x)].mat != air {
                    sim.paint_cell(x, y, air);
                }
            }
        }
        for at in sim.artificers().iter().skip(1).map(|a| a.pos) {
            for (k, h) in both.into_iter().enumerate() {
                if let Cells(m) = h {
                    // A few of each at the body, every tick, whatever they do to each other.
                    for x in at.x - 3..at.x + 3 {
                        sim.paint_cell(x as u16, (at.y - 2 + 3 * k as i32) as u16, mat(m));
                    }
                }
            }
        }
        let act = if n == 0 {
            Some(Act::Sandbox(SandboxOp::NoCooldowns(true)))
        } else if let Some(&x) = DUMMIES.get(n - 1) {
            Some(Act::Sandbox(SandboxOp::SpawnDummy { x, y: 180 }))
        } else if n % every == 0 && !clouds.is_empty() {
            let slot = clouds[n / every % clouds.len()];
            Some(Act::Cast { slot, power: 100 })
        } else {
            None
        };
        let mut events = vec![];
        let input = TickInput {
            act,
            ..TickInput::default()
        };
        sim.tick(input, &mut events);
        if sim.stats().damage_tick || n == 0 {
            ticks.iter_mut().for_each(|t| t.push(Tick::new()));
        }
        for e in events {
            if let SimEvent::Damage {
                artificer,
                amount,
                kind,
                ticked: true,
                ..
            } = e
                && let Some(ticks) = usize::from(artificer.0)
                    .checked_sub(1)
                    .and_then(|i| ticks.get_mut(i))
            {
                *ticks.last_mut().unwrap().entry(kind).or_default() += amount;
            }
        }
    }
    ticks
}

/// Clouds of slime, acid or charged mist.
fn mist(h: Hazard) -> bool {
    matches!(h, Cloud("Slime" | "Acid" | "Electricity"))
}

/// The usual loss of `kind` in the ticks in which every one of `kinds` hurt.
fn usual(ticks: &[Tick], kinds: &Tick, kind: DamageKind) -> Option<u16> {
    let mut seen = BTreeMap::<u16, u32>::new();
    let whole = ticks
        .iter()
        .filter(|t| kinds.keys().all(|k| t.contains_key(k)));
    for tick in whole {
        *seen.entry(tick[&kind]).or_default() += 1;
    }
    seen.into_iter().max_by_key(|&(_, n)| n).map(|(hit, _)| hit)
}

#[test]
fn every_pair_of_hazards_takes_what_the_card_says() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let per_second = (sim::TICKS_PER_SECOND / sim::DAMAGE_TICK) as u16;
    let mut wrong = String::new();
    let mut summed = 0;
    for (i, &a) in ALL.iter().enumerate() {
        for &b in &ALL[i + 1..] {
            // Fire makes steam of a mist, which burns more than the fire, and may keep the target dry.
            let steams = a == Cells("Fire") && mist(b);
            let spell = format!("{} on_impact {}", a.stage(), b.stage());
            let card = Comparison::read(&t, &content::starter::recipe(&t, 0, &spell).unwrap().0);
            let says: Tick = (card.lasting.iter())
                .filter(|h| h.rate > 0)
                .map(|h| (h.kind, h.rate / per_second))
                .collect();
            // The first half-seconds go by until the cloud is there.
            let ticks: Vec<Tick> = lost(&t, [a, b])
                .into_iter()
                .flat_map(|t| t[3..].to_vec())
                .collect();
            // Nothing hurts that the card doesn't name, whatever the two make of each other.
            let unnamed: BTreeSet<_> = (ticks.iter().flat_map(|t| t.keys()))
                .filter(|k| !says.contains_key(k))
                .collect();
            if !unnamed.is_empty() {
                wrong += &format!(
                    "\n{a:?} and {b:?}: the card says {says:?}, also {unnamed:?} in the sim"
                );
            }
            // A cell of the field holds one kind of mist, so two of them seldom hurt together. And a target that
            // is painted with oil in every tick stays coated in a fire that would have burned it off.
            if (mist(a) && mist(b)) || (a, b) == (Cells("Oil"), Cloud("Fire")) {
                continue;
            }
            let takes: Tick = (says.keys())
                .filter_map(|&k| Some((k, usual(&ticks, &says, k)?)))
                .collect();
            if takes != says && !steams {
                wrong +=
                    &format!("\n{a:?} and {b:?}: the card says {says:?}, the sim takes {takes:?}");
            }
            if let Some(total) = card.together() {
                summed += 1;
                let takes = takes.values().sum::<u16>() * per_second;
                let takes = u32::from(takes);
                if takes < total || (takes > total && !steams) {
                    wrong += &format!(
                        "\n{a:?} and {b:?}: together {total} on the card, {takes} in the sim"
                    );
                }
            }
        }
    }
    assert!(wrong.is_empty(), "per damage tick:{wrong}");
    assert!(summed > 20, "{summed} sums compared");
}
