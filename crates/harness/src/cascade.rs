//! Spells whose pieces release or split again: the most expensive thing one spell can do. A
//! player put a whole book into one such spell and their game lagged (operator, 2026-12-23).
//!
//! [`chain`] and [`rebound`] write recipes, [`run`] casts one in a [`Scene`] and counts the work,
//! and [`WORST`] has the ones to watch. The counts are the
//! same on every machine, so `tests/split_cascade.rs` can hold them. Times are for a quiet machine.

use std::sync::{Arc, OnceLock};

use sim::{
    Act, DirtyRect, MatchConfig, MatchMode, Needs, SandboxOp, Sim, SimEvent, Tables, TeamId,
    TickInput,
};

/// The worst spells there are, and two that must not get slow again. `bounce*3` is three Bounces.
///
/// Since SIM 40 the rays of a Split share its strength, so splitting again and again is cheap. A
/// chain of On Bounce isn't: each Ball releases up to three times, in every stage. The first five
/// were found on 2026-12-23 by breeding spells from all runes and by trying 2,184 such chains, and
/// picked by the instructions of one cast in the practice cavern: 24, 16, 14, 13 and 3 billion,
/// where a plain Ball takes 0.4. Nothing proves that there are no worse ones. "most balls" costs
/// the simulation little but fills the screen, and "chain fire" is close to what the player had
/// whose game lagged: Balls that "either did explode or they were on fire".
pub const WORST: [(&str, &str); 7] = [
    (
        "oil lake",
        "ball bounce*3 on_bounce ball bounce*3 on_bounce ball explosive*2 bounce*3 on_bounce ball bounce*3 on_bounce range_up*4 ball bounce*3 on_bounce ball bounce*3 on_bounce liquid:Oil range_up size_up range_up*4 split range_up*10",
    ),
    (
        "oil jets",
        "ball range_up size_up bounce*3 on_bounce ball bounce*3 on_bounce ball explosive bounce*3 on_bounce ball bounce range_up bounce*2 on_bounce bounce*2 ball bounce on_bounce ball bounce*3 on_bounce liquid:Oil explosive range_up duration_up range_up*14",
    ),
    (
        "oil balls",
        "ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball element:Oil explosive trail split size_up*3",
    ),
    (
        "split jets",
        "ball bounce*3 on_bounce ball bounce*4 on_bounce ball bounce*3 on_bounce ball bounce*4 on_bounce ball bounce*3 explosive*2 bounce on_bounce liquid:Oil explosive split*4 range_up*6 explosive range_up*17",
    ),
    (
        "rebound",
        "ball range_up*2 shatter bounce*4 trail duration_up*2 transmute:Oil*6 duration_up trail*2 bounce power_up repulsion bounce*3 explosive size_up element:Brimstone*3 element:Acid size_up*3 split_ring range_up size_up*3 range_up*2 size_up*2 split size_up split_ring size_up*4 on_bounce split_ring*4 trail explosive",
    ),
    (
        "most balls",
        "ball bounce*3 split_ring on_bounce ball bounce*3 split_ring on_bounce ball bounce*3 split_ring on_bounce ball bounce*3 split_ring on_bounce ball split_ring*20",
    ),
    (
        "chain fire",
        "ball bounce*3 split on_bounce ball bounce*3 split on_bounce ball bounce*3 split on_bounce ball bounce*3 split on_bounce ball element:Oil explosive trail split*13",
    ),
];

/// [`WORST`] as recipes.
pub fn worst() -> [(&'static str, String); 7] {
    WORST.map(|(name, short)| (name, written_out(short)))
}

/// `ball bounce*2` as `ball bounce bounce`.
pub fn written_out(short: &str) -> String {
    let words = short.split(' ').map(|word| match word.split_once('*') {
        Some((rune, n)) => vec![rune; n.parse().expect("a number after the star")].join(" "),
        None => word.to_owned(),
    });
    words.collect::<Vec<_>>().join(" ")
}

/// How long a cast is followed. The longest a Ball flies is 600 ticks, and each piece starts anew.
pub const TICKS: u32 = 900;

/// The joints that can hold a chain together. A Ball that releases at a rebound needs a Bounce.
pub const TRIGGERS: [&str; 5] = ["on_impact", "on_bounce", "airburst", "pulse", "short_fuse"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// One player and the target dummy in the shape of the practice cavern, without cooldowns.
    Practice,
    /// Two players who take turns, on the largest shipped map.
    Duel,
    /// A Live Trial on the same map in which everybody casts at once.
    Live(u8),
}

/// What one cast (or, with `again`, casting without a pause) made the simulation do.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    /// Ticks until the match was over, or all that were asked for.
    pub ticks: u32,
    pub casts: u32,
    /// Most bodies in the air at once.
    pub peak: u32,
    /// Bodies, summed over the ticks: each of them is moved once a tick.
    pub flown: u64,
    pub spawned: u32,
    pub impacts: u32,
    pub explosions: u32,
    /// 32x32 chunks the automaton visited, summed over the ticks.
    pub chunks: u64,
    /// Cells in the changed rectangles the client has to upload, summed over the ticks.
    pub cells: u64,
    /// Most bytes a snapshot needs beyond the cells of the map.
    pub snapshot: u32,
    /// Only with the `profile` feature: rays asked for, and those the two limits kept back.
    pub launches: u64,
    pub over_allowance: u64,
    pub over_bodies: u64,
    pub hash: u64,
}

