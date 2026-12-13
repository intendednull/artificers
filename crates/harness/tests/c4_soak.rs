//! C4 100-match bot soak: win/draw/turn stats, invariant checks (INV-1/4/5/6/7/8), and
//! chain-blast / instant-kill keg telemetry for Neon's no-cap evaluation
//! (docs/handoff/playtest-iter-1.md).
//!
//! Run with:
//! `cargo test -p harness --test c4_soak -- --ignored --nocapture`

use std::time::Instant;

use agent::BotKind::{Easy, Tactical};
use harness::play::{MatchSpec, SeatKind, run};
use sim::{DamageKind, Outcome, SimEvent};

const BOOKS: [&str; 4] = ["Ignis", "Volta", "Vial", "Geoclast"];

#[derive(Debug)]
struct BigBlastTurn {
    map: &'static str,
    seed: u64,
    turn: u32,
    artificer: u8,
    start_hp: u16,
    explosions: u32,
    blast_dmg: u32,
    total_dmg: u32,
    ko: bool,
}

#[test]
#[ignore = "100-match C4 bot soak; run explicitly with -- --ignored --nocapture"]
fn c4_100_match_bot_soak() {
    let t0 = Instant::now();
    let maps = ["drowned_apothecary", "gallows_bridges"];

    let mut total_matches = 0u32;
    let mut wins = [0u32; 2];
    let mut draws = 0u32;
    let mut map_wins = [[0u32; 2]; 2];
    let mut map_draws = [0u32; 2];
    let mut turns_list: Vec<u32> = Vec::new();
    let mut map_turns: [Vec<u32>; 2] = [Vec::new(), Vec::new()];
    let mut total_ticks = 0u64;
    let mut total_explosions = 0u64;
    let mut multi_explosion_turns = 0u64;
    let mut max_turn_explosions = 0u32;
    let mut max_turn_blast_dmg = 0u32;
    let mut big_blast_turns: Vec<BigBlastTurn> = Vec::new();
    let mut instant_kill_kegs: Vec<BigBlastTurn> = Vec::new();
    let mut full_hp_one_turn_kos = 0u32;

    // Per-book telemetry (Ignis, Volta, Vial, Geoclast): matches, wins, draws, casts per slot 0..7.
    let mut book_matches = [0u32; 4];
    let mut book_wins = [0u32; 4];
    let mut book_draws = [0u32; 4];
    let mut book_slot_casts = [[0u32; sim::SLOTS]; 4];

    for (mi, &map) in maps.iter().enumerate() {
        for k in 0..50u64 {
            let seed = 1000 + (mi as u64) * 100 + k;
            let (p1, p2) = if k < 25 {
                (SeatKind::Bot(Tactical), SeatKind::Bot(Tactical))
            } else {
                (SeatKind::Bot(Tactical), SeatKind::Bot(Easy))
            };
            let b1_idx = (k as usize) % BOOKS.len();
            let b2_idx = ((k as usize) + 1 + (k as usize / 3)) % BOOKS.len();
            let b1 = BOOKS[b1_idx];
            let b2 = BOOKS[b2_idx];
            let seat_books = [b1_idx, b2_idx];
            book_matches[b1_idx] += 1;
            book_matches[b2_idx] += 1;
            let mut spec = MatchSpec::duel(map, seed, p1, p2);
            spec.books = vec![Some(b1.into()), Some(b2.into())];

            let mut cur_turn = u32::MAX;
            let mut turn_explosions = 0u32;
            let mut start_hp = [120u16; 2];
            let mut turn_blast_dmg = [0u32; 2];
            let mut turn_total_dmg = [0u32; 2];
            let mut turn_ko = [false; 2];

            let flush_turn = |turn: u32,
                              turn_explosions: u32,
                              start_hp: [u16; 2],
                              turn_blast_dmg: [u32; 2],
                              turn_total_dmg: [u32; 2],
                              turn_ko: [bool; 2],
                              multi_explosion_turns: &mut u64,
                              max_turn_explosions: &mut u32,
                              max_turn_blast_dmg: &mut u32,
                              big_blast_turns: &mut Vec<BigBlastTurn>,
                              instant_kill_kegs: &mut Vec<BigBlastTurn>,
                              full_hp_one_turn_kos: &mut u32| {
                if turn == u32::MAX {
                    return;
                }
                if turn_explosions >= 2 {
                    *multi_explosion_turns += 1;
                }
                *max_turn_explosions = (*max_turn_explosions).max(turn_explosions);
                for w in 0..2 {
                    *max_turn_blast_dmg = (*max_turn_blast_dmg).max(turn_blast_dmg[w]);
                    if turn_ko[w] && start_hp[w] == 120 {
                        *full_hp_one_turn_kos += 1;
                    }
                    let is_keg_ik = turn_explosions >= 2
                        && turn_ko[w]
                        && start_hp[w] == 120
                        && turn_blast_dmg[w] >= 40;
                    if is_keg_ik {
                        instant_kill_kegs.push(BigBlastTurn {
                            map,
                            seed,
                            turn,
                            artificer: w as u8,
                            start_hp: start_hp[w],
                            explosions: turn_explosions,
                            blast_dmg: turn_blast_dmg[w],
                            total_dmg: turn_total_dmg[w],
                            ko: turn_ko[w],
                        });
                    }
                    if turn_explosions >= 2
                        && (turn_blast_dmg[w] >= 50 || (turn_ko[w] && turn_blast_dmg[w] >= 30))
                    {
                        big_blast_turns.push(BigBlastTurn {
                            map,
                            seed,
                            turn,
                            artificer: w as u8,
                            start_hp: start_hp[w],
                            explosions: turn_explosions,
                            blast_dmg: turn_blast_dmg[w],
                            total_dmg: turn_total_dmg[w],
                            ko: turn_ko[w],
                        });
                    }
                }
            };

            let r = run(&spec, |sim, ev, _| {
                if let Err(e) = sim.check_actors() {
                    panic!("{map} seed {seed} tick {}: INV-5/6/8 {e}", sim.tick_count());
                }
                let t = sim.turn().turn;
                if t != cur_turn {
                    if let Err(v) = sim.check_cells() {
                        panic!("{map} seed {seed} tick {}: INV-4 {v:?}", sim.tick_count());
                    }
                    flush_turn(
                        cur_turn,
                        turn_explosions,
                        start_hp,
                        turn_blast_dmg,
                        turn_total_dmg,
                        turn_ko,
                        &mut multi_explosion_turns,
                        &mut max_turn_explosions,
                        &mut max_turn_blast_dmg,
                        &mut big_blast_turns,
                        &mut instant_kill_kegs,
                        &mut full_hp_one_turn_kos,
                    );
                    cur_turn = t;
                    turn_explosions = 0;
                    let wz = sim.artificers();
                    start_hp = [wz[0].hp, wz[1].hp];
                    turn_blast_dmg = [0; 2];
                    turn_total_dmg = [0; 2];
                    turn_ko = [false; 2];
                }
                for e in ev {
                    match *e {
                        SimEvent::Cast {
                            artificer, slot, ..
                        } => {
                            let wi = usize::from(artificer.0);
                            if wi < 2 && usize::from(slot) < sim::SLOTS {
                                book_slot_casts[seat_books[wi]][usize::from(slot)] += 1;
                            }
                        }
                        SimEvent::Explosion { .. } => {
                            turn_explosions += 1;
                            total_explosions += 1;
                        }
                        SimEvent::Damage {
                            artificer,
                            amount,
                            kind,
                            ..
                        } => {
                            let wi = usize::from(artificer.0);
                            if wi < 2 {
                                turn_total_dmg[wi] += u32::from(amount);
                                if kind == DamageKind::Blast {
                                    turn_blast_dmg[wi] += u32::from(amount);
                                }
                            }
                        }
                        SimEvent::Knockout { artificer, .. } => {
                            let wi = usize::from(artificer.0);
                            if wi < 2 {
                                turn_ko[wi] = true;
                            }
                        }
                        _ => {}
                    }
                }
                true
            })
            .unwrap_or_else(|e| panic!("{map} seed {seed}: {e}"));

            flush_turn(
                cur_turn,
                turn_explosions,
                start_hp,
                turn_blast_dmg,
                turn_total_dmg,
                turn_ko,
                &mut multi_explosion_turns,
                &mut max_turn_explosions,
                &mut max_turn_blast_dmg,
                &mut big_blast_turns,
                &mut instant_kill_kegs,
                &mut full_hp_one_turn_kos,
            );

            let outcome = r
                .outcome
                .unwrap_or_else(|| panic!("{map} seed {seed}: no result after {} ticks", r.ticks));
            assert!(r.replay_matches, "{map} seed {seed}: INV-1 replay diverged");
            assert_eq!(
                r.trail.len() as u32,
                r.turns,
                "{map} seed {seed}: one hash per turn"
            );
            for (i, s) in r.seats.iter().enumerate() {
                assert_eq!(s.rejected_inputs, 0, "{map} seed {seed} seat {i}: {s:?}");
                assert_eq!(s.failed_steps, 0, "{map} seed {seed} seat {i}: {s:?}");
            }

            total_matches += 1;
            total_ticks += u64::from(r.ticks);
            turns_list.push(r.turns);
            map_turns[mi].push(r.turns);
            match outcome {
                Outcome::Win(team) => {
                    let ti = usize::from(team.0);
                    wins[ti] += 1;
                    map_wins[mi][ti] += 1;
                    if ti < 2 {
                        book_wins[seat_books[ti]] += 1;
                    }
                }
                Outcome::Draw => {
                    draws += 1;
                    map_draws[mi] += 1;
                    book_draws[b1_idx] += 1;
                    book_draws[b2_idx] += 1;
                }
            }
        }
    }

    turns_list.sort_unstable();
    let mean_turns = turns_list.iter().sum::<u32>() as f64 / turns_list.len() as f64;
    let p50_turns = turns_list[turns_list.len() / 2];
    let min_turns = turns_list[0];
    let max_turns = *turns_list.last().unwrap();

    eprintln!(
        "\n=== C4 100-MATCH BOT SOAK ({:.1}s wall) ===\n\
         matches: {total_matches} (0 invariant violations: INV-1/4/5/6/7/8 all clean)\n\
         overall: seat0 wins={}, seat1 wins={}, draws={draws}\n\
         drowned_apothecary (50): wins={:?}, draws={}, mean_turns={:.2}\n\
         gallows_bridges    (50): wins={:?}, draws={}, mean_turns={:.2}\n\
         turns: min={min_turns}, p50={p50_turns}, mean={mean_turns:.2}, max={max_turns}\n\
         total_ticks={total_ticks}, total_explosions={total_explosions}, \
         multi-explosion turns={multi_explosion_turns}, max_explosions_in_turn={max_turn_explosions}\n\
         max_single_turn_blast_dmg={max_turn_blast_dmg}\n\
         full-HP (120→0) one-turn KOs (any cause, incl. ring-out): {full_hp_one_turn_kos}\n\
         instant-kill kegs (120→0 in 1 turn with >=2 explosions & >=40 blast dmg): {}",
        t0.elapsed().as_secs_f64(),
        wins[0],
        wins[1],
        map_wins[0],
        map_draws[0],
        map_turns[0].iter().sum::<u32>() as f64 / map_turns[0].len() as f64,
        map_wins[1],
        map_draws[1],
        map_turns[1].iter().sum::<u32>() as f64 / map_turns[1].len() as f64,
        instant_kill_kegs.len(),
    );
    for ik in &instant_kill_kegs {
        eprintln!(
            "  INSTANT-KILL KEG: {} seed {} T{} W{} start_hp={} exps={} blast={} total={} ko={}",
            ik.map,
            ik.seed,
            ik.turn,
            ik.artificer,
            ik.start_hp,
            ik.explosions,
            ik.blast_dmg,
            ik.total_dmg,
            ik.ko
        );
    }
    eprintln!(
        "high chain-blast turns (>=2 explosions & [>=50 blast dmg OR KO with >=30 blast dmg]): {}",
        big_blast_turns.len()
    );
    for b in big_blast_turns.iter().take(20) {
        eprintln!(
            "  BIG BLAST TURN: {} seed {} T{} W{} start_hp={} exps={} blast={} total={} ko={}",
            b.map,
            b.seed,
            b.turn,
            b.artificer,
            b.start_hp,
            b.explosions,
            b.blast_dmg,
            b.total_dmg,
            b.ko
        );
    }
    eprintln!("per-book win rates & slot casts (S1..S5, U1, U2):");
    for (bi, &name) in BOOKS.iter().enumerate() {
        let played = book_matches[bi];
        let w = book_wins[bi];
        let d = book_draws[bi];
        let wr = if played > 0 {
            100.0 * f64::from(w) / f64::from(played)
        } else {
            0.0
        };
        let sc = book_slot_casts[bi];
        let total_casts: u32 = sc.iter().sum();
        // Terrain-create slots per TF-Sim-v15 starter book:
        // Ignis: S2(Slag Bastion), S3(Brimstone Boulder), U1(Lava Deluge), U2(Volcanic Monolith)
        // Volta: S1(Cryo Bridge), S2(Storm Pillar), U1(Water Deluge)
        // Vial:  S1(Spore Dome), S3(Shroom Trampoline), U1(Acid Monsoon)
        // Geoclast: S1(Runic Painter), S2(Bastion Dome), S3(Avalanche Drop), U1(Worldforge Citadel)
        let create_casts = match bi {
            0 => sc[1] + sc[2] + sc[5] + sc[6],
            1 => sc[0] + sc[1] + sc[5],
            2 => sc[0] + sc[2] + sc[5],
            3 => sc[0] + sc[1] + sc[2] + sc[5],
            _ => 0,
        };
        // Terrain-remove / carve / shatter / melt slots per TF-Sim-v15 starter book:
        // Ignis: S3(Brimstone Boulder), S4(Magma Lance), S5(Brimstone Mortar), U1(Hellfire Deluge), U2(Volcanic Monolith)
        // Volta: S4(Thunder Cleaver), U2(Stormbreaker Beam)
        // Vial:  S2(Acid Geyser), S5(Mole Acid), U1(Acid Monsoon), U2(Alchemical Singularity)
        // Geoclast: S4(Mole Shatter), S5(Forge Lance), U2(Tectonic Obliteration)
        let remove_casts = match bi {
            0 => sc[2] + sc[3] + sc[4] + sc[5] + sc[6],
            1 => sc[3] + sc[6],
            2 => sc[1] + sc[4] + sc[5] + sc[6],
            3 => sc[3] + sc[4] + sc[6],
            _ => 0,
        };
        eprintln!(
            "  BOOK {name:<8}: played={played:2}, wins={w:2} ({wr:4.1}%), draws={d:2}, \
             casts={total_casts:3} (create={create_casts:3}, remove={remove_casts:3}) slots={sc:?}"
        );
        assert!(
            create_casts > 0 && remove_casts > 0,
            "{name} must actively cast both terrain-create ({create_casts}) and terrain-remove ({remove_casts}) spells: {sc:?}"
        );
    }
    assert_eq!(total_matches, 100);
}
