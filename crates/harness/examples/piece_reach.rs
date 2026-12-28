//! What brings down the hanging pieces: which ready-made spells, in how many casts, from places where a
//! player can stand? And what do fire, acid and lava do on their own?
//! `cargo nextest run -p harness --example piece_reach --success-output final`
//!
//! A player stands at up to five places the game itself offers after a knockout, 30 to 300 px from the
//! piece, and casts the same spell up to four times on the same world, at each support in turn: at its
//! middle or where it joins the piece, straight or in an arc, at two powers. A brush is also drawn across.
//! Only a fall counts: the piece's own `SupportLost`. Chips, spills and crumbling do not.
use sim::{Act, ArtificerId, MatId, MatchMode, SandboxOp, Sim, SimEvent, Stroke, TickInput};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

const CASTS: usize = 4;
const ACID: MatId = MatId(17);
const LAVA: MatId = MatId(18);
const FIRE: MatId = MatId(26);

/// Every map with hanging pieces, and its declaration.
const SOURCES: &[(&str, &str)] = include!("../../../content/levels/pieces.rs");
/// Time for one piece in the quick look.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(600);

/// `piece_reach MAP` for everything about one map, `piece_reach first PART PARTS` for the first spell
/// that brings down each piece, likely ones first. `piece_reach books PART PARTS` goes on until a second
/// book has done it too.
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args[0] == "first" || args[0] == "books" {
        let want = if args[0] == "first" { 1 } else { 2 };
        first(want, args[1].parse().unwrap(), args[2].parse().unwrap());
    } else {
        look(&args[0]);
    }
}

/// Where to aim at one support: its middle, and its end at the piece.
struct Support {
    middle: (i32, i32),
    joint: (i32, i32),
    upright: bool,
    x: (i32, i32),
}

struct Piece {
    name: String,
    supports: Vec<Support>,
    held_by: String,
    /// The cells of the support strips, and of the piece itself.
    strips: BTreeSet<(i32, i32)>,
    body: BTreeSet<(i32, i32)>,
}

/// The pieces of a map. The maps are symmetric, so the left side can stand for both.
fn pieces(id: &str, width: i32) -> Vec<Piece> {
    let source = SOURCES.iter().find(|(name, _)| *name == id).unwrap().1;
    let file: serde_json::Value = serde_json::from_str(source).unwrap();
    let strip = |v: &serde_json::Value| {
        let at = |i: usize| v["at"][i].as_i64().unwrap() as i32;
        let rows: Vec<String> = (v["rows"].as_array().unwrap().iter())
            .map(|r| r.as_str().unwrap().to_owned())
            .collect();
        let size = (
            rows.iter().map(String::len).max().unwrap() as i32,
            rows.len() as i32,
        );
        let cells: Vec<_> = (rows.iter().enumerate())
            .flat_map(|(y, r)| {
                let (x0, y) = (at(0), at(1) + y as i32);
                let solid = r.char_indices().filter(|(_, g)| *g != '.');
                solid
                    .map(move |(x, _)| (x0 + x as i32, y))
                    .collect::<Vec<_>>()
            })
            .collect();
        ((at(0), at(1)), size, rows.concat(), cells)
    };
    (file["pieces"].as_array().unwrap().iter())
        .filter_map(|p| {
            let (at, _, _, body) = strip(&p["mask"]);
            if at.0 > width / 2 {
                return None;
            }
            let mut held_by = BTreeSet::new();
            let mut strips = BTreeSet::new();
            let supports = (p["supports"].as_array().unwrap().iter())
                .map(|s| {
                    let (a, z, glyphs, cells) = strip(s);
                    strips.extend(cells);
                    held_by.extend(glyphs.chars().filter(|g| *g != '.'));
                    let middle = (a.0 + z.0 / 2, a.1 + z.1 / 2);
                    let (joint, upright) = match s["anchor"].as_str() {
                        Some("top") => ((middle.0, a.1 + z.1 - 1), true),
                        Some("bottom") => ((middle.0, a.1), true),
                        Some("left") => ((a.0 + z.0 - 1, middle.1), false),
                        _ => ((a.0, middle.1), false),
                    };
                    Support {
                        middle,
                        joint,
                        upright,
                        x: (a.0, a.0 + z.0),
                    }
                })
                .collect();
            Some(Piece {
                name: p["name"].as_str().unwrap().into(),
                supports,
                held_by: held_by.into_iter().collect(),
                strips,
                body: body.into_iter().collect(),
            })
        })
        .collect()
}

