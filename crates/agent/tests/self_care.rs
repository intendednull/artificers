//! The bots look after themselves, and Easy still blunders (`agent::footwork`, `agent::bot`).
//!
//! The limits below were measured with each behaviour switched on and off; every test says what
//! it reads without the change.

use agent::action::Dir;
use agent::footwork::{Care, Footwork};
use agent::{
    Bot, BotKind, Controller, LeaguePilot, LeagueStrategy, LiveBot, MatchInfo, Retreat, Step,
    TurnPlan,
};
use sim::{
    DamageCause, Level, MatId, MatchInit, Needs, SeatId, Sim, SimEvent, Spellbook, Tables,
    TickInput, TurnPhase, WindPreset,
};
use std::sync::Arc;

fn tables() -> Arc<Tables> {
    Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
}

fn mat(t: &Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

fn starter(t: &Tables, name: &str) -> Spellbook {
    let books = content::starter::books(t).unwrap();
    books.into_iter().find(|(b, _)| b.name == name).unwrap().0
}

/// Two players on a long stone floor, `gap` px apart, at the first Action of seat 0.
fn floor(t: &Arc<Tables>, book: &Spellbook, seed: u64, gap: u16) -> (Sim, MatchInfo) {
    let mut init = MatchInit::duel(seed, t);
    init.config.wind = WindPreset::Calm;
    init.level = Level::flat(512, 288);
    init.level.spawns = vec![(180, 199), (180 + gap, 199)];
    for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
        row.fill(if y >= 200 {
            mat(t, "Stone")
        } else {
            MatId::AIR
        });
    }
    for s in &mut init.seats {
        s.spellbook = book.clone();
    }
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let pass = TickInput {
        act: Some(sim::Act::EndTurn),
        ..TickInput::default()
    };
    while sim.turn().active_seat != Some(SeatId(0)) || sim.turn().phase != TurnPhase::Action {
        let act = sim.turn().phase == TurnPhase::Action;
        sim.tick(if act { pass } else { TickInput::default() }, &mut vec![]);
    }
    (sim, MatchInfo::from_init(&init))
}

fn hp(sim: &Sim, seat: usize) -> i32 {
    let a = sim.artificers()[seat];
    if a.alive { i32::from(a.hp) } else { 0 }
}

