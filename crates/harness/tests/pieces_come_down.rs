//! Every hanging piece of every map can be brought down with real spells: with at least two of the five
//! ready-made books, in at most four casts of one spell, by a player with their feet on the ground.
//! Otherwise a rope that looks as if it could be cut is a promise that the game breaks.
//!
//! "Down" means that the piece loses its hold and then really sinks. It must not do so without a cast.
//! Gravity is the map's own. There is no wind, there are no cooldowns, and nobody shoots back.
//!
//! Two limits: without a cast a piece is watched for 960 ticks, a little less than four casts can take.
//! And while it falls, it is known by its columns only, so two pieces that overlap sideways could be
//! taken for each other.
//!
//! The search knows no answers, only which spells to try first. So a new map or a changed recipe needs
//! no new numbers here: the test looks until it finds two books, or has tried all 35 spells.
use sim::{
    Act, ArtificerId, MatchMode, Phase, SandboxOp, Sim, SimEvent, Spellbook, Stroke, TickInput,
};
use std::collections::BTreeSet;
use std::sync::Arc;

/// Casts of one spell, and books that must manage it.
const CASTS: usize = 4;
const BOOKS: usize = 2;
/// Four seconds for a shot to land and work before the next.
const WAIT: usize = 240;
/// Pixels a piece must sink. One that sticks at once has not come down.
const FALL: u16 = 8;
/// Good at cutting, so tried before the rest. An order only: every other spell follows.
const LIKELY: [&str; 7] = [
    "Fire Drill",
    "Wire Cutter",
    "Geyser",
    "Firebomb",
    "Acid Drop",
    "Drill Bit",
    "Fuse Garden",
];

/// Every map with hanging pieces, and its declaration.
const SOURCES: &[(&str, &str)] = include!("../../../content/levels/pieces.rs");

type Cells = BTreeSet<(i32, i32)>;

/// Where to aim at one support: its middle, and its end at the piece.
struct Support {
    middle: (i32, i32),
    joint: (i32, i32),
    upright: bool,
}

struct Piece {
    name: String,
    supports: Vec<Support>,
    /// Its columns.
    span: std::ops::Range<i32>,
    /// Its own cells and those that hold it.
    cells: Cells,
}

/// Corner, size and filled cells of a mask in the declaration.
fn mask(v: &serde_json::Value) -> ((i32, i32), (i32, i32), Cells) {
    let at = [0, 1].map(|i| v["at"][i].as_i64().unwrap() as i32);
    let rows: Vec<&str> = (v["rows"].as_array().unwrap().iter())
        .map(|r| r.as_str().unwrap())
        .collect();
    let mut cells = Cells::new();
    for (y, row) in (at[1]..).zip(&rows) {
        let filled = (at[0]..)
            .zip(row.chars())
            .filter(|(_, glyph)| *glyph != '.');
        cells.extend(filled.map(|(x, _)| (x, y)));
    }
    let wide = rows.iter().map(|r| r.len()).max().unwrap();
    ((at[0], at[1]), (wide as i32, rows.len() as i32), cells)
}

fn pieces(source: &str) -> Vec<Piece> {
    let file: serde_json::Value = serde_json::from_str(source).unwrap();
    let piece = |p: &serde_json::Value| {
        let ((left, _), (wide, _), mut cells) = mask(&p["mask"]);
        let mut supports = vec![];
        for s in p["supports"].as_array().unwrap() {
            let ((x, y), (w, h), strip) = mask(s);
            cells.extend(strip);
            let middle = (x + w / 2, y + h / 2);
            let (joint, upright) = match s["anchor"].as_str() {
                Some("top") => ((middle.0, y + h - 1), true),
                Some("bottom") => ((middle.0, y), true),
                Some("left") => ((x + w - 1, middle.1), false),
                _ => ((x, middle.1), false),
            };
            supports.push(Support {
                middle,
                joint,
                upright,
            });
        }
        Piece {
            name: p["name"].as_str().unwrap().into(),
            supports,
            span: left..left + wide,
            cells,
        }
    };
    (file["pieces"].as_array().unwrap().iter())
        .map(piece)
        .collect()
}

impl Piece {
    fn loses_its_hold(&self, events: &[SimEvent]) -> bool {
        events.iter().any(
            |e| matches!(e, SimEvent::SupportLost { at, .. } if self.cells.contains(&(at.x, at.y))),
        )
    }

