//! Paired choice probes. Only the slot order differs between partners.
use agent::{BotKind, LiveBot, MatchInfo};
use sim::{Act, Level, MatId, MatchInit, MatchMode, SeatId, Sim, Tables, TickInput, WindPreset};
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mist {
    Dry,
    Target,
    Both,
    Original,
}

fn stage(seed: u64, recipes: &[&str], fog: Mist) -> (Sim, MatchInfo) {
    stage_at(seed, recipes, fog, 100)
}
fn stage_at(seed: u64, recipes: &[&str], fog: Mist, gap: u16) -> (Sim, MatchInfo) {
    static T: OnceLock<Arc<Tables>> = OnceLock::new();
    let t = T.get_or_init(|| {
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())
    });
    let mut init = MatchInit::duel(seed, t);
    init.config.mode = MatchMode::Live;
    init.config.wind = WindPreset::Calm;
    init.config.hp = 5000;
    init.level = Level::flat(512, 256);
    init.level.spawns = vec![(100, 199), (100 + gap, 199)];
    let stone = MatId(t.materials.iter().position(|m| m.name == "Stone").unwrap() as u8);
    init.level.cells[512 * 200..].fill(stone);
    let book = &mut init.seats[0].spellbook;
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    for (i, r) in recipes.iter().enumerate() {
        *book.slot_mut(i as u8).unwrap().0 = content::starter::recipe(t, i, r).unwrap();
    }
    if fog != Mist::Dry {
        let recipe = if fog == Mist::Target {
            "gas phase_step phase_step element:Electricity"
        } else {
            "gas element:Electricity"
        };
        book.spells[2] = content::starter::recipe(t, 2, recipe).unwrap();
    }
    sim::validate_spellbook(t, book).unwrap();
    if fog == Mist::Both {
        init.seats[1].spellbook = init.seats[0].spellbook.clone();
    }
    let info = MatchInfo::from_init(&init);
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut events = vec![];
    for tick in 0..240 {
        let mut input = TickInput::default();
        let mut other = TickInput::default();
        if fog != Mist::Dry && tick == 175 {
            input.aim = if fog == Mist::Target {
                0
            } else {
                agent::angle_from_decideg(-150)
            };
            input.act = Some(Act::Cast { slot: 2, power: 50 });
            if fog == Mist::Both {
                other = input;
                other.aim = agent::angle_from_decideg(1950);
            }
        }
        events.clear();
        sim.tick_multi(&[input, other], &mut events);
    }
    if fog != Mist::Dry {
        let gas = sim.gas_snapshot().expect("plume");
        let wet: Vec<_> = sim
            .artificers()
            .iter()
            .map(|a| {
                let col = a.pos.x * 64 / 512;
                [-7, 0, 6]
                    .into_iter()
                    .map(|d| {
                        let row = (a.pos.y + d) * 36 / 256;
                        gas.brine[(row * 64 + col) as usize]
                    })
                    .max()
                    .unwrap()
            })
            .collect();
        if seed == 0 {
            println!("{fog:?}: caster and foe mist density {wet:?}");
        }
        if fog != Mist::Original {
            assert_eq!(wet[0] >= 350, fog == Mist::Both, "{fog:?}: {wet:?}");
            assert!(wet[1] >= 350, "{fog:?}: {wet:?}");
        }
    }
    (sim, info)
}

const KINDS: [BotKind; 2] = [BotKind::Easy, BotKind::Tactical];

fn pick(sim: &Sim, info: &MatchInfo, kind: BotKind) -> u8 {
    let input = LiveBot::new(kind, SeatId(0)).input(sim, info);
    let Act::Cast { slot, .. } = input.act.expect("clear shot") else {
        panic!("not a spell")
    };
    slot
}

