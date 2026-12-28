use super::*;
use crate::scene::Scene;
use sim::Sim;

/// Every map with ropes, its pieces that hang from them, and their cells of rope.
const EXPECTED: &[(&str, &[usize])] = &[
    ("acid_catacombs", &[126, 126, 112, 112, 36]),
    ("alchemists_cistern", &[]),
    ("belltower_foundry", &[21, 21, 42, 42]),
    ("crystal_conduit", &[]),
    ("drowned_apothecary", &[52, 52, 108, 108]),
    ("frozen_reliquary", &[24, 24]),
    // The oil vials hang from metal, the spans and the crossbar are no ropes.
    ("gallows_bridges", &[16, 16]),
    ("obsidian_spire", &[12; 8]),
    ("powder_mill", &[40, 40, 64, 64]),
    ("skyforge_aqueducts", &[]),
    ("sunken_orchard", &[]),
    ("volcanic_forge", &[36, 36, 36]),
];

fn world(data: &GameData, map: &str) -> Sim {
    let scene = Scene::parse(map).unwrap();
    match WorldSource::build(scene, 7, data).unwrap() {
        WorldSource::Sim { sim, .. } => *sim,
        _ => unreachable!(),
    }
}

fn set<'a>(data: &'a GameData, sim: &Sim) -> Option<&'a Set> {
    let key = sim.piece_set()?;
    data.tables.piece_sets.iter().find(|s| s.level == key)
}

/// The rope cells of each support of each piece.
fn by_piece(set: &Set, wood: MatId) -> Vec<Vec<Ropes>> {
    let one = |body: &Mask, support: &Support| {
        let mut r = Ropes::default();
        r.hang(support, &rope_rows(support, body, wood));
        r
    };
    (set.pieces.iter())
        .map(|p| p.supports.iter().map(|s| one(&p.body, s)).collect())
        .collect()
}

fn look(ropes: &mut Ropes, sim: &Sim, wood: MatId, tick: u32) -> Vec<(u16, u16, [u8; 4])> {
    let mut out = Vec::new();
    ropes.look(sim.cells(), sim.size(), wood, tick, &mut out);
    out
}

#[test]
fn these_cells_of_the_maps_are_drawn_as_rope_and_no_others() {
    let data = GameData::load().unwrap();
    let wood = data.mat("Wood");
    let mut with_pieces = 0;
    for (map, _) in crate::play::built_in_maps() {
        let sim = world(&data, map);
        let Some(set) = set(&data, &sim) else {
            assert!(EXPECTED.iter().all(|(id, _)| id != map), "{map}");
            continue;
        };
        with_pieces += 1;
        let expected = EXPECTED.iter().find(|(id, _)| id == map).unwrap().1;
        let mut found: Vec<usize> = by_piece(set, wood)
            .iter()
            .map(|p| p.iter().map(|s| s.strands.len()).sum())
            .filter(|&n| n > 0)
            .collect();
        let mut wanted = expected.to_vec();
        found.sort_unstable();
        wanted.sort_unstable();
        assert_eq!(found, wanted, "{map}");
        let mut ropes = Ropes::of(set, wood);
        let cell = |x: u16, y: u16| {
            sim.cells()[usize::from(y) * usize::from(sim.size().0) + usize::from(x)].mat
        };
        for s in &ropes.strands {
            assert_eq!(cell(s.x, s.y), wood, "{map}: {s:?} is no wood");
            let held = set.pieces.iter().any(|p| {
                p.body.at(s.x, s.y).is_some()
                    || p.supports.iter().any(|q| q.strip.at(s.x, s.y).is_some())
            });
            assert!(held, "{map}: {s:?} holds nothing");
        }
        // Fibres stand in the air, not over a link, a wall or loose wood.
        let strands = ropes.strands.len();
        for (x, y, _) in &look(&mut ropes, &sim, wood, 0)[strands..] {
            assert_eq!(cell(*x, *y), MatId::AIR, "{map}: a fibre at {x},{y}");
        }
    }
    assert_eq!(with_pieces, 12);
}

