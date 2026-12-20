//! One frozen round of the local spell league. See playtests/league/README.md.
use serde_json::{Value, json};
use sim::{MatchInit, ModuleRef, Needs, Outcome, Sim, Spellbook, Tables, TickInput};
use std::sync::Arc;

struct Entry {
    book: Spellbook,
    script: agent::LeagueStrategy,
}

fn parse(t: &Tables, v: &Value) -> Entry {
    let mut book = t.default_spellbook.clone();
    book.name = v["name"].as_str().expect("name").to_owned();
    let recipes = v["spells"].as_array().expect("spells");
    assert_eq!(recipes.len(), 7);
    for (i, recipe) in recipes.iter().enumerate() {
        let spell = book.slot_mut(i as u8).unwrap().0;
        spell.0.clear();
        let recipe = recipe.as_str().unwrap();
        for token in recipe.split_whitespace() {
            let (id, mat) = token
                .split_once(':')
                .map_or((token, None), |(a, b)| (a, Some(b)));
            let module = t
                .modules
                .iter()
                .position(|m| m.id == id)
                .unwrap_or_else(|| panic!("unknown {id}")) as u8;
            let material = mat.map(|s| {
                sim::MatId(
                    t.materials
                        .iter()
                        .position(|m| m.name == s)
                        .expect("material") as u8,
                )
            });
            spell.0.push(ModuleRef { module, material });
        }
        assert!(sim::uses_emitters(t, &spell.0));
    }
    sim::validate_spellbook(t, &book).unwrap_or_else(|e| panic!("{}: {e:?}", book.name));
    Entry {
        book,
        script: agent::LeagueStrategy::from_json(v).expect("invalid league strategy"),
    }
}

fn duel(t: &Arc<Tables>, map: &str, level: &sim::Level, seed: u64, players: [&Entry; 2]) -> Value {
    let mut init = MatchInit::duel(seed, t);
    init.level = level.clone();
    for (seat, entry) in init.seats.iter_mut().zip(players) {
        seat.spellbook = entry.book.clone();
    }
    let mut sim = Sim::new(t.clone(), &init).expect("valid duel");
    let terrain = |s: &Sim| {
        s.cells()
            .iter()
            .filter(|c| t.mat(c.mat).is_some_and(|m| m.phase == sim::Phase::Solid))
            .count()
    };
    let before = terrain(&sim);
    let mut casts = [[0u32; 7]; 2];
    let mut damage = [[0u32; 7]; 2];
    let mut denied = 0;
    let mut events = Vec::new();
    let mut last = [None; 2];
    let winner = loop {
        assert!(sim.tick_count() < 100_000, "stalled duel {seed} {map}");
        let input = match sim.needs() {
            Needs::Input(seat) => {
                let p = players[usize::from(seat.0)];
                p.script.input(&sim, &p.book)
            }
            Needs::Nothing => TickInput::default(),
            Needs::Finished(Outcome::Win(team)) => break Some(team.0),
            Needs::Finished(Outcome::Draw) => break None,
            Needs::All => unreachable!(),
        };
        events.clear();
        sim.tick(input, &mut events);
        for ev in &events {
            match *ev {
                sim::SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    let i = usize::from(artificer.0);
                    casts[i][usize::from(slot)] += 1;
                    last[i] = Some(usize::from(slot));
                }
                sim::SimEvent::Damage {
                    artificer,
                    by: Some(seat),
                    amount,
                    ..
                } if seat.0 != artificer.0 => {
                    let i = usize::from(seat.0);
                    if let Some(j) = last[i] {
                        damage[i][j] += u32::from(amount);
                    }
                }
                sim::SimEvent::InputRejected { .. } => denied += 1,
                _ => {}
            }
        }
    };
    json!({"map":map,"seed":seed,"seats":players.map(|p|&p.book.name),"winner":winner,"turns":sim.turn().turn+1,
        "ticks":sim.tick_count(),"hash":format!("{:016x}",sim.state_hash()),"casts":casts,"damage":damage,"denied":denied,
        "solid_loss_pct":100*before.saturating_sub(terrain(&sim))/before.max(1)})
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let entrants: Vec<Value> = serde_json::from_slice(&std::fs::read(&args[1]).unwrap()).unwrap();
    let round: u64 = args[2].parse().unwrap();
    let repeats: usize = args[3].parse().unwrap();
    let (t, _) = harness::play::content().unwrap();
    let entries: Vec<_> = entrants.iter().map(|v| parse(&t, v)).collect();
    let levels = content::builtin::levels().unwrap();
    println!(
        "{}",
        json!({"sim":sim::SIM_VERSION,"content":format!("{:016x}",t.content_hash),
        "round":round,"books":entries.iter().map(|e|json!({"name":e.book.name,"points":sim::book_points(&t,&e.book),"code":content::spellbook_code(&e.book)})).collect::<Vec<_>>()})
    );
    let mut jobs = Vec::new();
    for i in 0..entries.len() {
        for j in 0..i {
            for k in 0..repeats {
                let seed = round * 10000 + jobs.len() as u64 / 2;
                let map = (seed as usize + k * 2) % levels.len();
                jobs.extend([(map, seed, [i, j]), (map, seed, [j, i])]);
            }
        }
    }
    // Fixed output order regardless of wall clock and worker count.
    for batch in jobs.chunks(4) {
        std::thread::scope(|scope| {
            let results: Vec<_> = batch
                .iter()
                .map(|&(map, seed, pair)| {
                    let (name, level) = &levels[map];
                    let players = pair.map(|i| &entries[i]);
                    let t = &t;
                    scope.spawn(move || duel(t, name, &level.to_sim(), seed, players))
                })
                .collect();
            for job in results {
                println!("{}", job.join().unwrap());
            }
        });
    }
}