#[test]
fn equal_ball_shots_vary_but_replay_exactly() {
    let mut seen = [0u8; 2];
    for seed in 0..32 {
        let (sim, info) = stage(
            seed,
            &[
                "ball element:Acid",
                "ball element:Fire",
                "ball element:Ice",
                "ball element:Water",
                "ball element:Snow",
                "ball element:Oil",
                "ball element:Electricity",
            ],
            Mist::Dry,
        );
        for (i, kind) in KINDS.into_iter().enumerate() {
            let slot = pick(&sim, &info, kind);
            assert_eq!(slot, pick(&sim, &info, kind));
            seen[i] |= 1 << slot;
        }
    }
    for mask in seen {
        assert!(mask.count_ones() >= 5, "{mask:b}");
    }
}

fn choices(a: &str, b: &str, fog: Mist) -> [u32; 2] {
    let mut prefer = [0; 2];
    for seed in 0..24 {
        for reverse in [false, true] {
            let recipes = if reverse { [b, a] } else { [a, b] };
            let (sim, info) = stage(seed, &recipes, fog);
            for (i, kind) in KINDS.into_iter().enumerate() {
                prefer[i] += u32::from(pick(&sim, &info, kind) == u8::from(reverse));
            }
        }
    }
    prefer
}

#[test]
fn a_second_kind_is_worth_more_than_repeating_the_first() {
    let wins = choices(
        "ball on_impact liquid:Acid liquid:Lava",
        "ball on_impact liquid:Lava liquid:Lava",
        Mist::Dry,
    );
    println!("mixed choices out of 48: {wins:?}");
    for n in wins {
        assert!(n > 30, "{n}/48");
    }
}

#[test]
fn a_paid_bolt_is_worth_more_when_the_target_stands_in_mist() {
    let dry = choices("line element:Electricity", "line element:Acid", Mist::Dry);
    let _ = stage(
        0,
        &["line element:Electricity", "line element:Acid"],
        Mist::Original,
    );
    let mist = choices(
        "line element:Electricity",
        "line element:Acid",
        Mist::Target,
    );
    let both = choices("line element:Electricity", "line element:Acid", Mist::Both);
    // Swapping two slots reverses the dice; with no bonus this splits evenly.
    assert_eq!(both, dry);
    println!("lightning choices out of 48: dry {dry:?}, mist {mist:?}");
    for i in 0..2 {
        assert!((20..=28).contains(&dry[i]));
        assert!(mist[i] >= 44, "{mist:?}");
    }
}

#[test]
fn bringing_back_the_last_spell_is_less_likely_than_switching() {
    let mut repeats = [0; 2];
    for seed in 0..24 {
        let (mut sim, info) = stage(seed, &["ball element:Water", "ball element:Ice"], Mist::Dry);
        let mut bots = KINDS.map(|k| LiveBot::new(k, SeatId(0)));
        let first = bots.each_mut().map(|b| b.input(&sim, &info).act);
        // Pass one cooldown without changing either launch position.
        let mut events = vec![];
        for _ in 0..72 {
            events.clear();
            sim.tick_multi(&[TickInput::default(); 2], &mut events);
        }
        for (i, b) in bots.iter_mut().enumerate() {
            let slot = |a: Option<Act>| match a {
                Some(Act::Cast { slot, .. }) => slot,
                _ => panic!("expected a cast"),
            };
            repeats[i] += u32::from(slot(first[i]) == slot(b.input(&sim, &info).act));
        }
    }
    for count in repeats {
        assert!(count < 9, "{count} repeats out of 24");
    }
}

// Six short fans take more than one preview budget. For every
// location of the longer ray, the search must find it within one rotation.
#[test]
fn tactical_reaches_the_only_viable_slot() {
    for seed in 0..14 {
        let mut recipes = ["ball split split split"; 7];
        let index = seed as usize % 7;
        recipes[index] = "ball straight range_up";
        let (mut sim, info) = stage_at(seed, &recipes, Mist::Dry, 300);
        let mut bot = LiveBot::new(BotKind::Tactical, SeatId(0));
        let mut events = vec![];
        let mut fired = None;
        for _ in 0..70 {
            if let Some(Act::Cast { slot, .. }) = bot.input(&sim, &info).act {
                fired = Some(usize::from(slot));
                break;
            }
            events.clear();
            sim.tick_multi(&[TickInput::default(); 2], &mut events);
        }
        assert_eq!(fired, Some(index));
    }
}
