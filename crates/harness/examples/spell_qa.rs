//! Spell library QA probe. Casts recipes on the practice cavern's stage and
//! records what a player could see: changed pixels, gas, blasts, damage and
//! movement, each compared with the same recipe minus one card. The Workshop's
//! own words, price and Idle reason come from the real UI model.
//!
//! ```sh
//! cargo run --release -p harness --example spell_qa -- singles > singles.jsonl
//! ```
//! Modes: `value <distance>` (best aim against one target, by price), `wall`
//! (emitters against cover at each distance), `singles`, `pairs`, `chains`, `starters`, `lessons`, `palette`,
//! `batch` (one `stage|degrees|power|dummy x|recipe` per input line), `noise`,
//! `book` (Workshop import code per seven recipe lines) and `cast <open|wall> <degrees> <power> <recipe>`. A second argument
//! limits `singles`, `pairs` and `chains` to one opening emitter, so slices can
//! run side by side.

use serde_json::{Value, json};
use sim::tables::{DeliveryKind, ModuleKind};
use sim::{
    Act, Level, MatId, MatchConfig, MatchInit, MatchMode, ModuleRef, SandboxOp, Sim, SimEvent,
    Tables, TickInput,
};
use std::collections::BTreeMap;
use std::sync::Arc;
use ui::{Catalog, UiAction, UiModel, ids};

const W: u16 = 160;
const H: u16 = 120;
const CASTER_X: u16 = 24;
const FLOOR_Y: u16 = 92;
const HP: u16 = 200;
const TICKS: usize = 480;
const STEP: usize = 6;

fn mat(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

/// Same layout as the client's practice cavern (`ui_view/testbox.rs`).
fn level(t: &Tables, slab: bool, wall_x: u16) -> Level {
    let wall_x = usize::from(wall_x);
    let (bedrock, stone, wood) = (mat(t, "Bedrock"), mat(t, "Stone"), mat(t, "Wood"));
    let (w, h) = (usize::from(W), usize::from(H));
    let mut cells = vec![MatId::AIR; w * h];
    for y in 0..h {
        for x in 0..w {
            let floor = usize::from(FLOOR_Y) + usize::from((96..=138).contains(&x));
            cells[y * w + x] = if x < 3 || x >= w - 3 || y < 3 || y >= h - 3 {
                bedrock
            } else if y >= floor || slab && (wall_x..=wall_x + 10).contains(&x) && y >= 72 {
                stone
            } else if !slab && (136..=142).contains(&x) && (78..floor).contains(&y) {
                wood
            } else {
                MatId::AIR
            };
        }
    }
    Level {
        piece_set: None,
        w: W,
        h: H,
        cells,
        spawns: vec![(CASTER_X, FLOOR_Y - 1)],
    }
}

#[derive(Clone, Copy)]
struct Stage {
    slab: bool,
    /// Left face of the slab. Practice uses 44.
    wall_x: u16,
    /// Practice puts the dummy at 68 behind the slab, else at 118.
    dummy: u16,
    seed: u64,
    /// `None` uses the practice cavern's own default for the emitter.
    launch: Option<(i32, u8)>,
}

impl Stage {
    fn new(slab: bool) -> Self {
        Self {
            slab,
            wall_x: 44,
            dummy: if slab { 68 } else { 118 },
            seed: 0x5EED_0000,
            launch: None,
        }
    }
    fn name(self) -> &'static str {
        if self.slab { "wall" } else { "open" }
    }
}

#[derive(Clone)]
struct Frame {
    cells: Vec<u8>,
    /// Dominant visible vapor per coarse cell. Zero when nothing shows.
    gas: Vec<u8>,
    bodies: Vec<(i32, i32)>,
    actors: Vec<(i32, i32, u16)>,
}

#[derive(Default)]
struct Trace {
    frames: Vec<Frame>,
    explosions: Vec<(usize, u16)>,
    damage: BTreeMap<(bool, String), u32>,
    spawns: Vec<usize>,
    stamps: usize,
    pending: bool,
    fields: bool,
    dummy_move: i32,
    caster_move: i32,
    statuses: Vec<(bool, u8)>,
    rejected: Option<String>,
    /// Tick, amount and cause of each hit on the target.
    hits: Vec<(usize, u16, String)>,
}

fn degrees(deg: f64) -> u16 {
    (deg.rem_euclid(360.) * 65536. / 360.).round() as u32 as u16
}

fn delivery(t: &Tables, rail: &[ModuleRef]) -> Option<DeliveryKind> {
    rail.iter()
        .find_map(|r| match t.modules[usize::from(r.module)].kind {
            ModuleKind::Delivery(k) => Some(k),
            _ => None,
        })
}