    /// The lowest row of this piece while it falls.
    fn bottom(&self, sim: &Sim) -> Option<u16> {
        sim.falling_pieces()
            .filter(|&(left, right, _)| {
                self.span.contains(&i32::from(left)) && self.span.contains(&i32::from(right))
            })
            .map(|(_, _, y)| y)
            .max()
    }
}

/// One player with this book and no cooldowns, at `place` or where the map starts them.
fn world(
    tables: &Arc<sim::Tables>,
    map: &content::LevelData,
    book: &Spellbook,
    place: Option<(u16, u16)>,
) -> Option<Sim> {
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: sim::TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let mut config = sim::MatchConfig::duel();
    config.gravity = map.meta.gravity().unwrap();
    let (start, blobs) = content::local_start(4, config, map, &seats).unwrap();
    let mut init = content::resolve(&start, &blobs, tables).unwrap();
    init.config.mode = MatchMode::Sandbox;
    init.seats.truncate(1);
    if let Some(place) = place {
        init.level.spawns.fill(place);
    }
    let mut sim = Sim::new(Arc::clone(tables), &init).ok()?;
    let act = Some(Act::Sandbox(SandboxOp::NoCooldowns(true)));
    let frame = TickInput {
        act,
        ..Default::default()
    };
    sim.tick(frame, &mut vec![]);
    Some(sim)
}

/// The same after the player has come to rest at `place`, unhurt and on their feet.
fn standing(
    tables: &Arc<sim::Tables>,
    map: &content::LevelData,
    book: &Spellbook,
    place: (u16, u16),
) -> Option<Sim> {
    let mut sim = world(tables, map, book, Some(place))?;
    let mut still = 0;
    for _ in 0..120 {
        let before = sim.artificers()[0].pos;
        sim.tick(TickInput::default(), &mut vec![]);
        let me = sim.artificers()[0];
        if !me.alive || me.hp < me.max_hp {
            return None;
        }
        still = if me.grounded && me.pos == before {
            still + 1
        } else {
            0
        };
        if still == 20 {
            return (me.pos.x.abs_diff(i32::from(place.0)) <= 8).then_some(sim);
        }
    }
    None
}

/// Up to six places to stand, 30 to 300 px from the piece, the nearest first: the ground right below
/// where the game lets a player drop in. Not on the piece or its rope, and not through a liquid.
fn places(empty: &Sim, piece: &Piece, stands: impl Fn((u16, u16)) -> bool) -> Vec<(u16, u16)> {
    let (w, h) = empty.size();
    let hold = piece.supports[0].middle;
    let far = |p: &(u16, u16)| {
        let (dx, dy) = (i32::from(p.0) - hold.0, i32::from(p.1) - 7 - hold.1);
        dx * dx + dy * dy
    };
    let phase = |x: u16, y: u16| {
        let cell = empty.cells()[usize::from(y) * usize::from(w) + usize::from(x)];
        empty.tables().mat(cell.mat).unwrap().phase
    };
    let ground = |(x, y): (u16, u16)| {
        for y in y..h - 1 {
            let mut below = (x.saturating_sub(4)..(x + 4).min(w)).map(|x| phase(x, y + 1));
            if below
                .clone()
                .any(|p| matches!(p, Phase::Solid | Phase::Powder))
            {
                return Some((x, y));
            }
            if below.any(|p| p == Phase::Liquid) {
                return None;
            }
        }
        None
    };
    let mut near = BTreeSet::new();
    for y in (8..h).step_by(16) {
        for x in (8..w).step_by(16) {
            let Some(p) = empty.respawn_snap(ArtificerId(0), x, y).and_then(ground) else {
                continue;
            };
            let below = |i| (i32::from(p.0) + i, i32::from(p.1) + 1);
            if (30 * 30..300 * 300).contains(&far(&p))
                && !(-4..4).any(|i| piece.cells.contains(&below(i)))
            {
                near.insert((far(&p), p));
            }
        }
    }
    let mut out: Vec<(u16, u16)> = vec![];
    for (_, p) in near {
        let apart = |q: &(u16, u16)| q.0.abs_diff(p.0) + q.1.abs_diff(p.1) >= 48;
        if out.len() < 6 && out.iter().all(apart) && stands(p) {
            out.push(p);
        }
    }
    out
}

/// At the joint or the middle, degrees above the straight line, and the power. No power: a brush stroke.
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

