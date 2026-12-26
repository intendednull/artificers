//! What the Tactical Bot does when no shot reaches: it leaves a trap, goes around a wall, digs its way
//! out or drops a heap in front of its rival.
use std::sync::Arc;

use agent::world::{blocks, line_of_sight};
use agent::{Bot, BotKind, Controller, MatchInfo, Step, TurnPlan};
use sim::{MatId, MatchConfig, MatchInit, Needs, SeatId, Sim, Spellbook, TickInput};

const W: usize = 512;
const H: usize = 288;
/// Feet on this row; a standing player's middle is 7 px higher.
const FLOOR: usize = 200;

struct Arena {
    tables: Arc<sim::Tables>,
    cells: Vec<MatId>,
}

impl Arena {
    /// Level ground of bedrock between two walls.
    fn new() -> Arena {
        let set = content::load(&content::builtin::files()).unwrap();
        let tables = Arc::new(content::compile(&set).unwrap());
        let mut arena = Arena {
            tables,
            cells: vec![MatId::AIR; W * H],
        };
        arena.fill("Bedrock", (0, FLOOR), (W, H));
        arena.fill("Bedrock", (0, 0), (6, H));
        arena.fill("Bedrock", (W - 6, 0), (W, H));
        arena
    }

    fn fill(&mut self, material: &str, from: (usize, usize), to: (usize, usize)) {
        let names = &self.tables.materials;
        let mat = MatId(names.iter().position(|m| m.name == material).unwrap() as u8);
        for y in from.1..to.1 {
            self.cells[y * W + from.0..y * W + to.0].fill(mat);
        }
    }

    /// The first player has only `recipes` in its book. It is its turn.
    fn start(&self, recipes: &[&str], at: [u16; 2]) -> (Sim, MatchInfo) {
        let mut book: Spellbook = self.tables.default_spellbook.clone();
        let spell = |slot: usize| {
            recipes
                .get(slot)
                .map_or(sim::SpellRef(Vec::new()), |recipe| {
                    content::starter::recipe(&self.tables, slot, recipe).unwrap()
                })
        };
        book.spells = std::array::from_fn(spell);
        book.ultimates = std::array::from_fn(|i| spell(i + book.spells.len()));
        // The seed also decides who stands where.
        (0..64)
            .find_map(|seed| {
                let (sim, info) = self.start_with(seed, &book, at);
                let first = sim.artificers()[0].pos.x;
                ((first - i32::from(at[0])).abs() < 8).then_some((sim, info))
            })
            .unwrap()
    }

    fn start_with(&self, seed: u64, book: &Spellbook, at: [u16; 2]) -> (Sim, MatchInfo) {
        let mut init = MatchInit::duel(seed, &self.tables);
        init.config = MatchConfig {
            wind: sim::WindPreset::Calm,
            ..MatchConfig::duel()
        };
        (init.level.w, init.level.h) = (W as u16, H as u16);
        init.level.cells = self.cells.clone();
        init.level.spawns = at.iter().map(|x| (*x, FLOOR as u16 - 1)).collect();
        init.seats[0].spellbook = book.clone();
        let mut sim = Sim::new(self.tables.clone(), &init).unwrap();
        let info = MatchInfo::from_init(&init);
        while sim.needs() != Needs::Input(SeatId(0)) {
            let mine = matches!(sim.needs(), Needs::Input(_));
            sim.tick(pass(mine), &mut Vec::new());
        }
        (sim, info)
    }
}

fn pass(mine: bool) -> TickInput {
    TickInput {
        act: mine.then_some(sim::Act::EndTurn),
        ..TickInput::default()
    }
}