fn launch(t: &Tables, rail: &[ModuleRef], stage: Stage) -> (u16, u8) {
    if let Some((deg, power)) = stage.launch {
        return (degrees(f64::from(deg)), power);
    }
    let (rise, power) = match delivery(t, rail) {
        Some(DeliveryKind::Lob) => (0.28f64, 79),
        Some(DeliveryKind::Brush | DeliveryKind::Drill) => (0., 92),
        _ => (0.026, 88),
    };
    (degrees(rise.atan().to_degrees()), power)
}

fn frame(sim: &Sim) -> Frame {
    let gas = sim.gas_snapshot().map_or_else(Vec::new, |g| {
        (0..g.neutral.len())
            .map(|i| {
                if !g.cloud_contact(i).0 {
                    return 0;
                }
                let d = [
                    g.neutral[i],
                    g.miasma[i],
                    g.brine[i],
                    g.ether[i],
                    g.steam[i],
                    g.flame[i],
                ];
                let top = (0..6).max_by_key(|&k| d[k]).unwrap();
                1 + top as u8 + 8 * (g.flavor[i] & 31)
            })
            .collect()
    });
    Frame {
        // Burning and charged cells look different from the bare material.
        cells: sim
            .cells()
            .iter()
            .map(|c| c.mat.0 | (c.flags.bits() & 0b110) << 5)
            .collect(),
        gas,
        bodies: sim.bodies().iter().map(|b| (b.pos.x, b.pos.y)).collect(),
        actors: sim
            .artificers()
            .iter()
            .map(|a| (a.pos.x, a.pos.y, a.hp))
            .collect(),
    }
}

fn run(t: &Arc<Tables>, rail: &[ModuleRef], stage: Stage) -> Trace {
    let mut init = MatchInit::duel(stage.seed, t);
    init.config = MatchConfig {
        mode: MatchMode::Sandbox,
        hp: HP,
        ..MatchConfig::duel()
    };
    init.level = level(t, stage.slab, stage.wall_x);
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    // A match refuses a wholly empty book. The idle control holds a Ball
    // and never casts it.
    book.spells[0].0 = if rail.is_empty() {
        content::starter::recipe(t, 0, "ball").unwrap().0
    } else {
        rail.to_vec()
    };
    let mut out = Trace::default();
    let mut sim = match Sim::new(t.clone(), &init) {
        Ok(s) => s,
        Err(e) => {
            out.rejected = Some(format!("{e:?}"));
            return out;
        }
    };
    let mut events = vec![];
    for op in [
        SandboxOp::NoCooldowns(true),
        SandboxOp::SpawnDummy {
            x: stage.dummy,
            y: FLOOR_Y - 1,
        },
    ] {
        sim.tick(
            TickInput {
                act: Some(Act::Sandbox(op)),
                ..Default::default()
            },
            &mut events,
        );
    }
    for _ in 0..4 {
        sim.tick(TickInput::default(), &mut events);
    }
    let start: Vec<_> = sim.artificers().iter().map(|a| a.pos).collect();
    let (aim, power) = launch(t, rail, stage);
    for tick in 0..TICKS {
        events.clear();
        sim.tick(
            TickInput {
                aim,
                act: (tick == 0 && !rail.is_empty()).then_some(Act::Cast { slot: 0, power }),
                ..Default::default()
            },
            &mut events,
        );
        for ev in &events {
            match ev {
                SimEvent::InputRejected { reason, .. } => {
                    out.rejected = Some(format!("{reason:?}"));
                }
                SimEvent::Explosion { radius, .. } => out.explosions.push((tick, *radius)),
                SimEvent::BodySpawned { .. } => out.spawns.push(tick),
                SimEvent::Stamp { .. } => out.stamps += 1,
                SimEvent::StatusApplied { artificer, status } => {
                    let hit = (artificer.0 == 0, *status);
                    if !out.statuses.contains(&hit) {
                        out.statuses.push(hit);
                    }
                }
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause,
                    ..
                } => {
                    let why = match cause {
                        sim::DamageCause::Contact { mat } => {
                            format!("Touch {}", t.materials[usize::from(mat.0)].name)
                        }
                        other => format!("{other:?}")
                            .split([' ', '{'])
                            .next()
                            .unwrap()
                            .to_owned(),
                    };
                    *out.damage.entry((artificer.0 == 0, why)).default_or() += u32::from(*amount);
                }
                _ => {}
            }
        }
        for a in sim.artificers() {
            let s = start[usize::from(a.id.0)];
            let d = (a.pos.x - s.x).abs().max((a.pos.y - s.y).abs());
            if a.id.0 == 0 {
                out.caster_move = out.caster_move.max(d);
            } else {
                out.dummy_move = out.dummy_move.max(d);
            }
        }
        out.pending |= sim.pending_triggers().next().is_some();
        out.fields |= sim.active_phenomena().next().is_some();
        if tick % STEP == 0 {
            out.frames.push(frame(&sim));
        }
    }
    out
}