/// Casts one spell one way, at each support in turn, always with both feet on the ground. The number of
/// casts until the piece came down.
fn casts(world: &Sim, piece: &Piece, slot: u8, (joint, up, power): Way) -> Option<usize> {
    let mut sim = world.clone();
    for n in 1..=CASTS {
        let s = &piece.supports[(n - 1) % piece.supports.len()];
        let (x, y) = if joint { s.joint } else { s.middle };
        let me = sim.artificers()[0];
        if !me.alive || !me.grounded {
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
            let stroke = Stroke::from_slice(&ends).unwrap();
            Act::CastStroke { slot, stroke }
        };
        // Its lowest row when it lost its hold.
        let mut from = None;
        for tick in 0..2 * WAIT {
            let mut events = vec![];
            let frame = TickInput {
                aim,
                act: (tick == 0).then_some(act),
                ..Default::default()
            };
            sim.tick(frame, &mut events);
            let cast = |e: &SimEvent| matches!(e, SimEvent::Cast { slot: s, .. } if *s == slot);
            if tick == 0 && !events.iter().any(cast) {
                return None;
            }
            if from.is_none() && piece.loses_its_hold(&events) {
                from = Some(piece.bottom(&sim)?);
            }
            if let Some(from) = from {
                // It falls once. If it stops before, no later cast can bring it down.
                if piece.bottom(&sim)? >= from + FALL {
                    return Some(n);
                }
            } else if tick >= WAIT {
                break;
            }
        }
    }
    None
}

/// Whether the piece still hangs after the same time without a cast.
fn hangs_alone(world: &Sim, piece: &Piece) -> bool {
    let mut sim = world.clone();
    (0..CASTS * WAIT).all(|_| {
        let mut events = vec![];
        sim.tick(TickInput::default(), &mut events);
        !piece.loses_its_hold(&events)
    })
}

fn every_piece_comes_down(id: &str) {
    let tables = harness::play::content().unwrap().0;
    let levels = content::builtin::levels().unwrap();
    let map = levels.into_iter().find(|(name, _)| *name == id).unwrap().1;
    let books = content::starter::books(&tables).unwrap();
    assert_eq!(books.len(), 5);
    // Likely spells from all places come first, then all the others.
    let mut spells: Vec<(usize, usize)> = (0..5)
        .flat_map(|b| (0..7).map(move |slot| (b, slot)))
        .collect();
    let likely = |&(b, slot): &(usize, usize)| {
        let name = &books[b].1[slot];
        LIKELY
            .iter()
            .position(|l| name == l)
            .unwrap_or(LIKELY.len())
    };
    spells.sort_by_key(likely);
    let split = spells.partition_point(|s| likely(s) < LIKELY.len());
    let empty = world(&tables, &map, &books[0].0, None).unwrap();
    let source = SOURCES.iter().find(|(name, _)| *name == id).unwrap().1;
    for piece in pieces(source) {
        let stands = |p| {
            standing(&tables, &map, &books[0].0, p).is_some_and(|world| {
                let alone = hangs_alone(&world, &piece);
                assert!(alone, "{id}, {}: comes down by itself", piece.name);
                true
            })
        };
        let places = places(&empty, &piece, stands);
        assert!(!places.is_empty(), "{id}, {}: nowhere to stand", piece.name);
        // Book, spell, casts, place.
        let mut found: Vec<(usize, &String, usize, (u16, u16))> = vec![];
        'search: for spells in [&spells[..split], &spells[split..]] {
            for &place in &places {
                for &(b, slot) in spells {
                    if found.iter().any(|&(f, ..)| f == b) {
                        continue;
                    }
                    let Some(world) = standing(&tables, &map, &books[b].0, place) else {
                        continue;
                    };
                    let by = |way| casts(&world, &piece, slot as u8, way);
                    if let Some(n) = ways().into_iter().find_map(by) {
                        found.push((b, &books[b].1[slot], n, place));
                        if found.len() == BOOKS {
                            break 'search;
                        }
                    }
                }
            }
        }
        println!("{id}, {}: {found:?}", piece.name);
        // Looking everywhere for a piece that is stuck takes minutes, so the first one ends the test.
        assert!(
            found.len() >= BOOKS,
            "{id}, {}: comes down with fewer than {BOOKS} ready-made books: {found:?}",
            piece.name
        );
    }
}

macro_rules! maps {
    ($($name:ident),* $(,)?) => {
        $(#[test] fn $name() { every_piece_comes_down(stringify!($name)); })*

        #[test]
        fn every_map_with_pieces_has_its_test() {
            let tested = BTreeSet::from([$(stringify!($name)),*]);
            let declared: BTreeSet<_> = SOURCES.iter().map(|(name, _)| *name).collect();
            assert_eq!(tested, declared);
        }
    };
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
    sunken_orchard,
);
