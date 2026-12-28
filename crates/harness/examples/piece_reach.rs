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

fn main() {
    look(&std::env::args().nth(1).expect("the id of a map"));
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
    at: (i32, i32),
    size: (i32, i32),
    supports: Vec<Support>,
    held_by: String,
}

fn pieces(id: &str, width: i32) -> Vec<Piece> {
    let path = format!(
        "{}/../../content/levels/{id}.pieces.json",
        env!("CARGO_MANIFEST_DIR")
    );
    let file: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let strip = |v: &serde_json::Value| {
        let at = |i: usize| v["at"][i].as_i64().unwrap() as i32;
        let rows: Vec<String> = (v["rows"].as_array().unwrap().iter())
            .map(|r| r.as_str().unwrap().to_owned())
            .collect();
        let size = (
            rows.iter().map(String::len).max().unwrap() as i32,
            rows.len() as i32,
        );
        ((at(0), at(1)), size, rows.concat())
    };
    (file["pieces"].as_array().unwrap().iter())
        .filter_map(|p| {
            let (at, size, _) = strip(&p["mask"]);
            // The maps are symmetric. The left side stands for both.
            if at.0 > width / 2 {
                return None;
            }
            let mut held_by = BTreeSet::new();
            let supports = (p["supports"].as_array().unwrap().iter())
                .map(|s| {
                    let (a, z, glyphs) = strip(s);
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
                at,
                size,
                supports,
                held_by: held_by.into_iter().collect(),
            })
        })
        .collect()
}

impl Piece {
    /// Is this the piece that has just lost its hold?
    fn fell(&self, events: &[SimEvent]) -> bool {
        events.iter().any(|e| {
            let SimEvent::SupportLost { at, .. } = e else {
                return false;
            };
            let near = |x: i32, y: i32, w: i32, h: i32| {
                (x - 6..=x + w + 6).contains(&at.x) && (y - 6..=y + h + 6).contains(&at.y)
            };
            near(self.at.0, self.at.1, self.size.0, self.size.1)
                || (self.supports.iter()).any(|s| near(s.middle.0 - 4, s.middle.1 - 24, 8, 48))
        })
    }
}

/// Ticks on, and says whether the piece came loose meanwhile.
fn run(s: &mut Sim, first: Option<Act>, aim: u16, ticks: usize, piece: &Piece) -> bool {
    let mut act = first;
    for _ in 0..ticks {
        let mut events = vec![];
        let frame = TickInput {
            aim,
            act: act.take(),
            ..Default::default()
        };
        s.tick(frame, &mut events);
        if piece.fell(&events) {
            return true;
        }
    }
    false
}