impl Piece {
    /// Has just this piece lost its hold, and where: at a support, or because its body broke loose?
    /// Boxes overlap in the Foundry, so only its own cells count.
    fn fell(&self, events: &[SimEvent]) -> Option<&'static str> {
        events.iter().find_map(|e| {
            let SimEvent::SupportLost { at, .. } = e else {
                return None;
            };
            let at = (at.x, at.y);
            if self.strips.contains(&at) {
                Some("support")
            } else {
                self.body.contains(&at).then_some("body")
            }
        })
    }
}

/// Ticks on, and says how the piece came loose meanwhile.
fn run(
    s: &mut Sim,
    first: Option<Act>,
    aim: u16,
    ticks: usize,
    piece: &Piece,
) -> Option<&'static str> {
    let mut act = first;
    for _ in 0..ticks {
        let mut events = vec![];
        let frame = TickInput {
            aim,
            act: act.take(),
            ..Default::default()
        };
        s.tick(frame, &mut events);
        let fell = piece.fell(&events);
        if fell.is_some() {
            return fell;
        }
    }
    None
}

/// A map with one player who has this book and no cooldowns, standing at `place`.
struct Stage {
    tables: Arc<sim::Tables>,
    map: content::LevelData,
}

impl Stage {
    fn new(id: &str) -> Stage {
        let levels = content::builtin::levels().unwrap();
        Stage {
            tables: harness::play::content().unwrap().0,
            map: levels.into_iter().find(|(name, _)| *name == id).unwrap().1,
        }
    }

    fn world(&self, book: &sim::Spellbook, place: Option<(u16, u16)>) -> Option<Sim> {
        let seats = [0, 1].map(|i| content::LocalSeat {
            team: sim::TeamId(i),
            spellbook: book.clone(),
            skin: None,
        });
        let cfg = sim::MatchConfig::duel();
        let (start, blobs) = content::local_start(4, cfg, &self.map, &seats).unwrap();
        let mut init = content::resolve(&start, &blobs, &self.tables).unwrap();
        init.config.mode = MatchMode::Sandbox;
        init.seats.truncate(1);
        if let Some(place) = place {
            init.level.spawns.fill(place);
        }
        let mut s = Sim::new(Arc::clone(&self.tables), &init).ok()?;
        let frame = TickInput {
            act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
            ..Default::default()
        };
        s.tick(frame, &mut vec![]);
        Some(s)
    }
}

/// Up to `most` places the game offers after a knockout, the nearest first, 30 to 300 px from the piece.
fn places(empty: &Sim, piece: &Piece, most: usize) -> Vec<(u16, u16)> {
    let (w, h) = empty.size();
    let hold = piece.supports[0].middle;
    let far = |p: &(u16, u16)| {
        f64::from(i32::from(p.0) - hold.0).hypot(f64::from(i32::from(p.1) - 7 - hold.1))
    };
    let mut near = vec![];
    for y in (8..h).step_by(16) {
        for x in (8..w).step_by(16) {
            if let Some(p) = empty.respawn_snap(ArtificerId(0), x, y)
                && (30. ..300.).contains(&far(&p))
                && !(-4..4).any(|i| {
                    // Not on the piece itself, nor on its rope.
                    let under = (i32::from(p.0) + i, i32::from(p.1) + 1);
                    piece.body.contains(&under) || piece.strips.contains(&under)
                })
            {
                near.push(p);
            }
        }
    }
    near.sort_by(|a, b| far(a).total_cmp(&far(b)));
    let mut out: Vec<(u16, u16)> = vec![];
    for p in near {
        let apart = |q: &(u16, u16)| q.0.abs_diff(p.0) + q.1.abs_diff(p.1) >= 48;
        if out.len() < most && out.iter().all(apart) {
            out.push(p);
        }
    }
    out
}

