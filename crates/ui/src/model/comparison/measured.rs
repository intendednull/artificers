//! The card against the world: a player stands in two hazards at once, and what the sim takes from them
//! in each damage tick has to be what the card says per second.
use super::Comparison;
use sim::{
    Act, DamageKind, Level, MatId, MatchInit, MatchMode, SandboxOp, Sim, SimEvent, Tables,
    TickInput, WindPreset,
};
use std::{collections::BTreeMap, sync::Arc};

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
    let mut clouds = vec![];
    for (slot, h) in both.into_iter().enumerate() {
        if let Cloud(_) = h {
            let spell = format!("{} duration_up", h.stage());
            book.spells[slot] = content::starter::recipe(t, slot, &spell).unwrap();
            clouds.push(slot as u8);
        }
    }
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut ticks = DUMMIES.map(|_| vec![]);
    for n in 0..360_usize {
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
        } else if n % 15 == 0 && !clouds.is_empty() {
            let slot = clouds[n / 15 % clouds.len()];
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

#[test]
fn every_pair_of_hazards_takes_what_the_card_says() {
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let mut report = String::new();
    for (i, a) in ALL.into_iter().enumerate() {
        for b in &ALL[i + 1..] {
            let spell = format!("{} on_impact {}", a.stage(), b.stage());
            let card = Comparison::read(&t, &content::starter::recipe(&t, 0, &spell).unwrap().0);
            let says: BTreeMap<_, _> = card
                .lasting
                .iter()
                .filter(|h| h.rate > 0)
                .map(|h| (h.kind, h.rate / 2))
                .collect();
            let ticks = lost(&t, [a, *b]);
            report += &format!(
                "PAIR {a:?} + {b:?}: card {says:?} together {:?}\n",
                card.together()
            );
            for (x, ticks) in DUMMIES.iter().zip(&ticks) {
                report += &format!("  at {x}: {:?}\n", &ticks[3..]);
            }
        }
    }
    panic!("{report}");
}