trait DefaultOr<'a, V> {
    fn default_or(self) -> &'a mut V;
}
impl<'a, K: Ord, V: Default> DefaultOr<'a, V> for std::collections::btree_map::Entry<'a, K, V> {
    fn default_or(self) -> &'a mut V {
        self.or_default()
    }
}

/// One coarse gas cell covers about eight cavern pixels.
const GAS_PX: usize = 8;

fn px(a: &Frame, b: &Frame) -> usize {
    let cells = a.cells.iter().zip(&b.cells).filter(|(x, y)| x != y).count();
    let n = a.gas.len().max(b.gas.len());
    let at = |g: &[u8], i: usize| g.get(i).copied().unwrap_or(0);
    let gas = (0..n).filter(|&i| at(&a.gas, i) != at(&b.gas, i)).count();
    cells + gas * GAS_PX
}

/// How far apart two casts look, over the whole run.
fn compare(a: &Trace, b: &Trace) -> Value {
    let (mut peak, mut when, mut seen, mut first) = (0, 0, 0, None);
    let (mut body, mut actor) = (0, 0);
    for (i, (x, y)) in a.frames.iter().zip(&b.frames).enumerate() {
        let d = px(x, y);
        if d > peak {
            (peak, when) = (d, i * STEP);
        }
        if d >= 12 {
            seen += STEP;
            first.get_or_insert(i * STEP);
        }
        if x.bodies.len() != y.bodies.len() {
            body = body.max(99);
        }
        for (p, q) in x.bodies.iter().zip(&y.bodies) {
            body = body.max((p.0 - q.0).abs().max((p.1 - q.1).abs()));
        }
        for (p, q) in x.actors.iter().zip(&y.actors) {
            actor = actor.max((p.0 - q.0).abs().max((p.1 - q.1).abs()));
        }
    }
    let end = a
        .frames
        .last()
        .zip(b.frames.last())
        .map_or(0, |(x, y)| px(x, y));
    json!({"peak":peak,"at":when,"seen":seen,"first":first,"end":end,"body":body,"actor":actor,
        "dmg": total(a, false) as i64 - total(b, false) as i64,
        "self": total(a, true) as i64 - total(b, true) as i64,
        "field": a.fields != b.fields,
        "boom": a.explosions.len() as i64 - b.explosions.len() as i64})
}

fn total(t: &Trace, caster: bool) -> u32 {
    t.damage
        .iter()
        .filter(|((c, _), _)| *c == caster)
        .map(|(_, n)| n)
        .sum()
}

/// What the cast did to an untouched cavern.
fn summary(t: &Tables, a: &Trace, idle: &Trace) -> Value {
    let hist = |f: &Frame| {
        let mut n = [0i64; 64];
        for c in &f.cells {
            n[usize::from(c & 63)] += 1;
        }
        n
    };
    let base = hist(&idle.frames[0]);
    let mut high = [0i64; 64];
    let mut last = [0i64; 64];
    let mut gas_peak = 0;
    let mut gas_last = 0;
    let mut species = BTreeMap::<u8, usize>::new();
    for (i, f) in a.frames.iter().enumerate() {
        let h = hist(f);
        for m in 0..64 {
            last[m] = h[m] - base[m];
            high[m] = high[m].max(last[m]);
        }
        let n = f.gas.iter().filter(|g| **g != 0).count();
        gas_peak = gas_peak.max(n);
        if n > 4 {
            gas_last = i * STEP;
        }
        for g in f.gas.iter().filter(|g| **g != 0) {
            *species.entry((g - 1) % 8).or_default() += 1;
        }
    }
    let named = |v: [i64; 64], floor: i64| -> BTreeMap<String, i64> {
        t.materials
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(i, _)| v[*i].abs() >= floor)
            .map(|(i, m)| (m.name.clone(), v[i]))
            .collect()
    };
    let kinds = ["neutral", "fuel", "heavy", "aether", "steam", "flame"];
    let vapor: Vec<_> = {
        let mut v: Vec<_> = species.into_iter().collect();
        v.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        v.iter()
            .take(2)
            .map(|(k, _)| kinds.get(usize::from(*k)).copied().unwrap_or("?"))
            .collect()
    };
    let dmg = |caster: bool| -> BTreeMap<&str, u32> {
        a.damage
            .iter()
            .filter(|((c, _), _)| *c == caster)
            .map(|((_, k), n)| (k.as_str(), *n))
            .collect()
    };
    json!({"peak":named(high,3),"end":named(last,3),"gas":gas_peak,"gas_until":gas_last,"vapor":vapor,
        "booms":a.explosions.len(),"boom":a.explosions.iter().map(|e|e.1).max(),
        "boom_at":a.explosions.first().map(|e|e.0),
        "dummy":dmg(false),"caster":dmg(true),"dummy_move":a.dummy_move,"caster_move":a.caster_move,
        "spawns":a.spawns.len(),"spawn_at":a.spawns.iter().take(8).collect::<Vec<_>>(),
        "stamps":a.stamps,"field":a.fields,"pending":a.pending,"rejected":a.rejected,
        "status":a.statuses.iter().map(|(me,s)|format!("{}{s}",if *me{"me:"}else{""})).collect::<Vec<_>>()})
}