/// At the joint or the middle, how far above the straight line, and the power. No power: a brush stroke.
type Way = (bool, i32, Option<u8>);

fn ways() -> Vec<Way> {
    let mut ways = vec![(false, 0, None), (true, 0, None)];
    for up in [0, 12, 30] {
        for joint in [false, true] {
            ways.extend([100, 60].map(|power| (joint, up, Some(power))));
        }
    }
    ways
}

/// The same spell the same way, at each support in turn. The number of casts, and what gave way.
fn attempt(
    world: &Sim,
    piece: &Piece,
    slot: u8,
    way: Way,
    most: usize,
) -> Option<(usize, &'static str)> {
    let (joint, up, power) = way;
    let mut sim = world.clone();
    for n in 1..=most {
        let s = &piece.supports[(n - 1) % piece.supports.len()];
        let (x, y) = if joint { s.joint } else { s.middle };
        let me = sim.artificers()[0];
        if !me.alive {
            return None;
        }
        let (dx, dy) = (f64::from(x - me.pos.x), f64::from(me.pos.y - 7 - y));
        let raise = f64::from(up).to_radians() * if dx < 0. { -1. } else { 1. };
        let turn = (dy.atan2(dx) + raise) / std::f64::consts::TAU * 65536.;
        let aim = turn.rem_euclid(65536.) as u16;
        let act = if let Some(power) = power {
            Act::Cast { slot, power }
        } else {
            let (i, j) = if s.upright { (10, 0) } else { (0, 10) };
            let dot = |x: i32, y: i32| (x.max(0) as u16, y.max(0) as u16);
            let ends = [dot(x - i, y - j), dot(x + i, y + j)];
            Act::CastStroke {
                slot,
                stroke: Stroke::from_slice(&ends).unwrap(),
            }
        };
        if let Some(how) = run(&mut sim, Some(act), aim, 240, piece) {
            return Some((n, how));
        }
    }
    None
}

/// For every piece the first spell found that brings it down. Prints each piece as soon as it's decided.
fn first(want: usize, part: usize, parts: usize) {
    // How likely a recipe is to cut something, from its own words.
    let recipes: serde_json::Value =
        serde_json::from_str(include_str!("../../../content/workshop.json")).unwrap();
    let rank = |b: usize, slot: usize, metal: bool| {
        let text = recipes[b]["spells"][slot][1].as_str().unwrap();
        let has = |word: &str| text.contains(word);
        let acid = has(":Acid") && !has("gas");
        match () {
            () if metal && acid => 0,
            () if has("line") && has("dig") => 1,
            () if has("explosive") || has("shatter") => 2,
            () if acid || has("dig") => 3,
            () if has(":Fire") || has("volcano") => 4,
            () => 5,
        }
    };
    let mut number = 0;
    for (id, _) in SOURCES {
        for piece in pieces(id, i32::MAX) {
            number += 1;
            if number % parts != part {
                continue;
            }
            let stage = Stage::new(id);
            let books = content::starter::books(&stage.tables).unwrap();
            let empty = stage.world(&books[0].0, None).unwrap();
            let places = places(&empty, &piece, 6);
            let metal = !piece.held_by.contains('w');
            let mut spells: Vec<(usize, usize)> = (0..5)
                .flat_map(|b| (0..7).map(move |slot| (b, slot)))
                .collect();
            spells.sort_by_key(|&(b, slot)| rank(b, slot, metal));
            let start = std::time::Instant::now();
            let mut tried = 0;
            let mut found = BTreeMap::new();
            'piece: for &(b, slot) in &spells {
                if found.contains_key(&b) {
                    tried += 1;
                    continue;
                }
                'spell: for place in &places {
                    let Some(world) = stage.world(&books[b].0, Some(*place)) else {
                        continue;
                    };
                    for way in ways() {
                        if start.elapsed() > PATIENCE {
                            break 'piece;
                        }
                        if let Some((n, how)) = attempt(&world, &piece, slot as u8, way, CASTS) {
                            found.insert(b, (slot, n, how, *place, way));
                            if found.len() == want {
                                break 'piece;
                            }
                            break 'spell;
                        }
                    }
                }
                tried += 1;
            }
            let what = format!(
                "REACH {id} | {} | held by {} x{}",
                piece.name,
                piece.held_by,
                piece.supports.len()
            );
            let time = start.elapsed().as_secs();
            for (b, (slot, n, how, place, way)) in &found {
                let (book, names) = &books[*b];
                println!(
                    "{what} | DOWN: {} {}, {n} casts, by its {how}, from {place:?}, way {way:?} | {time} s",
                    book.name, names[*slot]
                );
            }
            if found.len() == want {
                println!("{what} | ENOUGH: {want} books | {time} s");
            } else if tried == spells.len() {
                println!(
                    "{what} | ONLY {} books, no more with any of 35 spells from {} places | {time} s",
                    found.len(),
                    places.len()
                );
            } else {
                println!(
                    "{what} | ONLY {} books YET, {tried} of 35 spells from {} places | {time} s",
                    found.len(),
                    places.len()
                );
            }
        }
    }
}

