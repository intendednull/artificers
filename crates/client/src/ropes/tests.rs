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

/// No shipped map has one, and the content refuses it.
#[test]
fn an_empty_support_is_no_rope() {
    let wood = GameData::load().unwrap().mat("Wood");
    let empty = Mask {
        x: 0,
        y: 0,
        w: 0,
        h: 0,
        cells: Vec::new(),
    };
    let support = Support {
        strip: empty.clone(),
        anchor: Edge::Top,
        joints: Vec::new(),
    };
    assert!(rope_rows(&support, &empty, wood).is_empty());
    let mut ropes = Ropes::default();
    ropes.hang(&support, &[]);
    assert_eq!(ropes, Ropes::default());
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

mod aim {
    use super::*;

    type Lit = Vec<(u16, u16, [u8; 4])>;

    struct Scene {
        data: GameData,
        sim: Sim,
        glint: Glint,
    }

    impl Scene {
        fn new(map: &str) -> Scene {
            let data = GameData::load().unwrap();
            let sim = world(&data, map);
            Scene {
                data,
                sim,
                glint: Glint::default(),
            }
        }

        fn set(&self) -> Set {
            set(&self.data, &self.sim).unwrap().clone()
        }

        fn step(&mut self, aim: &AimedAt, dt: f32) -> Lit {
            let mut out = Vec::new();
            let set = self.set();
            let shown = Shown {
                cells: self.sim.cells(),
                size: self.sim.size(),
                metal: self.data.mat("Metal"),
            };
            self.glint.step(&set, shown, aim, dt, false, &mut out);
            out
        }
    }

    fn stop(x: u16, y: u16) -> AimedAt {
        AimedAt {
            stop: Some(sim::Px {
                x: i32::from(x),
                y: i32::from(y),
            }),
            ..AimedAt::default()
        }
    }

    fn in_support(p: &sim::pieces::Piece, lit: &Lit) -> usize {
        lit.iter()
            .filter(|c| p.supports.iter().any(|s| s.strip.at(c.0, c.1).is_some()))
            .count()
    }

    #[test]
    fn every_piece_answers_to_an_aim_at_what_a_spell_can_cut() {
        let mut answered = 0;
        for (map, _) in EXPECTED {
            let mut s = Scene::new(map);
            let metal = s.data.mat("Metal");
            for p in s.set().pieces {
                let strip = &p.supports[0].strip;
                let soft: Vec<usize> = (0..strip.cells.len())
                    .filter(|&i| strip.cells[i] != MatId::AIR && strip.cells[i] != metal)
                    .collect();
                // In the middle, where a whole row or column is soft.
                let (x, y) = strip.position(soft[soft.len() / 2]);
                s.glint.clear();
                let lit = s.step(&stop(x, y), 0.05);
                // One wooden cell beside metal holds nothing: the two oil vials on Gallows.
                assert_eq!(lit.is_empty(), soft.len() == 1, "{map}: {x},{y}");
                answered += usize::from(!lit.is_empty());
                for (x, y, _) in lit {
                    let i = usize::from(y) * usize::from(s.sim.size().0) + usize::from(x);
                    let mat = s.sim.cells()[i].mat;
                    let held = p.supports.iter().any(|q| q.strip.at(x, y).is_some());
                    assert!(
                        mat == MatId::AIR || held && mat != metal,
                        "{map}: over {mat:?}"
                    );
                }
            }
        }
        assert_eq!(answered, 46);
    }

    #[test]
    fn the_light_runs_once_for_each_touch_and_the_line_stays_with_the_aim() {
        let mut s = Scene::new("drowned_apothecary");
        let p = s.set().pieces[0].clone();
        let (x, y) = p.supports[0].strip.position(20);
        let (on, off) = (stop(x, y), AimedAt::default());
        let light = |s: &mut Scene, aim: &AimedAt, frames: usize| {
            let lit: Vec<Lit> = (0..frames).map(|_| s.step(aim, 1.0 / 60.0)).collect();
            let runs = lit.iter().filter(|l| in_support(&p, l) > 0).count();
            (runs, lit.last().unwrap().len())
        };
        let (run, line) = light(&mut s, &on, 60);
        assert!((10..30).contains(&run), "{run} frames");
        assert!(line > 20);
        assert_eq!(
            light(&mut s, &on, 120),
            (0, line),
            "it stays, without new light"
        );
        // An aim that trembles off the rope and back.
        assert_eq!(light(&mut s, &off, 6).0, 0);
        assert_eq!(light(&mut s, &on, 60), (0, line));
        // Gone, then a new touch.
        assert_eq!(light(&mut s, &off, 60), (0, 0));
        assert_eq!(light(&mut s, &on, 60), (run, line));
    }

    #[test]
    fn nothing_is_lit_for_links_for_loose_ground_or_after_the_fall() {
        let mut s = Scene::new("belltower_foundry");
        let metal = s.data.mat("Metal");
        let lamp = (s.set().pieces.into_iter())
            .find(|p| p.supports[0].strip.h == 34)
            .unwrap();
        let strip = &lamp.supports[0].strip;
        // The top link, further from the rope than a shot stops.
        assert_eq!(strip.cells[1], metal);
        assert!(s.step(&stop(strip.x + 1, strip.y), 0.1).is_empty());
        assert!(s.step(&stop(strip.x + 60, strip.y + 20), 0.1).is_empty());
        let on = stop(strip.x + 1, strip.y + 15);
        assert!(!s.step(&on, 0.1).is_empty());
        // Cut far below: the upper end of the rope still hangs, the lamp does not.
        for x in strip.x..strip.x + strip.w {
            s.sim.paint_cell(x, strip.y + 28, MatId::AIR);
        }
        for _ in 0..90 {
            s.sim.tick(sim::TickInput::default(), &mut Vec::new());
        }
        assert!(s.step(&on, 0.1).is_empty());
    }

    #[test]
    fn an_aim_that_only_rests_there_does_not_count() {
        let mut a = AimedAt::default();
        let turn = |n| Some((1, n, Some(sim::ArtificerId(0))));
        let at = |x| Some(Vec2::new(x, 50.0));
        assert!(!a.in_use(turn(4), at(10.0), 100, false), "the turn begins");
        assert!(!a.in_use(turn(4), at(10.0), 200, false), "the camera moves");
        assert!(!a.in_use(turn(4), at(20.0), 200, false), "over a button");
        assert!(a.in_use(turn(4), at(30.0), 300, false), "the mouse aims");
        assert!(a.in_use(turn(4), at(30.0), 300, false), "and rests");
        assert!(!a.in_use(turn(5), at(40.0), 400, false), "the next turn");
        assert!(a.in_use(turn(5), at(40.0), 400, true), "a pull or a charge");
        assert!(a.in_use(turn(5), at(40.0), 400, false));
        // On a phone there is no mouse.
        assert!(!a.in_use(turn(6), None, 400, false));
        assert!(!a.in_use(turn(6), None, 500, false));
        assert!(a.in_use(turn(6), None, 600, true));
    }

    #[test]
    fn what_is_left_of_a_cut_rope_is_dark_while_the_other_one_answers() {
        let mut s = Scene::new("acid_catacombs");
        let p = s.set().pieces[0].clone();
        let [cut, whole] = [0, 1].map(|i| p.supports[i].strip.clone());
        assert!(!s.step(&stop(cut.x, cut.y + 5), 0.1).is_empty());
        s.glint.clear();
        for x in cut.x..cut.x + cut.w {
            s.sim.paint_cell(x, cut.y + 20, MatId::AIR);
        }
        assert!(s.step(&stop(cut.x, cut.y + 5), 0.1).is_empty());
        assert!(s.step(&stop(cut.x, cut.y + 26), 0.1).is_empty());
        assert!(!s.step(&stop(whole.x, whole.y + 5), 0.1).is_empty());
    }

    #[test]
    fn the_line_follows_what_is_left_of_a_piece() {
        let mut s = Scene::new("acid_catacombs");
        let p = s.set().pieces[0].clone();
        let (body, rope) = (&p.body, &p.supports[0].strip);
        let on = stop(rope.x, rope.y + 5);
        let w = usize::from(s.sim.size().0);
        // The cells round the piece as it stands in the world, looked up one by one.
        let round = |sim: &Sim| {
            let mat = |x: u16, y: u16| sim.cells()[usize::from(y) * w + usize::from(x)].mat;
            let left = |x: u16, y: u16| {
                (body.at(x, y))
                    .is_some_and(|i| body.cells[i] != MatId::AIR && mat(x, y) == body.cells[i])
            };
            let mut cells = Vec::new();
            for y in body.y - 1..=body.y + body.h {
                for x in body.x - 1..=body.x + body.w {
                    let beside =
                        left(x - 1, y) || left(x + 1, y) || left(x, y - 1) || left(x, y + 1);
                    if beside && !left(x, y) && mat(x, y) == MatId::AIR {
                        cells.push((x, y));
                    }
                }
            }
            cells.sort_unstable();
            cells
        };
        // The light on the rope is over after half a second.
        let line = |s: &mut Scene| {
            let mut lit = Vec::new();
            for _ in 0..10 {
                lit = s.step(&on, 0.05);
            }
            let mut cells: Vec<_> = lit.iter().map(|c| (c.0, c.1)).collect();
            cells.sort_unstable();
            cells
        };
        let whole = line(&mut s);
        assert_eq!(whole, round(&s.sim));
        // The lower corner on the right goes while the aim stays.
        for y in body.y + body.h - 6..body.y + body.h {
            for x in body.x + body.w - 6..body.x + body.w {
                s.sim.paint_cell(x, y, MatId::AIR);
            }
        }
        let damaged = line(&mut s);
        assert_eq!(damaged, round(&s.sim));
        assert_ne!(damaged, whole);
        // The same for an aim that comes only now.
        s.glint.clear();
        assert_eq!(line(&mut s), damaged);
    }

    /// The guide is laid inside `GameSet::Sprites`. One from before a new match, still there when
    /// the frame begins, must not start a light.
    #[test]
    fn a_guide_of_the_frame_before_lights_nothing() {
        #[derive(Resource)]
        struct Aims(bool);
        let scene = Scene::new("belltower_foundry");
        let strip = scene
            .set()
            .pieces
            .into_iter()
            .find(|p| p.supports[0].strip.h == 34);
        let strip = strip.unwrap().supports.remove(0).strip;
        let (x, y) = (i32::from(strip.x + 1), i32::from(strip.y + 15));
        let on = move || Some(sim::Px { x, y });
        let (w, h) = scene.sim.size();
        let mut app = App::new();
        app.add_plugins((
            bevy::app::TaskPoolPlugin::default(),
            bevy::asset::AssetPlugin::default(),
            bevy::time::TimePlugin,
        ))
        .init_asset::<Mesh>()
        .init_asset::<Image>()
        .init_asset::<ColorMaterial>()
        .configure_sets(
            Update,
            (
                GameSet::Input,
                GameSet::Tick,
                GameSet::Actors,
                GameSet::Camera,
                GameSet::Sprites,
            )
                .chain(),
        )
        .insert_resource(Config::defaults())
        .insert_resource(CellFeed {
            w,
            h,
            chunks: 1,
            dirty: Vec::new(),
            hold: false,
        })
        .insert_resource(WorldSource::Sim {
            sim: Box::new(scene.sim),
            spawns: Vec::new(),
            books: Vec::new(),
        })
        .insert_resource(scene.data)
        .insert_resource(Aims(false))
        .add_plugins(RopePlugin)
        .add_systems(
            Update,
            (move |mut aim: ResMut<AimedAt>, aims: Res<Aims>| {
                aim.clear();
                aim.stop = on().filter(|_| aims.0);
            })
            .in_set(GameSet::Sprites),
        );
        let lit = |app: &mut App| {
            (0..12)
                .filter(|_| {
                    std::thread::sleep(std::time::Duration::from_millis(5));
                    app.update();
                    !app.world().resource::<RopeLayer>().lit.is_empty()
                })
                .count()
        };
        app.world_mut().resource_mut::<AimedAt>().stop = on();
        assert_eq!(lit(&mut app), 0, "an old guide");
        app.world_mut().resource_mut::<Aims>().0 = true;
        assert!(lit(&mut app) > 6, "this frame's guide");
    }

    #[test]
    fn a_ray_lights_what_it_goes_through() {
        let mut s = Scene::new("drowned_apothecary");
        let p = s.set().pieces[0].clone();
        let (x, y) = p.supports[0].strip.position(20);
        let ray = |dy: i32| AimedAt {
            ray: (-30..30)
                .map(|i| sim::Px {
                    x: i32::from(x) + i,
                    y: i32::from(y) + dy,
                })
                .collect(),
            ..AimedAt::default()
        };
        assert!(s.step(&ray(-60), 0.1).is_empty());
        assert!(!s.step(&ray(0), 0.1).is_empty());
    }
}

/// Median per frame, without a graphics context: the ropes alone, a shot that stops at a rope, and
/// a ray of the longest guide.
#[test]
#[ignore = "manual timing"]
fn time_ropes_and_glint() {
    use std::hint::black_box;
    let data = GameData::load().unwrap();
    let wood = data.mat("Wood");
    for (map, _) in EXPECTED {
        let sim = world(&data, map);
        let set = set(&data, &sim).unwrap();
        let mut ropes = Ropes::of(set, wood);
        let shown = Shown {
            cells: sim.cells(),
            size: sim.size(),
            metal: data.mat("Metal"),
        };
        let strip = &set.pieces[0].supports[0].strip;
        let y = i32::from(strip.y + strip.h / 2);
        let stop = Some(sim::Px {
            x: i32::from(strip.x),
            y,
        });
        let shot = AimedAt {
            stop,
            ..AimedAt::default()
        };
        // Misses everything until its last points.
        let ray = AimedAt {
            stop,
            ray: (0..400).map(|i| sim::Px { x: i, y: 1 }).collect(),
            ..AimedAt::default()
        };
        let mut out = Vec::new();
        let mut glint = Glint::default();
        let time = |f: &mut dyn FnMut()| {
            let mut runs: Vec<f64> = (0..9)
                .map(|_| {
                    let t = std::time::Instant::now();
                    (0..500).for_each(|_| f());
                    t.elapsed().as_secs_f64() * 1e6 / 500.0
                })
                .collect();
            runs.sort_by(f64::total_cmp);
            runs[4]
        };
        let a = time(&mut || {
            ropes.look(sim.cells(), sim.size(), wood, 9, &mut out);
            black_box(&out);
        });
        let b = time(&mut || {
            glint.step(set, shown, &shot, 0.001, false, &mut out);
            black_box(&out);
        });
        let c = time(&mut || {
            glint.step(set, shown, &ray, 0.001, false, &mut out);
            black_box(&out);
        });
        let d = time(&mut || {
            glint.step(set, shown, &AimedAt::default(), 0.001, false, &mut out);
            black_box(&out);
        });
        println!("{map:22} ropes {a:6.2} us  shot {b:6.2} us  ray {c:6.2} us  no aim {d:6.2} us");
    }
}