/// Plays the bot's turn to its end and returns its plan.
fn bot_turn(sim: &mut Sim, info: &MatchInfo) -> TurnPlan {
    let plan = Bot::new(BotKind::Tactical, SeatId(0)).plan(sim, info);
    let mut ctl = Controller::new(SeatId(0));
    ctl.set_plan(sim, &plan);
    let turn = sim.turn().turn;
    let mut events = Vec::new();
    while sim.turn().turn == turn {
        let input = match sim.needs() {
            Needs::Input(_) => ctl.input(sim, info),
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        events.clear();
        sim.tick(input, &mut events);
        ctl.observe(&events);
    }
    plan
}

/// The rival does nothing until it is the bot's turn again.
fn rival_passes(sim: &mut Sim) {
    while !matches!(sim.needs(), Needs::Finished(_)) && sim.needs() != Needs::Input(SeatId(0)) {
        let mine = matches!(sim.needs(), Needs::Input(_));
        sim.tick(pass(mine), &mut Vec::new());
    }
}

fn casts(plan: &TurnPlan) -> bool {
    plan.steps
        .iter()
        .any(|s| matches!(s, Step::Cast { .. } | Step::CastStroke { .. }))
}

#[test]
fn it_leaves_a_trap_that_goes_off_in_the_rivals_turn() {
    let mut arena = Arena::new();
    // Under a roof and behind a post: nothing hits the rival from here.
    arena.fill("Bedrock", (328, 160), (331, FLOOR));
    arena.fill("Bedrock", (328, 160), (366, 172));
    let (mut sim, info) = arena.start(
        &["ball lob bounce bounce when_near line volcano"],
        [140, 340],
    );
    let plan = bot_turn(&mut sim, &info);
    assert!(casts(&plan), "{plan:?}");
    let health = |sim: &Sim| sim.artificers().iter().map(|a| a.hp).collect::<Vec<_>>();
    let before = health(&sim);
    assert_eq!(before[0], before[1], "nothing has gone off yet");
    rival_passes(&mut sim);
    let after = health(&sim);
    assert!(after[1] + 10 <= before[1], "{before:?} {after:?}");
    assert_eq!(after[0], before[0], "the bot stays clear of its own trap");
}

#[test]
fn it_goes_around_a_wall_it_cannot_shoot_over() {
    let mut arena = Arena::new();
    // A pit with an overhang towards the rival: up and back first, then over the top.
    arena.fill("Bedrock", (200, 110), (212, FLOOR));
    arena.fill("Bedrock", (120, 110), (200, 118));
    let (mut sim, info) = arena.start(&["ball element:Water"], [170, 400]);
    for _ in 0..4 {
        bot_turn(&mut sim, &info);
        rival_passes(&mut sim);
    }
    // Past the wall, or from its top.
    let hp = sim.artificers()[1].hp;
    assert!(hp < 120, "never got a shot at its rival");
}

/// On Volcanic Forge it flew right up to its rival, or ran out of fuel on the way and came down on the rim of
/// a lava vat. From there one Firebomb threw it in: 23 of 128 duels ended on turn 2.
#[test]
fn its_way_ends_short_of_a_rival() {
    let set = content::load(&content::builtin::files()).unwrap();
    let tables = Arc::new(content::compile(&set).unwrap());
    let levels = content::builtin::levels().unwrap();
    let (_, level) = (levels.iter().find(|(id, _)| *id == "volcanic_forge")).unwrap();
    let books = content::starter::books(&tables).unwrap();
    let mut flights = 0;
    // Every book from either side.
    for k in 0..2 * books.len() {
        let me = k % 2;
        let book = &books[k / 2].0;
        let rival = &books[(k / 2 + 1) % books.len()].0;
        let seats: Vec<_> = [[book, rival], [rival, book]][me]
            .into_iter()
            .enumerate()
            .map(|(i, book)| content::LocalSeat {
                team: sim::TeamId(i as u8),
                spellbook: (*book).clone(),
                skin: None,
            })
            .collect();
        let config = MatchConfig {
            wind: level.meta.wind(),
            gravity: level.meta.gravity().unwrap(),
            ..MatchConfig::duel()
        };
        let (start, blobs) = content::local_start(4 + me as u64, config, level, &seats).unwrap();
        let init = content::resolve(&start, &blobs, &tables).unwrap();
        let mut sim = Sim::new(tables.clone(), &init).unwrap();
        let info = MatchInfo::from_init(&init);
        while sim.needs() != Needs::Input(SeatId(me as u8)) {
            sim.tick(TickInput::default(), &mut Vec::new());
        }
        let plan = Bot::new(BotKind::Tactical, SeatId(me as u8)).plan(&sim, &info);
        if !matches!(plan.steps[0], Step::Follow { .. }) {
            continue;
        }
        flights += 1;
        // Where it really comes down.
        let walk = [plan.steps[0], plan.steps[1]];
        let after = agent::rehearse(&sim, &info, SeatId(me as u8), &walk).unwrap();
        let (end, foe) = (after.sim.artificers()[me].pos, sim.artificers()[1 - me].pos);
        let gap = agent::world::dist(end.x - foe.x, end.y - foe.y);
        assert!(gap >= 56, "{} ends {gap} px from its rival", book.name);
        // Nor on the rim of a vat, where one blast throws it into the lava.
        let lava = (-40..=40).any(|dx| {
            (0..28).any(|dy| {
                agent::world::mat_at(&sim, end.x + dx, end.y + dy)
                    .is_some_and(|m| agent::world::mat_name(&sim, m) == "Lava")
            })
        });
        assert!(!lava, "{} ends beside a lava vat at {end:?}", book.name);
    }
    assert!(flights > 0);
}

#[test]
fn it_digs_itself_out_of_a_closed_cell() {
    let mut arena = Arena::new();
    arena.fill("Bedrock", (100, 150), (240, FLOOR));
    arena.fill("Stone", (180, 160), (240, FLOOR));
    arena.fill("Air", (150, 170), (180, FLOOR));
    let (mut sim, info) = arena.start(&["line dig range_up range_up"], [165, 400]);
    let rock = |sim: &Sim| {
        (180..240)
            .flat_map(|x| (160..FLOOR as i32).map(move |y| (x, y)))
            .filter(|(x, y)| blocks(sim, *x, *y))
            .count()
    };
    let before = rock(&sim);
    let plan = bot_turn(&mut sim, &info);
    assert!(casts(&plan), "{plan:?}");
    assert!(rock(&sim) + 200 < before);
}

#[test]
fn a_heap_of_sand_goes_where_it_closes_the_line_and_only_once() {
    let arena = Arena::new();
    let sand = "ball create_terrain:Sand size_up size_up size_up";
    let (mut sim, info) = arena.start(&[sand; sim::SLOTS], [120, 410]);
    let line = |sim: &Sim| {
        let a = sim.artificers();
        line_of_sight(sim, a[0].pos, a[1].pos).is_none()
    };
    assert!(line(&sim));
    let plan = bot_turn(&mut sim, &info);
    assert!(casts(&plan), "{plan:?}");
    assert!(!line(&sim), "the heap closes the line");
    rival_passes(&mut sim);
    let next = Bot::new(BotKind::Tactical, SeatId(0)).plan(&sim, &info);
    assert!(!casts(&next), "{next:?}");
}

#[test]
fn it_walks_over_rough_ground_and_does_not_hop() {
    let mut arena = Arena::new();
    // Two steps up and a ledge of 6 px down, again and again, then a ditch it has to jump.
    for x in (60..300).step_by(30) {
        arena.fill("Bedrock", (x, FLOOR - 3), (x + 20, FLOOR));
        arena.fill("Bedrock", (x + 10, FLOOR - 6), (x + 20, FLOOR));
    }
    arena.fill("Air", (310, FLOOR), (330, FLOOR + 40));
    let (mut sim, info) = arena.start(&["ball element:Water"], [40, 440]);
    // From one place it can stand on to the next.
    let points: Vec<_> = (54..348)
        .step_by(14)
        .filter(|x| !(303..337).contains(x))
        .map(|x| sim::Px {
            x,
            y: agent::world::stand_below(&sim, x, 150).unwrap(),
        })
        .collect();
    let plan = TurnPlan {
        steps: vec![Step::Follow {
            way: agent::action::Way::new(&points).unwrap(),
            max_ticks: 900,
        }],
    };
    let mut ctl = Controller::new(SeatId(0));
    ctl.set_plan(&sim, &plan);
    let (mut path, mut events) = (Vec::new(), Vec::new());
    while sim.needs() == Needs::Input(SeatId(0)) {
        path.push(sim.artificers()[0].pos);
        let input = ctl.input(&sim, &info);
        events.clear();
        sim.tick(input, &mut events);
        ctl.observe(&events);
    }
    // How often it goes up by more than a bump and comes down again.
    let (mut hops, mut turn, mut up) = (0, path[0].y, false);
    for p in &path {
        if up == (p.y < turn) {
            turn = p.y;
        } else if (p.y - turn).abs() > 12 {
            (up, turn) = (!up, p.y);
            hops += u32::from(up);
        }
    }
    let far = path.last().unwrap().x;
    assert!(far >= points.last().unwrap().x - 4, "stopped at {far}");
    assert!(hops <= 1, "{hops} hops");
}