pub fn tables() -> Arc<Tables> {
    static DATA: OnceLock<Arc<Tables>> = OnceLock::new();
    DATA.get_or_init(|| {
        let files = content::load(&content::builtin::files()).expect("built-in content loads");
        Arc::new(content::compile(&files).expect("built-in content compiles"))
    })
    .clone()
}

/// Points of a recipe, or `None` if it is no valid spell.
pub fn points(t: &Tables, recipe: &str) -> Option<u16> {
    let spell = content::starter::recipe(t, 0, recipe).ok()?;
    Some(sim::spell_weight(t, &spell.0))
}

fn repeat(word: &str, n: usize) -> String {
    format!(" {word}").repeat(n)
}

/// A chain of Balls, `rays[i]` of them at each stage, joined by `trigger`. `bounces` is what each
/// Ball that waits for a rebound gets.
pub fn chain(
    rays: &[usize],
    trigger: &str,
    shape: &str,
    explosive: Explode,
    bounces: usize,
) -> String {
    let last = rays.len() - 1;
    let mut out = String::new();
    for (i, n) in rays.iter().enumerate() {
        out += if i == 0 { "ball" } else { " ball" };
        if trigger == "on_bounce" && i < last {
            out += &repeat("bounce", bounces);
        }
        if let Explode::Every(size) | Explode::Last(size) = explosive
            && (i == last || matches!(explosive, Explode::Every(_)))
        {
            out += " explosive";
            out += &repeat("size_up", size);
        }
        out += &repeat(shape, n - 1);
        if i < last {
            out += &format!(" {trigger}");
        }
    }
    out
}

/// One Ball that divides at each rebound, and whose children do the same. `explosive` holds the
/// levels of Size.
pub fn rebound(bounces: usize, ways: usize, shape: &str, explosive: Option<usize>) -> String {
    let blast = explosive.map(|size| format!(" explosive{}", repeat("size_up", size)));
    format!(
        "ball{}{} on_bounce{}",
        repeat("bounce", bounces),
        blast.unwrap_or_default(),
        repeat(shape, ways - 1)
    )
}

/// Which Balls of a chain explode, with how many levels of Size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Explode {
    No,
    Last(usize),
    Every(usize),
}

/// The practice cavern's ground: `hub/sluice.rs` in the client, without its picture.
fn practice() -> content::LevelData {
    let floor = |x: u16| match x {
        0 | 511 => 0,
        1..=104 => 172,
        105..=115 => 218 + (x - 105),
        116..=122 => 245 + (x - 116),
        123..=312 => 252,
        313..=321 => 252 - (x - 313),
        322..=336 => 235 - (x - 322),
        337..=341 => 198 - (x - 337),
        342..=349 => 193,
        350..=369 => 157,
        370..=490 => 193,
        _ => 146,
    };
    let mut d = ui::docs::LevelDoc::empty();
    d.wind = 0;
    d.spawns = vec![(59, 171), (218, 235)];
    for x in 0..d.w {
        for y in floor(x)..d.h {
            d.set(x, y, 1);
        }
    }
    for x in 116..322 {
        for y in 236..floor(x) {
            d.set(x, y, 9);
        }
    }
    for x in 370..491 {
        for y in 165..193 {
            d.set(x, y, 15);
        }
    }
    d.to_level_data()
}