fn look(id: &str) {
    let stage = Stage::new(id);
    let books = content::starter::books(&stage.tables).unwrap();
    let empty = stage.world(&books[0].0, None).unwrap();
    let w = empty.size().0;
    for piece in pieces(id, i32::from(w)) {
        let places = places(&empty, &piece, 5);
        // The fewest casts for each spell, and from where.
        let mut best = BTreeMap::<(usize, usize), (usize, (u16, u16), &str)>::new();
        for (b, (book, _)) in books.iter().enumerate() {
            for place in &places {
                let Some(world) = stage.world(book, Some(*place)) else {
                    continue;
                };
                for slot in 0..7usize {
                    for way in ways() {
                        let known = best.get(&(b, slot)).map_or(CASTS + 1, |x| x.0);
                        if let Some((n, how)) = attempt(&world, &piece, slot as u8, way, known - 1)
                        {
                            best.insert((b, slot), (n, *place, how));
                        }
                    }
                }
            }
        }
        let with: BTreeSet<_> = best.keys().map(|k| k.0).collect();
        println!(
            "REACH {id} | {} | held by {} x{} | {} places | {} of 5 books, {} of 35 spells",
            piece.name,
            piece.held_by,
            piece.supports.len(),
            places.len(),
            with.len(),
            best.len()
        );
        for ((b, slot), (n, place, how)) in &best {
            let (book, names) = &books[*b];
            println!(
                "REACH {id} | {} | . {} {}: {n} casts, by its {how}, from {place:?}",
                piece.name, book.name, names[*slot]
            );
        }
        // On its own: around the middle of every support, for a minute.
        for (name, mat) in [("fire", FIRE), ("acid", ACID), ("lava", LAVA)] {
            let mut sim = empty.clone();
            for s in &piece.supports {
                for y in s.middle.1 - 4..=s.middle.1 + 4 {
                    for x in s.x.0 - 5..s.x.1 + 5 {
                        let cell = usize::try_from(y * i32::from(w) + x).ok();
                        let air =
                            |i: usize| sim.cells().get(i).is_some_and(|c| c.mat == MatId::AIR);
                        if cell.is_some_and(air) {
                            sim.paint_cell(x as u16, y as u16, mat);
                        }
                    }
                }
            }
            let after = (1..=60).find(|_| run(&mut sim, None, 0, 60, &piece).is_some());
            let says = after.map_or("still hangs after a minute".into(), |s| {
                format!("falls within {s} s")
            });
            println!("REACH {id} | {} | {name} alone: {says}", piece.name);
        }
    }
}

macro_rules! maps {
    ($($name:ident),*) => { $(#[test] fn $name() { look(stringify!($name)); })* };
}
maps!(
    gallows_bridges,
    drowned_apothecary,
    frozen_reliquary,
    powder_mill,
    crystal_conduit,
    alchemists_cistern,
    volcanic_forge,
    acid_catacombs,
    skyforge_aqueducts,
    obsidian_spire,
    belltower_foundry,
    sunken_orchard
);