struct Lab {
    t: Arc<Tables>,
    cat: Arc<Catalog>,
}

impl Lab {
    fn recipe(&self, text: &str) -> Vec<ModuleRef> {
        content::starter::recipe(&self.t, 0, text)
            .unwrap_or_else(|e| panic!("{text}: {e}"))
            .0
    }

    fn token(&self, r: ModuleRef) -> String {
        let id = &self.t.modules[usize::from(r.module)].id;
        match r.material.and_then(|m| self.t.mat(m)) {
            Some(m) => format!("{id}:{}", m.name),
            None => id.clone(),
        }
    }

    fn text(&self, rail: &[ModuleRef]) -> String {
        rail.iter()
            .map(|&r| self.token(r))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The Workshop's words for one tile, reached the way a shared link does.
    fn words(&self, rail: &[ModuleRef], tile: u16) -> Value {
        let runes = self.text(rail).replace(':', "-").replace(' ', ".");
        let mut m = UiModel::new(self.cat.clone(), 7);
        m.update(UiAction::TrySpell(format!("#spell=1.{runes}")));
        if m.combo().is_none_or(|c| !c.shared) {
            return Value::Null;
        }
        m.update(UiAction::Click(ids::BTN_COMBO_USE.id()));
        let snap = m.view();
        let hint = ids::SLOT_CRAFT_RUNE
            .at(tile)
            .and_then(|id| snap.nodes.get(&id))
            .and_then(|n| n.tooltip.as_ref())
            .map(|t| t.summary.clone());
        json!({"hint":hint,"cast":snap.nodes.get(&ids::READOUT_CRAFT_SPELL_STATS.id()).map(|n|n.label.clone())})
    }

    fn state(&self, rail: &[ModuleRef]) -> Value {
        json!({"on":sim::rune_activity(&self.t, rail)[..rail.len()].to_vec(),
            "pts":sim::spell_points(&self.t, rail),
            "wait":sim::spell_cooldown_ticks(&self.t, rail),
            "why":ui::workshop_warnings(&self.t, rail)})
    }

    /// Every current binding of a kind, in library order.
    fn bindings(&self, want: impl Fn(&ModuleKind) -> bool) -> Vec<ModuleRef> {
        let mut out = vec![];
        for (i, m) in self.t.modules.iter().enumerate() {
            if !sim::workshop_rune(m) || !want(&m.kind) {
                continue;
            }
            let module = i as u8;
            if m.materials.is_empty() {
                out.push(ModuleRef {
                    module,
                    material: None,
                });
            }
            out.extend(m.materials.iter().map(|&mat| ModuleRef {
                module,
                material: Some(mat),
            }));
        }
        out
    }
}

/// Recipes grouped by question. `x*4` repeats a level.
const VALUE: &[&str] = &[
    "ball",
    "ball explosive",
    "ball explosive split*4",
    "ball explosive split_ring*4",
    "ball explosive power_up*2",
    "ball explosive size_up*2",
    "ball straight explosive split*4",
    "ball straight explosive power_up*2",
    "ball homing_drift explosive split*4",
    "ball homing_drift explosive power_up*2",
    "ball explosive split*4 power_up*2",
    "ball explosive power_up*4",
    "ball split*4",
    "line",
    "line split*4",
    "line explosive",
    "line explosive split*4",
    "line element:Electricity",
    "line element:Lava",
    "gas element:Acid",
    "gas element:Fire",
    "gas element:Water",
    "gas element:HexOoze",
    "gas element:Slime",
    "gas element:Electricity",
    "gas element:Oil explosive",
    "liquid:Lava",
    "liquid:Acid",
    "liquid:Water element:Electricity",
    "brush:Lava",
    "ball element:Fire",
    "ball element:Electricity",
    "ball element:Acid",
    "ball element:Lava",
    "ball element:Lava split*4",
    "ball create_terrain:Lava",
    "ball transmute:Lava",
    "ball volcano",
    "ball black_hole",
    "ball repulsion",
    "ball on_impact liquid:Lava",
    "ball on_impact gas element:HexOoze",
    "ball on_impact gas element:Electricity",
    "ball on_impact gas element:Fire",
    "ball on_impact ball explosive split_ring*4",
    "ball airburst ball explosive split*4",
    "ball sticky explosive",
    "ball bounce*2 explosive",
    "ball weightless explosive",
    "ball boomerang explosive",
    "ball explosive force_up*2",
    "ball pulse ball explosive",
    "ball when_near ball explosive",
    "ball element:Lava trail",
];

fn expand(text: &str) -> String {
    text.split(' ')
        .flat_map(|w| {
            let (id, n) = w.split_once('*').unwrap_or((w, "1"));
            std::iter::repeat_n(id, n.parse().unwrap())
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Open ground at match scale, calm wind, one motionless target that
/// cannot be knocked out. Records every hit.
fn duel(t: &Arc<Tables>, rail: &[ModuleRef], far: u16, at: (i32, u8), ticks: usize) -> Trace {
    let mut init = MatchInit::duel(7, t);
    init.config = MatchConfig {
        mode: MatchMode::Sandbox,
        hp: 1000,
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (w, h) = (512u16, 288u16);
    init.level = Level::flat(w, h);
    let floor = 200u16;
    let stone = mat(t, "Stone");
    for y in floor..h - 1 {
        for x in 1..w - 1 {
            init.level.cells[usize::from(y) * usize::from(w) + usize::from(x)] = stone;
        }
    }
    init.level.spawns = vec![(80, floor - 1)];
    init.seats.truncate(1);
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0].0 = rail.to_vec();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut ev = vec![];
    for op in [
        SandboxOp::NoCooldowns(true),
        SandboxOp::SpawnDummy {
            x: 80 + far,
            y: floor - 1,
        },
    ] {
        sim.tick(
            TickInput {
                act: Some(Act::Sandbox(op)),
                ..Default::default()
            },
            &mut ev,
        );
    }
    for _ in 0..4 {
        sim.tick(TickInput::default(), &mut ev);
    }
    let from = sim.artificers()[1].pos;
    let mut out = Trace::default();
    for tick in 0..ticks {
        ev.clear();
        sim.tick(
            TickInput {
                aim: degrees(f64::from(at.0)),
                act: (tick == 0).then_some(Act::Cast {
                    slot: 0,
                    power: at.1,
                }),
                ..Default::default()
            },
            &mut ev,
        );
        for e in &ev {
            match e {
                SimEvent::BodySpawned { .. } => out.spawns.push(tick),
                SimEvent::InputRejected { reason, .. } => panic!("{reason:?}"),
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause,
                    ..
                } => {
                    let why = format!("{cause:?}")
                        .split([' ', '{'])
                        .next()
                        .unwrap()
                        .to_owned();
                    if artificer.0 != 0 {
                        out.hits.push((tick, *amount, why.clone()));
                    }
                    *out.damage.entry((artificer.0 == 0, why)).default_or() += u32::from(*amount);
                }
                _ => {}
            }
        }
        if let Some(d) = sim.artificers().get(1) {
            out.dummy_move = out
                .dummy_move
                .max((d.pos.x - from.x).abs().max((d.pos.y - from.y).abs()));
        }
    }
    out
}

/// One representative material per emitter keeps a player-sized matrix.
const EMITTERS: [&str; 5] = ["ball", "line", "gas", "liquid:Water", "brush:Stone"];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (t, presets) = harness::play::content().expect("shipped content");
    let mut cat = Catalog::stub();
    cat.tables = t.clone();
    cat.presets = presets;
    let lab = Lab {
        t: t.clone(),
        cat: Arc::new(cat),
    };
    let stages = [Stage::new(false), Stage::new(true)];
    let idle = stages.map(|s| run(&t, &[], s));
    let only = args.get(1).cloned().unwrap_or_default();
    let picked = |e: &&str| e.starts_with(only.as_str());
    let emit = |v: Value| println!("{v}");
    match args.first().map(String::as_str) {
        Some("cast") => {
            let mut stage = Stage::new(args[1] == "wall");
            if args[2] != "-" {
                stage.launch = Some((args[2].parse().unwrap(), args[3].parse().unwrap()));
            }
            let rail = lab.recipe(&args[4..].join(" "));
            let a = run(&t, &rail, stage);
            emit(
                json!({"recipe":lab.text(&rail),"state":lab.state(&rail),"words":lab.words(&rail,0),
                "did":summary(&t,&a,&idle[usize::from(stage.slab)])}),
            );
        }
        Some("book") => {
            // One Workshop import code per seven recipe lines, for browser captures.
            let lines: Vec<_> = std::io::stdin().lines().map_while(Result::ok).collect();
            for recipes in lines.chunks(7) {
                let mut book = t.default_spellbook.clone();
                book.name = "Spell QA".into();
                *book.spell_names = Default::default();
                let slots = book.spells.iter_mut().chain(&mut book.ultimates);
                for (i, slot) in slots.enumerate() {
                    slot.0 = lab.recipe(&expand(recipes.get(i).map_or("ball", String::as_str)));
                }
                println!("{}", content::share::spellbook_code(&book));
            }
        }
        Some("batch") => {
            for line in std::io::stdin().lines().map_while(Result::ok) {
                let part: Vec<_> = line.split('|').map(str::trim).collect();
                let [place, deg, power, dummy, text] = part[..] else {
                    continue;
                };
                let slab = place == "wall";
                let mut stage = Stage::new(slab);
                if deg != "-" {
                    stage.launch = Some((deg.parse().unwrap(), power.parse().unwrap()));
                }
                if dummy != "-" {
                    stage.dummy = dummy.parse().unwrap();
                }
                let rail = lab.recipe(&expand(text));
                let a = run(&t, &rail, stage);
                emit(
                    json!({"recipe":text,"stage":place,"at":[deg,power,dummy],"state":lab.state(&rail),
                    "did":summary(&t,&a,&run(&t,&[],stage))}),
                );
            }
        }
        Some("noise") => {
            // The same recipe under another seed. Anything a card changes
            // below this level is indistinguishable from ordinary variation.
            for e in EMITTERS {
                for extra in ["", " element:Fire", " element:Acid", " explosive"] {
                    let rail = lab.recipe(&format!("{e}{extra}"));
                    for s in stages {
                        let other = Stage { seed: 99, ..s };
                        let d = compare(&run(&t, &rail, s), &run(&t, &rail, other));
                        emit(json!({"recipe":lab.text(&rail),"stage":s.name(),"noise":d}));
                    }
                }
            }
        }
        Some("singles") => {
            let extras = lab.bindings(|k| !matches!(k, ModuleKind::Delivery(_)));
            let ball = lab.recipe("ball")[0];
            for e in EMITTERS.into_iter().filter(|e| picked(e)) {
                let root = lab.recipe(e);
                let base = stages.map(|s| run(&t, &root, s));
                for (s, b) in stages.iter().zip(&base) {
                    emit(
                        json!({"emitter":e,"card":"","stage":s.name(),"state":lab.state(&root),
                        "words":lab.words(&root,0),"did":summary(&t,b,&idle[usize::from(s.slab)]),
                        "vs":compare(b,&idle[usize::from(s.slab)])}),
                    );
                }
                for &x in &extras {
                    let mut rail = root.clone();
                    rail.push(x);
                    let mut plain = base.iter().collect::<Vec<_>>();
                    let joined;
                    // A trigger needs something to release. Compare it with
                    // both emissions leaving together.
                    if matches!(
                        t.modules[usize::from(x.module)].kind,
                        ModuleKind::Trigger(_)
                    ) {
                        rail.push(ball);
                        let both = [root[0], ball];
                        joined = stages.map(|s| run(&t, &both, s));
                        plain = joined.iter().collect();
                    }
                    let words = lab.words(&rail, 1);
                    for (i, s) in stages.iter().enumerate() {
                        let a = run(&t, &rail, *s);
                        emit(
                            json!({"emitter":e,"card":lab.token(x),"stage":s.name(),"state":lab.state(&rail),
                            "words":words,"did":summary(&t,&a,&idle[i]),"vs":compare(&a,plain[i])}),
                        );
                    }
                }
            }
        }
        Some("pairs") => {
            let picks = [
                "element:Fire",
                "element:Water",
                "element:Acid",
                "element:Ice",
                "element:Electricity",
                "element:Oil",
                "element:Slime",
                "element:Gunpowder",
                "dig",
                "create_terrain:Ice",
                "transmute:Sand",
                "shatter",
                "explosive",
                "trail",
                "bounce",
                "black_hole",
                "repulsion",
                "volcano",
                "sticky",
                "straight",
                "lob",
                "weightless",
                "homing_drift",
                "boomerang",
                "phase_step",
                "split",
                "split_ring",
                "carry",
                "warp",
                "range_up",
                "size_up",
                "power_up",
                "force_up",
                "duration_up",
            ];
            for e in EMITTERS.into_iter().filter(|e| picked(e)) {
                for (si, s) in stages.iter().enumerate() {
                    let one: Vec<_> = picks
                        .iter()
                        .map(|p| run(&t, &lab.recipe(&format!("{e} {p}")), *s))
                        .collect();
                    for i in 0..picks.len() {
                        for j in 0..picks.len() {
                            if i == j {
                                continue;
                            }
                            let rail = lab.recipe(&format!("{e} {} {}", picks[i], picks[j]));
                            let on = sim::rune_activity(&t, &rail);
                            // Order only matters when it changes activity.
                            if j < i {
                                let flip = lab.recipe(&format!("{e} {} {}", picks[j], picks[i]));
                                if sim::fixture::same_cast(&t, &rail, &flip) == Some(true) {
                                    continue;
                                }
                            }
                            let a = run(&t, &rail, *s);
                            emit(
                                json!({"emitter":e,"a":picks[i],"b":picks[j],"stage":s.name(),
                                "on":[on[1],on[2]],"state":lab.state(&rail),"did":summary(&t,&a,&idle[si]),
                                "without_a":compare(&a,&one[j]),"without_b":compare(&a,&one[i])}),
                            );
                        }
                    }
                }
            }
        }
        Some("chains") => {
            let triggers = lab.bindings(|k| matches!(k, ModuleKind::Trigger(_)));
            for first in [
                "ball",
                "ball bounce",
                "ball straight",
                "line",
                "gas",
                "liquid:Water",
                "brush:Stone",
                "line black_hole",
            ]
            .into_iter()
            .filter(|e| picked(e))
            {
                for &tr in &triggers {
                    for next in [
                        "ball",
                        "line",
                        "gas element:Fire",
                        "liquid:Water",
                        "brush:Ice",
                        "ball explosive",
                    ] {
                        let rail = lab.recipe(&format!("{first} {} {next}", lab.token(tr)));
                        let both = lab.recipe(&format!("{first} {next}"));
                        let alone = lab.recipe(first);
                        let tile = first.split(' ').count() as u16;
                        for (i, s) in stages.iter().enumerate() {
                            let a = run(&t, &rail, *s);
                            emit(
                                json!({"first":first,"trigger":lab.token(tr),"next":next,"stage":s.name(),
                                "state":lab.state(&rail),"words":lab.words(&rail,tile),"did":summary(&t,&a,&idle[i]),
                                "vs_alone":compare(&a,&run(&t,&alone,*s)),"vs_together":compare(&a,&run(&t,&both,*s))}),
                            );
                        }
                    }
                }
            }
        }
        Some("starters") => {
            for (book, names) in content::starter::books(&t).unwrap() {
                for (spell, name) in book.spells.iter().chain(&book.ultimates).zip(names) {
                    for (i, s) in stages.iter().enumerate() {
                        let a = run(&t, &spell.0, *s);
                        emit(
                            json!({"book":book.name,"name":name,"recipe":lab.text(&spell.0),"stage":s.name(),
                            "state":lab.state(&spell.0),"did":summary(&t,&a,&idle[i])}),
                        );
                    }
                }
            }
        }
        Some("lessons") => {
            let mut m = UiModel::new(lab.cat.clone(), 7);
            for id in [
                ids::STATION_HUB_CRAFTING.id(),
                ids::BTN_CRAFT_ADD_BOOK.id(),
                ids::BTN_CRAFT_CLEAR_SPELL.id(),
                ids::BTN_CRAFT_COMBOS.id(),
            ] {
                m.update(UiAction::Click(id));
            }
            for _ in 0..m.options(&ids::SELECT_COMBO_LESSON.id()).len() {
                let c = m.combo().unwrap().clone();
                let spells = m.comparison_spells().unwrap().clone();
                let snap = m.view();
                // Mirrors `Comparison::for_model`: terrain lessons get the slab.
                let has = |id: &str| c.recipes.iter().flatten().any(|r| !r.idle && r.id == id);
                let slab = has("dig")
                    || has("transmute")
                    || has("shatter")
                    || has("line") && !has("carry") && !has("warp");
                let stage = Stage {
                    slab,
                    dummy: if slab || has("force_up") && has("power_up") {
                        68
                    } else {
                        118
                    },
                    launch: Some((i32::from(c.launch.0), c.launch.1)),
                    ..Stage::new(slab)
                };
                let pair = [run(&t, &spells[0].0, stage), run(&t, &spells[1].0, stage)];
                let side = |i: usize| {
                    let b = [ids::BTN_COMBO_A, ids::BTN_COMBO_B][i].id();
                    json!({"recipe":lab.text(&spells[i].0),"state":lab.state(&spells[i].0),
                        "claim":snap.nodes[&b].label,"did":summary(&t,&pair[i],&idle[usize::from(slab)])})
                };
                emit(
                    json!({"title":c.title,"rule":c.rule,"launch":c.launch,"slab":slab,"a":side(0),"b":side(1),
                    "differs":compare(&pair[1],&pair[0])}),
                );
                m.update(UiAction::Click(ids::BTN_COMBO_NEXT.id()));
            }
        }
        Some("value") => {
            let far: u16 = args[1].parse().unwrap();
            for text in VALUE {
                let rail = lab.recipe(&expand(text));
                let ball = matches!(delivery(&t, &rail), Some(DeliveryKind::Lob));
                let mut best: Option<(u32, i32, u8, Trace)> = None;
                let mut landed = vec![];
                for deg in (-8..=if ball { 64 } else { 16 }).step_by(4) {
                    for power in if ball {
                        vec![55, 70, 85, 100]
                    } else {
                        vec![100]
                    } {
                        let a = duel(&t, &rail, far, (deg, power), 300);
                        let n = total(&a, false);
                        landed.push(a.hits.len());
                        if best.as_ref().is_none_or(|b| n > b.0) {
                            best = Some((n, deg, power, a));
                        }
                    }
                }
                let (_, deg, power, _) = best.unwrap();
                let a = duel(&t, &rail, far, (deg, power), 900);
                let by = |end: usize| {
                    a.hits
                        .iter()
                        .filter(|h| h.0 < end)
                        .map(|h| u32::from(h.1))
                        .sum::<u32>()
                };
                let count = |k: &str| a.hits.iter().filter(|h| h.2 == k).count();
                emit(
                    json!({"recipe":text,"pts":sim::spell_points(&t,&rail),"wait":sim::spell_cooldown_ticks(&t,&rail)/60,
                    "distance":far,"aim":[deg,power],"hits":count("Hit"),"blasts":count("Blast"),
                    "dmg_1s":by(60),"dmg_5s":by(300),"dmg_15s":by(900),"self":total(&a,true),
                    "moved":a.dummy_move,"rays":a.spawns.iter().filter(|t|**t==0).count(),
                    "aims_that_hit":landed.iter().filter(|n|**n>0).count(),"aims":landed.len()}),
                );
            }
        }
        Some("wall") => {
            for text in [
                "liquid:Water",
                "liquid:Water range_up*4",
                "liquid:Lava",
                "liquid:Water dig",
                "liquid:Water shatter",
                "liquid:Water transmute:Ice",
                "liquid:Water transmute:Sand",
                "liquid:Water transmute:Lava",
                "gas",
                "gas dig",
                "gas transmute:Ice",
                "gas shatter",
                "line element:Water",
                "brush:Water",
                "ball element:Water",
            ] {
                let rail = lab.recipe(&expand(text));
                for gap in [6u16, 12, 16, 20, 24, 30, 40, 60, 80] {
                    let stage = Stage {
                        wall_x: CASTER_X + 4 + gap,
                        dummy: 150,
                        ..Stage::new(true)
                    };
                    let control = run(&t, &[], stage);
                    let a = run(&t, &rail, stage);
                    emit(
                        json!({"recipe":text,"gap":gap,"did":summary(&t,&a,&control),"vs":compare(&a,&control)}),
                    );
                }
            }
        }
        Some("palette") => {
            // The price and words on each palette card before it is added,
            // with each emitter on the rail and with an empty rail.
            for e in ["", "ball", "line", "gas", "liquid", "brush"] {
                let mut m = UiModel::new(lab.cat.clone(), 7);
                for id in [
                    ids::STATION_HUB_CRAFTING.id(),
                    ids::BTN_CRAFT_ADD_BOOK.id(),
                    ids::BTN_CRAFT_CLEAR_SPELL.id(),
                ] {
                    m.update(UiAction::Click(id));
                }
                if !e.is_empty() {
                    m.update(UiAction::Click(ids::CARD_CRAFT_RUNE.named(e).unwrap()));
                }
                let snap = m.view();
                for (id, n) in &snap.nodes {
                    if let Some(card) = id.as_str().strip_prefix("card.craft.rune.") {
                        emit(
                            json!({"emitter":e,"card":card,"label":n.label,"value":n.value,"enabled":n.enabled,
                            "summary":n.tooltip.as_ref().map(|t|t.summary.clone()),
                            "chips":n.tooltip.as_ref().map(|t|t.chips.clone())}),
                        );
                    }
                }
            }
        }
        _ => panic!("pick a mode"),
    }
}