/// What looks like hemp can be cut: through any row of it, on every rope of a piece, the piece
/// comes down.
#[test]
fn a_piece_comes_down_wherever_its_ropes_are_cut() {
    let data = GameData::load().unwrap();
    let wood = data.mat("Wood");
    let mut pieces = 0;
    for (map, _) in EXPECTED {
        let whole = world(&data, map);
        for (i, ropes) in by_piece(set(&data, &whole).unwrap(), wood)
            .iter()
            .enumerate()
        {
            if ropes.iter().all(|r| r.strands.is_empty()) {
                continue;
            }
            pieces += 1;
            let rows: Vec<Vec<u16>> = (ropes.iter())
                .map(|r| {
                    let mut ys: Vec<u16> = r.strands.iter().map(|s| s.y).collect();
                    ys.dedup();
                    assert!(
                        !ys.is_empty(),
                        "{map}: piece {i} also hangs from something else"
                    );
                    ys
                })
                .collect();
            for cut in 0..rows.iter().map(Vec::len).max().unwrap() {
                let mut sim = whole.clone();
                let held = sim.piece_counts()[0];
                for (r, ys) in ropes.iter().zip(&rows) {
                    let y = ys[cut.min(ys.len() - 1)];
                    for s in r.strands.iter().filter(|s| s.y == y) {
                        sim.paint_cell(s.x, s.y, MatId::AIR);
                    }
                }
                sim.tick(sim::TickInput::default(), &mut Vec::new());
                assert_eq!(
                    sim.piece_counts()[0],
                    held - 1,
                    "{map}: piece {i}, cut {cut}"
                );
            }
        }
    }
    assert_eq!(pieces, 32);
}

#[test]
fn a_cut_rope_does_not_grow_back_from_wood_put_in_its_place() {
    let data = GameData::load().unwrap();
    let wood = data.mat("Wood");
    let mut sim = world(&data, "drowned_apothecary");
    let mut ropes = Ropes::of(set(&data, &sim).unwrap(), wood);
    let all = look(&mut ropes, &sim, wood, 1000);
    let at = ropes.strands[40];
    let shows = |seen: &[(u16, u16, [u8; 4])]| seen.iter().any(|s| (s.0, s.1) == (at.x, at.y));
    assert!(shows(&all));

    sim.paint_cell(at.x, at.y, MatId::AIR);
    assert!(!shows(&look(&mut ropes, &sim, wood, 1010)));
    sim.paint_cell(at.x, at.y, wood);
    let mended = look(&mut ropes, &sim, wood, 1020);
    assert!(!shows(&mended));
    assert!(mended.len() < all.len());

    // A correction of the network play may take back the cut itself, but not one of long ago.
    ropes.restored(1000 + UNSURE + 100);
    assert!(!shows(&look(&mut ropes, &sim, wood, 1000 + UNSURE + 100)));
    let mut corrected = ropes.clone();
    corrected.restored(1021);
    assert_eq!(look(&mut corrected, &sim, wood, 1021), all);
    // Back to before the cut in a replay.
    assert_eq!(look(&mut ropes, &sim, wood, 1009), all);
}

#[test]
fn burning_and_charged_rope_is_left_to_the_world() {
    let data = GameData::load().unwrap();
    let wood = data.mat("Wood");
    let sim = world(&data, "belltower_foundry");
    let mut ropes = Ropes::of(set(&data, &sim).unwrap(), wood);
    let all = look(&mut ropes, &sim, wood, 0);
    let fibre = ropes.fibres[0];
    let from = ropes.strands[fibre.from];
    let w = usize::from(sim.size().0);
    let at = |x: u16, y: u16| usize::from(y) * w + usize::from(x);
    for flag in [CellFlags::BURNING, CellFlags::CHARGED] {
        let mut cells = sim.cells().to_vec();
        cells[at(from.x, from.y)].flags |= flag;
        let mut seen = Vec::new();
        ropes.look(&cells, sim.size(), wood, 5, &mut seen);
        // The cell itself and the fibre that hangs on it.
        assert_eq!(seen.len(), all.len() - 3);
        // It carries on as rope if the flame goes out.
        assert_eq!(look(&mut ropes, &sim, wood, 6), all);
    }
    // A fibre is not drawn over what is there.
    let mut cells = sim.cells().to_vec();
    let (x, y) = fibre.cells[0];
    cells[at(x, y)].mat = data.mat("Water");
    let mut seen = Vec::new();
    ropes.look(&cells, sim.size(), wood, 7, &mut seen);
    assert_eq!(seen.len(), all.len() - 2);
}
