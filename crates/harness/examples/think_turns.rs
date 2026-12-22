//! What a Tactical Bot loses when it has little time. On fixed positions, one that thinks in
//! pieces, so many a tick, and one with all the time it wants play the same turn, and the damage
//! is compared.
//!
//! ```sh
//! cargo run --release -p harness --example think_turns -- 40 5 7 20 44   # seed, turns, pieces a tick...
//! ```
//! A piece takes about 0.15 ms in a desktop browser. A page that gives the bot 8 ms of every
//! 60th of a second thus manages about 50 a tick, and one with a phone's processor about a quarter.
use agent::{Bot, BotKind, Controller, MatchInfo, Mind, TurnPlan};
use sim::{Act, MatchConfig, Needs, SeatId, Sim, TeamId, TickInput, TurnPhase, buttons};
use std::sync::Arc;

/// SplitMix64.
fn dice(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn hp(sim: &Sim) -> [i64; 2] {
    let mut hp = [0; 2];
    for a in sim.artificers().iter().filter(|a| a.alive) {
        hp[usize::from(a.team.0)] = i64::from(a.hp);
    }
    hp
}

#[derive(Default)]
struct Tally {
    waits: Vec<u32>,
    pieces: Vec<u64>,
    /// Percent of them done when the turn began.
    early: Vec<u64>,
    dealt: i64,
    own: i64,
    kos: u32,
    own_kos: u32,
    casts: u32,
}

impl Tally {
    /// Plays `plan` from `sim` to the end of the turn.
    fn play(&mut self, mut sim: Sim, info: &MatchInfo, seat: SeatId, plan: &TurnPlan) {
        let (was, turn, mut ev) = (hp(&sim), sim.turn().turn, vec![]);
        let mut ctl = Controller::new(seat);
        ctl.set_plan(&sim, plan);
        while sim.turn().turn == turn && !matches!(sim.needs(), Needs::Finished(_)) {
            let input = match sim.needs() {
                Needs::Input(_) => ctl.input(&sim, info),
                _ => TickInput::default(),
            };
            sim.tick(input, &mut ev);
            ctl.observe(&ev);
            self.casts += ev
                .iter()
                .filter(|e| matches!(e, sim::SimEvent::Cast { .. }))
                .count() as u32;
            ev.clear();
        }
        let (now, me) = (hp(&sim), usize::from(seat.0));
        self.dealt += was[1 - me] - now[1 - me];
        self.own += was[me] - now[me];
        self.kos += u32::from(now[1 - me] == 0);
        self.own_kos += u32::from(now[me] == 0);
    }

    fn show(&mut self, what: &str) {
        self.waits.sort_unstable();
        self.pieces.sort_unstable();
        self.early.sort_unstable();
        let (n, w) = (self.waits.len(), &self.waits);
        println!(
            "{what} turns {n} wait_p50 {} wait_p90 {} capped {} pieces_p50 {} early_p50 {} dealt {} own {} kos {} own_kos {} casts {}",
            w[n / 2],
            w[n * 9 / 10],
            w.iter()
                .filter(|w| **w >= agent::think::PATIENCE_TICKS)
                .count(),
            self.pieces[n / 2],
            self.early[n / 2],
            self.dealt,
            self.own,
            self.kos,
            self.own_kos,
            self.casts
        );
    }
}

fn main() {
    let args: Vec<u64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let (base, turns, speeds) = (args[0], args[1] as u32, &args[2..]);
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let books: Vec<_> = content::starter::books(&t).unwrap();
    let levels = content::builtin::levels().unwrap();
    let mut tallies: Vec<Tally> = (0..=speeds.len()).map(|_| Tally::default()).collect();
    for (n, (_, level)) in levels.iter().enumerate() {
        let seed = base + n as u64;
        let mut config = MatchConfig::duel();
        config.gravity = level.meta.gravity().unwrap();
        config.wind = level.meta.wind();
        let seats: Vec<_> = (0..2)
            .map(|i| content::LocalSeat {
                team: TeamId(i),
                spellbook: books[(seed as usize + usize::from(i)) % books.len()]
                    .0
                    .clone(),
                skin: None,
            })
            .collect();
        let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
        let init = content::resolve(&start, &blobs, &t).unwrap();
        let info = MatchInfo::from_init(&init);
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let (mut luck, mut ev, mut seen) = (seed, vec![], None);
        while !matches!(sim.needs(), Needs::Finished(_)) && sim.turn().turn < turns {
            let turn = sim.turn();
            // Puppets with fixed luck play the match. The bots start where nobody has a say.
            if sim.needs() == Needs::Nothing && seen != Some((turn.turn, turn.phase)) {
                let first =
                    seen.is_none_or(|(_, p)| p == TurnPhase::Retreat || p == TurnPhase::Action);
                if first {
                    compare(&sim, &info, speeds, &mut tallies);
                }
            }
            seen = Some((turn.turn, turn.phase));
            let mut input = TickInput::default();
            if let Needs::Input(_) = sim.needs() {
                let roll = dice(&mut luck);
                input = TickInput {
                    buttons: [buttons::LEFT, buttons::RIGHT, buttons::HOVER, 0]
                        [((u64::from(sim.tick_count()) / 30 + seed) % 4) as usize],
                    aim: agent::angle_from_decideg((dice(&mut luck) % 1800) as i32),
                    act: roll.is_multiple_of(90).then_some(Act::Cast {
                        slot: (roll / 90 % 7) as u8,
                        power: 50 + (roll / 700 % 51) as u8,
                    }),
                };
            }
            sim.tick(input, &mut ev);
            ev.clear();
        }
    }
    for (k, tally) in tallies.iter_mut().enumerate() {
        tally.show(
            &k.checked_sub(1)
                .map_or("unhurried".into(), |k| speeds[k].to_string()),
        );
    }
}

/// The next turn, by each bot. `sim` takes no input now.
fn compare(sim: &Sim, info: &MatchInfo, speeds: &[u64], tallies: &mut [Tally]) {
    for (k, tally) in tallies.iter_mut().enumerate() {
        let pieces = k.checked_sub(1).map_or(u64::MAX, |k| speeds[k]);
        let mut sim = sim.clone();
        let bots = [0, 1]
            .map(|s| Bot::new(BotKind::Tactical, SeatId(s)))
            .to_vec();
        let mut mind = Mind::new(bots, &sim, info).unwrap();
        let (mut ev, mut waited, mut used, mut early) = (vec![], 0, 0, None);
        loop {
            if let Needs::Finished(_) = sim.needs() {
                break;
            }
            if let Needs::Input(seat) = sim.needs() {
                let early = *early.get_or_insert(used);
                if let Some(plan) = mind.decide(&mut sim) {
                    tally.waits.push(waited);
                    tally.pieces.push(used);
                    tally.early.push(early * 100 / used.max(1));
                    tally.play(sim, info, seat, &plan);
                    break;
                }
                waited += 1;
            }
            sim.tick(TickInput::default(), &mut ev);
            ev.clear();
            let mut left = pieces;
            mind.work(|| {
                left -= 1;
                used += 1;
                left > 0
            });
        }
    }
}