fn look(id: &str) {
    let (tables, _) = harness::play::content().unwrap();
    let books = content::starter::books(&tables).unwrap();
    let levels = content::builtin::levels().unwrap();
    let map = &levels.iter().find(|(name, _)| *name == id).unwrap().1;
    let world = |book: &sim::Spellbook, place: Option<(u16, u16)>| -> Option<Sim> {
        let seats = [0, 1].map(|i| content::LocalSeat {
            team: sim::TeamId(i),
            spellbook: book.clone(),
            skin: None,
        });
        let cfg = sim::MatchConfig::duel();
        let (start, blobs) = content::local_start(4, cfg, map, &seats).unwrap();
        let mut init = content::resolve(&start, &blobs, &tables).unwrap();
        init.config.mode = MatchMode::Sandbox;
        init.seats.truncate(1);
        if let Some(place) = place {
            init.level.spawns.fill(place);
        }
        let mut s = Sim::new(Arc::clone(&tables), &init).ok()?;
        let frame = TickInput {
            act: Some(Act::Sandbox(SandboxOp::NoCooldowns(true))),
            ..Default::default()
        };
        s.tick(frame, &mut vec![]);
        Some(s)
    };
    let empty = world(&books[0].0, None).unwrap();
    let (w, h) = empty.size();
    // Everywhere the game would let somebody drop in.
    let mut stand = vec![];
    for y in (8..h).step_by(16) {
        for x in (8..w).step_by(16) {
            if let Some(p) = empty.respawn_snap(ArtificerId(0), x, y)
                && !stand.contains(&p)
            {
                stand.push(p);
            }
        }
    }
    for piece in pieces(id, i32::from(w)) {
        let hold = piece.supports[0].middle;
        let far = |p: &(u16, u16)| {
            f64::from(i32::from(p.0) - hold.0).hypot(f64::from(i32::from(p.1) - 7 - hold.1))
        };
        let mut near: Vec<_> = (stand.iter().copied())
            .filter(|p| (30. ..300.).contains(&far(p)))
            .collect();
        near.sort_by(|a, b| far(a).total_cmp(&far(b)));
        let mut places: Vec<(u16, u16)> = vec![];
        for p in near {
            let apart = |q: &(u16, u16)| q.0.abs_diff(p.0) + q.1.abs_diff(p.1) >= 48;
            if places.len() < 5 && places.iter().all(apart) {
                places.push(p);
            }
        }
        // The fewest casts for each spell, and from where.
        let mut best = BTreeMap::<(usize, usize), (usize, (u16, u16))>::new();
        let mut stood = BTreeSet::new();
        for (b, (book, _)) in books.iter().enumerate() {
            for place in &places {
                let Some(world) = world(book, Some(*place)) else {
                    continue;
                };
                let me = world.artificers()[0].pos;
                stood.insert((me.x, me.y));
                // The joint or the middle, how far above the straight line, and the power. No power: a stroke.
                let mut ways = vec![(false, 0, None), (true, 0, None)];
                for joint in [false, true] {
                    for up in [0, 12, 30] {
                        ways.extend([100, 60].map(|power| (joint, up, Some(power))));
                    }
                }
                for slot in 0..7usize {
                    for (joint, up, power) in &ways {
                        let known = best.get(&(b, slot)).map_or(CASTS + 1, |x| x.0);
                        let mut sim = world.clone();
                        for n in 1..=CASTS.min(known - 1) {
                            let s = &piece.supports[(n - 1) % piece.supports.len()];
                            let (x, y) = if *joint { s.joint } else { s.middle };
                            let me = sim.artificers()[0];
                            if !me.alive {
                                break;
                            }
                            let (dx, dy) = (f64::from(x - me.pos.x), f64::from(me.pos.y - 7 - y));
                            let raise =
                                f64::from(*up).to_radians() * if dx < 0. { -1. } else { 1. };
                            let turn = (dy.atan2(dx) + raise) / std::f64::consts::TAU * 65536.;
                            let aim = turn.rem_euclid(65536.) as u16;
                            let act = if let Some(power) = power {
                                Act::Cast {
                                    slot: slot as u8,
                                    power: *power,
                                }
                            } else {
                                let (i, j) = if s.upright { (10, 0) } else { (0, 10) };
                                let dot = |x: i32, y: i32| (x.max(0) as u16, y.max(0) as u16);
                                let ends = [dot(x - i, y - j), dot(x + i, y + j)];
                                Act::CastStroke {
                                    slot: slot as u8,
                                    stroke: Stroke::from_slice(&ends).unwrap(),
                                }
                            };
                            if run(&mut sim, Some(act), aim, 240, &piece) {
                                best.insert((b, slot), (n, *place));
                                break;
                            }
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
            stood.len(),
            with.len(),
            best.len()
        );
        for ((b, slot), (n, place)) in &best {
            let (book, names) = &books[*b];
            println!(
                "REACH {id} | {} | . {} {}: {n} from {place:?}",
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
                        let air = |i| sim.cells().get(i).is_some_and(|c| c.mat == MatId::AIR);
                        if cell.is_some_and(air) {
                            sim.paint_cell(x as u16, y as u16, mat);
                        }
                    }
                }
            }
            let after = (1..=60).find(|_| run(&mut sim, None, 0, 60, &piece));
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