/// Play `plan` until the next turn; how much health each player lost.
fn play(sim: &Sim, info: &MatchInfo, plan: &TurnPlan) -> [i32; 2] {
    let mut s = sim.clone();
    let turn = s.turn().turn;
    let mut feet = Controller::new(SeatId(0));
    feet.set_plan(&s, plan);
    let mut ev = vec![];
    while s.turn().turn == turn {
        let input = match s.needs() {
            Needs::Input(_) => feet.input(&s, info),
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        s.tick(input, &mut ev);
        feet.observe(&ev);
        ev.clear();
    }
    [0, 1].map(|i| hp(sim, i) - hp(&s, i))
}

#[test]
fn dodging_walks_out_of_lava_that_standing_still_would_sit_in() {
    let t = tables();
    let (mut sim, info) = floor(&t, &starter(&t, "Ignis"), 5, 160);
    let at = sim.artificers()[0].pos;
    // A pool that reaches further to the left, so the short way out is to the right.
    for x in at.x - 60..at.x + 26 {
        for y in 194..200 {
            sim.paint_cell(x as u16, y as u16, mat(&t, "Lava"));
        }
    }
    let lost = |retreat| {
        // Stone Screen, away from everyone: only the pool hurts.
        let cast = Step::Cast {
            slot: 1,
            aim: 900,
            power: 100,
            retreat,
            only_if_arrived: false,
            allow_self_blast: true,
        };
        play(&sim, &info, &TurnPlan { steps: vec![cast] })[0]
    };
    let still = lost(Retreat::Stay);
    let nimble = lost(Retreat::Dodge(Care {
        delay: 6,
        cover: false,
    }));
    let late = lost(Retreat::Dodge(Care {
        delay: 20,
        cover: false,
    }));
    assert!(still >= 40, "the pool hurts: {still}");
    assert!(nimble * 3 <= still * 2, "{nimble} of {still}");
    assert!(late * 3 <= still * 2, "{late} of {still}");
}

/// The way out leads through the lava itself, and the hover gauge is empty: walk anyway.
#[test]
fn an_empty_gauge_does_not_leave_a_bot_standing_in_lava() {
    let t = tables();
    let (mut sim, _) = floor(&t, &starter(&t, "Ignis"), 5, 160);
    let at = sim.artificers()[0].pos;
    for x in at.x - 90..at.x + 50 {
        for y in 196..200 {
            sim.paint_cell(x as u16, y as u16, mat(&t, "Lava"));
        }
    }
    let mut me = sim.artificers()[0];
    me.hover = 0;
    let keys = Footwork::default().keys(&sim, &me, Care::default());
    assert!(
        keys & sim::buttons::RIGHT != 0,
        "the near bank is to the right"
    );
}

/// A jump costs no fuel: with an empty tank a wall between the lava and dry ground is no wall.
#[test]
fn an_empty_gauge_still_jumps_the_wall_out_of_lava() {
    let t = tables();
    let (mut sim, _) = floor(&t, &starter(&t, "Ignis"), 5, 240);
    let at = sim.artificers()[0].pos;
    let mut ev = vec![];
    // Burn the whole tank, and come back down.
    while sim.artificers()[0].hover > 0 || !sim.artificers()[0].grounded {
        let up = sim.artificers()[0].hover > 0 && sim.tick_count() % 10 < 6;
        let buttons = if up { sim::buttons::HOVER } else { 0 };
        sim.tick(
            TickInput {
                buttons,
                ..TickInput::default()
            },
            &mut ev,
        );
    }
    for x in at.x - 40..at.x + 36 {
        for y in 174..200 {
            let wall = !(at.x - 30..at.x + 26).contains(&x);
            if wall || y >= 196 {
                let m = if wall { "Stone" } else { "Lava" };
                sim.paint_cell(x as u16, y as u16, mat(&t, m));
            }
        }
    }
    // The retreat puts some fuel back, so this is the action phase, on foot.
    let (mut feet, mut out) = (Footwork::default(), false);
    for _ in 0..240 {
        let buttons = feet.keys(&sim, &sim.artificers()[0], Care::default());
        sim.tick(
            TickInput {
                buttons,
                ..TickInput::default()
            },
            &mut ev,
        );
        let me = sim.artificers()[0];
        // On top of the wall counts.
        out |= me.grounded && (me.pos.y < at.y - 15 || (me.pos.x - at.x).abs() > 44);
    }
    assert!(out, "still at {:?}", sim.artificers()[0].pos);
}

/// Electric fog hangs around whoever lets it out. Thinking the shot through, Easy takes something
/// else when it could not get out in time, and on its careless turns it still doesn't.
#[test]
fn easy_thinks_twice_before_a_spell_that_mostly_hurts_itself() {
    let t = tables();
    let mut book = starter(&t, "Zephyr");
    let recipes = [
        "gas element:Electricity",
        "gas element:Electricity range_up",
        "gas element:Electricity duration_up",
        "gas element:Electricity size_up",
        "ball",
        "ball straight",
        "ball range_up",
    ];
    for (i, r) in recipes.iter().enumerate() {
        *book.slot_mut(i as u8).unwrap().0 = content::starter::recipe(&t, i, r).unwrap();
    }
    let (mut fog, mut own) = (0, 0);
    for seed in 0..60 {
        let (sim, info) = floor(&t, &book, seed, 64);
        let plan = Bot::new(BotKind::Easy, SeatId(0)).plan(&sim, &info);
        // The rival is to the right: a shot to the left is a wasted turn.
        let Some(Step::Cast { slot, aim, .. }) = plan.steps.last() else {
            continue;
        };
        if (900..2700).contains(aim) {
            continue;
        }
        fog += i32::from(*slot < 4);
        own += play(&sim, &info, &plan)[0];
    }
    // Without the second thought: 558. It walks out of most fog, so it still casts it often.
    assert!(own <= 480, "lost {own} health to itself");
    // Its careless turns are part of the fun.
    assert!(
        fog >= 3 && own >= 60,
        "never blunders: fog {fog}, lost {own}"
    );
}

/// Easy watches its step on most turns and trots off without looking on a few.
#[test]
fn easy_minds_its_feet_on_most_turns_but_not_all() {
    let t = tables();
    let book = starter(&t, "Ignis");
    let careful = (0..100)
        .filter(|seed| {
            let (sim, info) = floor(&t, &book, *seed, 160);
            let plan = Bot::new(BotKind::Easy, SeatId(0)).plan(&sim, &info);
            matches!(
                plan.steps.last(),
                Some(Step::Cast {
                    retreat: Retreat::Dodge(_),
                    ..
                })
            )
        })
        .count();
    assert!((65..=95).contains(&careful), "{careful} of 100");
}

/// About one turn in eight Easy does something pointless, and it looks like something: it strolls
/// about, or lobs a spell away from its rival. Not while it stands in lava.
#[test]
fn easy_wastes_a_turn_now_and_then_but_not_in_lava() {
    let t = tables();
    let book = starter(&t, "Ignis");
    let count = |lava: bool| {
        let (mut left, mut right, mut lobs) = (0, 0, 0);
        for seed in 0..240 {
            let (mut sim, info) = floor(&t, &book, seed, 160);
            let at = sim.artificers()[0].pos;
            if lava {
                for x in at.x - 30..at.x + 30 {
                    sim.paint_cell(x as u16, 199, mat(&t, "Lava"));
                }
            }
            let plan = Bot::new(BotKind::Easy, SeatId(0)).plan(&sim, &info);
            match plan.steps[..] {
                [Step::Walk { dir, px }, .., Step::EndTurn] => {
                    assert!(px >= 40, "seen to move");
                    if dir == Dir::Left {
                        left += 1
                    } else {
                        right += 1
                    }
                }
                // The rival is to the right.
                [Step::Cast { aim, .. }] if (900..2700).contains(&aim) => lobs += 1,
                [Step::EndTurn] => panic!("stood there"),
                _ => {}
            }
        }
        (left, right, lobs)
    };
    let (left, right, lobs) = count(false);
    let all = left + right + lobs;
    assert!((12..=60).contains(&all), "{all} of 240");
    assert!(left > 0 && right > 0 && lobs > 0, "{left} {right} {lobs}");
    assert_eq!(count(true), (0, 0, 0), "it has better things to do");
}

/// [`floor`], where one player has first lost at least 45 health to lava that is gone again.
fn wounded(t: &Arc<Tables>, book: &Spellbook, seed: u64, who: usize) -> (Sim, MatchInfo) {
    let (mut sim, info) = floor(t, book, seed, 160);
    let lava = mat(t, "Lava");
    let at = sim.artificers()[who].pos.x;
    for x in at - 8..at + 8 {
        sim.paint_cell(x as u16, 199, lava);
    }
    let full = hp(&sim, who);
    let mut ev = vec![];
    while hp(&sim, who) > full - 45 {
        sim.tick(TickInput::default(), &mut ev);
        assert!(sim.tick_count() < 20_000, "the lava does not hurt");
    }
    let (w, _) = sim.size();
    let left: Vec<_> = (0..sim.cells().len())
        .filter(|&i| sim.cells()[i].mat == lava)
        .map(|i| (i % usize::from(w), i / usize::from(w)))
        .collect();
    for (x, y) in left {
        sim.paint_cell(x as u16, y as u16, MatId::AIR);
    }
    let turn = sim.turn().turn;
    while sim.turn().turn == turn
        || sim.turn().active_seat != Some(SeatId(0))
        || sim.turn().phase != TurnPhase::Action
    {
        let act = (sim.turn().phase == TurnPhase::Action).then_some(sim::Act::EndTurn);
        sim.tick(
            TickInput {
                act,
                ..TickInput::default()
            },
            &mut ev,
        );
    }
    (sim, info)
}

/// Well ahead, about every third turn of Easy's is wasted. That is for the player who is losing: with
/// less health than its rival it wastes no more than usual.
#[test]
fn easy_shows_off_when_it_is_well_ahead() {
    let t = tables();
    let book = starter(&t, "Ignis");
    let wasted = |who: usize| {
        (0..120)
            .filter(|&seed| {
                let (sim, info) = wounded(&t, &book, seed, who);
                let lead = hp(&sim, 1 - who) - hp(&sim, who);
                assert!((40..120).contains(&lead), "{lead} ahead");
                let plan = Bot::new(BotKind::Easy, SeatId(0)).plan(&sim, &info);
                match plan.steps[..] {
                    [Step::Walk { .. }, .., Step::EndTurn] => true,
                    // The rival is to the right.
                    [Step::Cast { aim, .. }] => (900..2700).contains(&aim),
                    _ => false,
                }
            })
            .count()
    };
    let (ahead, behind) = (wasted(1), wasted(0));
    println!("wasted of 120: {ahead} ahead, {behind} behind");
    assert!((28..=58).contains(&ahead), "{ahead} of 120 when ahead");
    assert!(behind <= 26, "{behind} of 120 when behind");
}

/// A book of one Ball and five spells that draw something at arm's length.
fn mostly_brushes(t: &Tables, first: &str) -> Spellbook {
    let mut book = starter(t, "Ignis");
    let rest = ["Stone", "Ice", "Wood", "Crystal", "BouncyShroom"].map(|m| format!("brush:{m}"));
    for i in 0..7u8 {
        let recipe = match i {
            0 => first,
            _ => rest[usize::from(i - 1) % rest.len()].as_str(),
        };
        *book.slot_mut(i).unwrap().0 = content::starter::recipe(t, usize::from(i), recipe).unwrap();
    }
    book
}

/// Most of Easy's shots into thin air were spells that cannot reach, picked while another could. It
/// takes the other on some turns; drawing an ice wall for no reason stays part of its charm.
#[test]
fn easy_often_takes_a_spell_that_reaches_but_not_always() {
    let t = tables();
    let book = mostly_brushes(&t, "ball");
    let (mut ball, mut casts) = (0, 0);
    for seed in 0..240 {
        let (sim, info) = floor(&t, &book, seed, 200);
        let plan = Bot::new(BotKind::Easy, SeatId(0)).plan(&sim, &info);
        // The rival is to the right: a shot to the left is a wasted turn.
        if let [Step::Cast { slot, aim, .. }] = plan.steps[..]
            && !(900..2700).contains(&aim)
        {
            casts += 1;
            ball += i32::from(slot == 0);
        }
    }
    println!("{ball} of {casts}");
    assert!(casts > 150 && ball < casts * 85 / 100, "{ball} of {casts}");
    assert!(ball > casts * 35 / 100, "{ball} of {casts}");
}

/// With nothing that reaches, Easy walks towards its rival and casts from there on some turns.
#[test]
fn easy_sometimes_walks_closer_when_nothing_reaches() {
    let t = tables();
    let book = mostly_brushes(&t, "brush:Stone");
    let count = |gap: u16| {
        let (mut closer, mut casts) = (0, 0);
        for seed in 0..120 {
            let (sim, info) = floor(&t, &book, seed, gap);
            let plan = Bot::new(BotKind::Easy, SeatId(0)).plan(&sim, &info);
            match plan.steps[..] {
                [Step::Walk { dir, .. }, Step::Cast { .. }] => {
                    assert_eq!(dir, Dir::Right, "towards the rival");
                    closer += 1;
                }
                [Step::Cast { .. }] => casts += 1,
                _ => {}
            }
        }
        println!("gap {gap}: {closer} closer, {casts} from here");
        (closer, casts)
    };
    let (closer, casts) = count(240);
    assert!(
        closer >= 15 && casts >= 40,
        "{closer} closer, {casts} from here"
    );
    assert_eq!(count(40).0, 0, "already there");
}

/// Easy with the starter books against one fixed, badly aiming script. Beginners meet this bot:
/// it should not get stronger, and it should not stop hurting itself.
#[test]
fn easy_stays_beatable_and_still_blunders() {
    let t = tables();
    let books: Vec<_> = content::starter::books(&t).unwrap();
    let levels = content::builtin::levels().unwrap();
    let script = LeagueStrategy::from_json(&serde_json::json!({"near": 0, "lift": 4, "power": 74,
        "close": [1,2,3,4,5,6,7], "far": [1,2,3,4,5,6,7]}))
    .unwrap();
    let duel = |n: usize| {
        let (_, level) = &levels[n % levels.len()];
        let mut init = MatchInit::duel(700 + n as u64, &t);
        init.level = level.to_sim();
        init.config.gravity = level.meta.gravity().unwrap();
        init.config.wind = level.meta.wind();
        let easy = n % 2;
        init.seats[easy].spellbook = books[n / 2 % books.len()].0.clone();
        init.seats[1 - easy].spellbook = books[(n / 2 + 1) % books.len()].0.clone();
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let info = MatchInfo::from_init(&init);
        let seat = SeatId(easy as u8);
        let mut bot = Controller::new(seat);
        let mut rival = LeaguePilot::new(SeatId(1 - easy as u8));
        let mut ev = vec![];
        // From Easy's own spells: to itself, and to its rival.
        let mut blasts = [0; 2];
        loop {
            let input = match sim.needs() {
                Needs::Finished(_) => return (sim.turn().turn, blasts),
                Needs::Input(s) if s == seat => {
                    if bot.wants_plan(&sim) {
                        bot.set_plan(&sim, &Bot::new(BotKind::Easy, seat).plan(&sim, &info));
                    }
                    bot.input(&sim, &info)
                }
                Needs::Input(_) => rival.input(&sim, &info, &script),
                _ => TickInput::default(),
            };
            sim.tick(input, &mut ev);
            for e in ev.drain(..) {
                if let SimEvent::Damage {
                    artificer,
                    amount,
                    by: Some(by),
                    cause: DamageCause::Hit | DamageCause::Blast | DamageCause::Arc,
                    ..
                } = e
                    && by == seat
                {
                    let whose = usize::from(usize::from(artificer.0) != easy);
                    blasts[whose] += u32::from(amount);
                }
            }
        }
    };
    // With 24 duels the luck of the draw is larger than the difference this looks for: blocks of 24
    // came to 97 to 151 dealt, and to 125 to 257 for a bot that is too strong. Blocks of 72 came to
    // 115 to 137, and to 165 to 183.
    let n = 72;
    let results: Vec<(u32, [u32; 2])> = std::thread::scope(|s| {
        let jobs: Vec<_> = (0..4)
            .map(|k| {
                let duel = &duel;
                s.spawn(move || (k..n).step_by(4).map(duel).collect::<Vec<_>>())
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    });
    let turns = results.iter().map(|r| r.0).sum::<u32>() / 2;
    let [own, dealt] = [0, 1].map(|i| 100 * results.iter().map(|r| r.1[i]).sum::<u32>() / turns);
    // Per hundred turns over 240 duels on SIM 40: 78 to itself and 124 to its rival. Before it took
    // spells that reach 67 and 76; with those always, a steady hand, no wasted turns and no careless
    // ones, 83 and 182.
    println!("Easy per hundred turns: {own} to itself, {dealt} to its rival");
    // With the full books it is 48 to itself and 119 to its rival: the books changed
    // and the bot did not. The floor is for a bot that stops blundering. Its duels
    // against the beginner stand-in are being repeated with the new books.
    assert!((35..=135).contains(&own), "{own} to itself");
    assert!((40..=150).contains(&dealt), "{dealt} to its rival");
}

/// The low ray of a level exploding Fan ends right beside its caster, and that blast sets off the
/// others. Easy looks at every ray and takes something else, except when it is careless or its aim slips.
#[test]
fn easy_does_not_blow_its_fan_up_at_its_own_feet() {
    let t = tables();
    let mut book = starter(&t, "Ignis");
    for i in 0..7 {
        let fan = "ball straight explosive split split";
        let recipe = if i == 0 { fan } else { "brush:Stone" };
        *book.slot_mut(i).unwrap().0 =
            content::starter::recipe(&t, usize::from(i), recipe).unwrap();
    }
    let (mut turns, mut wasted) = (0, 0);
    for seed in 1..=20 {
        for gap in [90, 130, 170, 210] {
            let (sim, info) = floor(&t, &book, seed, gap);
            let plan = Bot::new(BotKind::Easy, SeatId(0)).plan(&sim, &info);
            turns += 1;
            if matches!(plan.steps[..], [Step::Cast { slot: 0, .. }]) {
                wasted += i32::from(play(&sim, &info, &plan)[1] == 0);
            }
        }
    }
    eprintln!("Fans, {wasted} for nothing in {turns} turns");
    assert!(wasted * 100 <= 25 * turns, "{wasted} Fans hurt nobody");
}

/// An electric cloud hurts whoever stands in it, its caster too. Tactical steps back and up in a Live Trial, which
/// spares it most of what the same casts take from a bot that stays where it is.
#[test]
fn tactical_gets_clear_of_its_own_electric_cloud_in_a_live_trial() {
    let (casts, own, dealt) = clouds_in_a_live_trial(false);
    let (_, rooted, _) = clouds_in_a_live_trial(true);
    println!("{casts} clouds dealt {dealt} and took {own}, from a rooted caster {rooted}");
    assert!(casts >= 4 && dealt >= 60, "{casts} casts dealt {dealt}");
    assert!(own * 3 <= rooted * 2, "{own} of {rooted}");
}

/// Casts, health the caster lost and its rival lost.
fn clouds_in_a_live_trial(rooted: bool) -> (u32, u16, u16) {
    let t = tables();
    let (mut casts, mut own, mut dealt) = (0, 0, 0);
    for (seed, gap) in [(1, 70u16), (2, 80), (3, 90), (4, 100)] {
        let mut init = MatchInit::duel(seed, &t);
        init.config.mode = sim::MatchMode::Live;
        init.config.wind = WindPreset::Calm;
        init.level = Level::flat(512, 288);
        init.level.spawns = vec![(240, 199), (240 + gap, 199)];
        for (y, row) in init.level.cells.chunks_mut(512).enumerate() {
            row.fill(if y >= 200 {
                mat(&t, "Stone")
            } else {
                MatId::AIR
            });
        }
        // Electric fog and nothing else that reaches.
        for s in &mut init.seats {
            for i in 0..7 {
                let recipe = if i == 0 {
                    "gas element:Electricity"
                } else {
                    "brush:Stone"
                };
                *s.spellbook.slot_mut(i).unwrap().0 =
                    content::starter::recipe(&t, usize::from(i), recipe).unwrap();
            }
        }
        let info = MatchInfo::from_init(&init);
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let mut bot = LiveBot::new(BotKind::Tactical, SeatId(0));
        let mut ev = vec![];
        // Nobody casts in the first four seconds.
        for _ in 0..840 {
            let mut input = bot.input(&sim, &info);
            if rooted {
                input.buttons = 0;
            }
            let me = sim.artificers()[0];
            let brine = sim.gas_snapshot().map_or(0, |g| {
                let (gw, _) = sim.size();
                let _ = gw;
                agent::footwork::brine_at(&g, sim.size(), &me)
            });
            if !rooted && (sim.tick_count() % 8 == 0 || input.act.is_some()) {
                println!("T{seed} {} x{} y{} v{},{} f{} {} keys{:03b} hp{} brine{brine} act{}", sim.tick_count(), me.pos.x, me.pos.y, me.vx, me.vy, me.hover, if me.grounded { 'G' } else { '-' }, input.buttons, me.hp, input.act.is_some());
            }
            sim.tick_multi(&[input, TickInput::default()], &mut ev);
            for e in ev.drain(..) {
                match e {
                    SimEvent::Cast { slot: 0, .. } => casts += 1,
                    // Its mist and the pulse in it alike.
                    SimEvent::Damage {
                        artificer, amount, ..
                    } if artificer.0 == 0 => own += amount,
                    SimEvent::Damage {
                        artificer, amount, ..
                    } if artificer.0 == 1 => dealt += amount,
                    _ => {}
                }
            }
        }
    }
    (casts, own, dealt)
}