/// A match with `recipe` on the first shortcut of everybody, ready to cast.
pub fn stage(t: &Arc<Tables>, scene: Scene, recipe: &str) -> Result<Sim, String> {
    let (mode, players) = match scene {
        Scene::Practice => (MatchMode::Sandbox, 1),
        Scene::Duel => (MatchMode::Duel, 2),
        Scene::Live(n) => (MatchMode::Live, n),
    };
    let level = if scene == Scene::Practice {
        practice()
    } else {
        content::builtin::levels()
            .map_err(|e| format!("{e:?}"))?
            .into_iter()
            .map(|(_, l)| l)
            .max_by_key(|l| (l.cells.len(), l.meta.title.len()))
            .ok_or("no maps")?
    };
    let mut config = MatchConfig::duel();
    config.mode = mode;
    let mut book = t.default_spellbook.clone();
    for r in book.spells.iter_mut().chain(&mut book.ultimates) {
        r.0.clear();
    }
    book.spells[0] = content::starter::recipe(t, 0, recipe)?;
    let seats: Vec<_> = (0..players)
        .map(|i| content::LocalSeat {
            team: TeamId(i),
            spellbook: book.clone(),
            skin: None,
        })
        .collect();
    let (start, blobs) =
        content::local_start(7, config, &level, &seats).map_err(|e| format!("{e:?}"))?;
    let init = content::resolve(&start, &blobs, t).map_err(|e| format!("{e:?}"))?;
    let mut sim = Sim::new(t.clone(), &init).map_err(|e| format!("{e:?}"))?;
    let mut ev = vec![];
    if scene == Scene::Practice {
        for op in [
            SandboxOp::NoCooldowns(true),
            SandboxOp::SpawnDummy { x: 218, y: 235 },
        ] {
            let act = Some(Act::Sandbox(op));
            tick(
                &mut sim,
                TickInput {
                    act,
                    ..Default::default()
                },
                &mut ev,
            );
        }
    }
    // Past the opening shields, and in a duel up to the first turn.
    for _ in 0..240 {
        if scene == Scene::Duel && matches!(sim.needs(), Needs::Input(_)) {
            break;
        }
        tick(&mut sim, TickInput::default(), &mut ev);
    }
    Ok(sim)
}

/// One tick in which everybody does the same.
fn tick(sim: &mut Sim, input: TickInput, ev: &mut Vec<SimEvent>) {
    match sim.needs() {
        Needs::All => sim.tick_multi(&[input; 6], ev),
        Needs::Input(_) => sim.tick(input, ev),
        _ => sim.tick(TickInput::default(), ev),
    }
}

/// Casts `recipe` at `aim` (tenths of a degree above level) with full power and follows it for
/// `ticks`. `again` casts whenever the spell is ready. `each` runs one tick, so that a caller can
/// time it.
pub fn run(
    sim: &mut Sim,
    aim: i32,
    ticks: u32,
    again: bool,
    mut each: impl FnMut(&mut dyn FnMut()),
) -> Work {
    let mut w = Work::default();
    let (mut ev, mut dirty): (Vec<SimEvent>, Vec<DirtyRect>) = (vec![], vec![]);
    let (width, height) = sim.size();
    let map = usize::from(width) * usize::from(height) * 4;
    sim.drain_render_dirty(&mut dirty);
    for n in 0..ticks {
        // One cast often ends a match. Nothing moves after that.
        if matches!(sim.needs(), Needs::Finished(_)) {
            break;
        }
        w.ticks += 1;
        ev.clear();
        dirty.clear();
        let act = (n == 0 || again && n % 6 == 0).then_some(Act::Cast {
            slot: 0,
            power: 100,
        });
        let input = TickInput {
            aim: agent::angle_from_decideg(aim),
            act,
            ..Default::default()
        };
        each(&mut || tick(sim, input, &mut ev));
        for e in &ev {
            match e {
                SimEvent::Cast { .. } => w.casts += 1,
                SimEvent::BodySpawned { .. } => w.spawned += 1,
                SimEvent::Impact { .. } => w.impacts += 1,
                SimEvent::Explosion { .. } => w.explosions += 1,
                _ => {}
            }
        }
        let bodies = sim.bodies().len() as u32;
        w.peak = w.peak.max(bodies);
        w.flown += u64::from(bodies);
        w.chunks += u64::from(sim.stats().awake_chunks);
        sim.drain_render_dirty(&mut dirty);
        w.cells += (dirty.iter())
            .map(|r| u64::from(r.w) * u64::from(r.h))
            .sum::<u64>();
        if n % 30 == 0 {
            w.snapshot = w
                .snapshot
                .max(sim.snapshot().len().saturating_sub(map) as u32);
        }
    }
    #[cfg(feature = "profile")]
    {
        let p = sim.spell_profile();
        (w.launches, w.over_allowance, w.over_bodies) =
            (p.launches, p.over_allowance, p.over_bodies);
    }
    w.hash = sim.state_hash();
    w
}
