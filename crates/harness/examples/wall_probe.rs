//! Comparison branch only: identical old/new launch conditions, seats swapped.
//! reference.rs is the parent live.rs from 6e0370cf unchanged.
use agent::{BotKind, LiveBot, MatchInfo, reference::LiveBot as Old};
use sim::{Act, MatchConfig, MatchMode, Needs, SeatId, Sim, TeamId, TickInput, buttons};
use std::time::Instant;

fn start(seed: u64, puppet: bool, equal: bool) -> (Sim, MatchInfo) {
    let (t, books) = harness::play::content().unwrap();
    let levels = content::builtin::levels().unwrap();
    let n = seed as usize % levels.len();
    let level = &levels[n].1;
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    config.gravity = level.meta.gravity().unwrap();
    config.wind = level.meta.wind();
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: TeamId(i as u8),
        skin: None,
        spellbook: books[if puppet {
            (n + i) % 5
        } else {
            (seed as usize / levels.len() + n + i * 2) % 5
        }]
        .clone(),
    });
    let seed = if puppet {
        40 + n as u64
    } else {
        seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20
    };
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let mut init = content::resolve(&start, &blobs, &t).unwrap();
    if equal {
        for seat in &mut init.seats {
            for (i, e) in ["Water", "Fire", "Acid", "Ice", "Snow", "Oil", "Electricity"]
                .iter()
                .enumerate()
            {
                *seat.spellbook.slot_mut(i as u8).unwrap().0 =
                    content::starter::recipe(&t, i, &format!("ball element:{e}")).unwrap();
            }
            assert_eq!(sim::book_points(&t, &seat.spellbook), 28);
        }
    }
    (Sim::new(t, &init).unwrap(), MatchInfo::from_init(&init))
}

fn duel(seed: u64, kind: BotKind, equal: bool) {
    let (base, info) = start(seed, false, equal);
    for new in [0, 1] {
        let mut sim = base.clone();
        let mut old = Old::new(kind, SeatId(1 - new));
        let mut changed = LiveBot::new(kind, SeatId(new));
        let mut out = vec![];
        let mut shock = [[0u32; 4]; 2];
        let mut casts = [0u32; 2];
        let mut seen = [0u8; 2];
        let mut now = [0u8; 2];
        let mut minutes = [0u32; 2];
        let mut full = 0;
        let mut last = [None; 2];
        let mut repeats = [0; 2];
        let won = loop {
            if let Needs::Finished(o) = sim.needs() {
                break match o {
                    sim::Outcome::Win(w) if w.0 == new => "new",
                    sim::Outcome::Win(_) => "old",
                    sim::Outcome::Draw => "draw",
                };
            }
            assert!(sim.tick_count() < 36000);
            let mut inputs = [TickInput::default(); 2];
            inputs[usize::from(new)] = changed.input(&sim, &info);
            inputs[usize::from(1 - new)] = old.input(&sim, &info);
            out.clear();
            sim.tick_multi(&inputs, &mut out);
            for e in &out {
                if let sim::SimEvent::Damage {
                    by: Some(by),
                    amount,
                    artificer,
                    cause,
                    kind,
                    ticked,
                    ..
                } = *e
                {
                    let i = usize::from(by.0 == new);
                    if by.0 == artificer.0 {
                        shock[i][0] += u32::from(amount);
                    }
                    if by.0 != artificer.0
                        && cause == sim::DamageCause::Arc
                        && kind == sim::DamageKind::Shock
                        && ticked
                    {
                        shock[i][1] += 1;
                        shock[i][2] += u32::from(amount);
                        if matches!(inputs[usize::from(by.0)].act, Some(Act::Cast { .. })) {
                            shock[i][3] += u32::from(amount);
                        }
                    }
                }
                if let sim::SimEvent::Cast {
                    artificer, slot, ..
                } = *e
                {
                    let i = usize::from(artificer.0 == new);
                    casts[i] += 1;
                    seen[i] |= 1 << slot;
                    now[i] |= 1 << slot;
                    if last[i] == Some(slot) {
                        repeats[i] += 1;
                    }
                    last[i] = Some(slot);
                }
            }
            if sim.tick_count().is_multiple_of(3600) {
                full += 1;
                for i in 0..2 {
                    minutes[i] += now[i].count_ones();
                }
                now = [0; 2];
            }
        };
        let tag = if equal { "equal" } else { "duel" };
        println!("arc\t{tag}\t{kind:?}\t{shock:?}");
        println!(
            "{tag}\t{kind:?}\t{seed}\t{new}\t{won}\t{}\t{full}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            sim.tick_count(),
            casts[0],
            casts[1],
            seen[0].count_ones(),
            seen[1].count_ones(),
            minutes[0],
            minutes[1],
            repeats[0],
            repeats[1]
        );
    }
}

fn dice(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

fn time(f: &mut impl FnMut()) -> u128 {
    (0..3)
        .map(|_| {
            let at = Instant::now();
            f();
            at.elapsed().as_nanos()
        })
        .min()
        .unwrap()
}

fn cost() {
    let mut states = 0u64;
    let mut gas_ns = [vec![], vec![], vec![], vec![]];
    let mut ns = [vec![], vec![], vec![], vec![]];
    for n in 0..15 {
        let (mut sim, info) = start(n, true, false);
        let mut luck = 40 + n;
        let kinds = [BotKind::Easy, BotKind::Tactical];
        let mut old = kinds.map(|k| Old::new(k, SeatId(0)));
        let mut changed = kinds.map(|k| LiveBot::new(k, SeatId(0)));
        let mut ev = vec![];
        while !matches!(sim.needs(), Needs::Finished(_)) && sim.tick_count() < 2400 {
            for i in 0..2 {
                let (a, b) = (old[i].clone(), changed[i].clone());
                let mut first = || {
                    old[i] = a.clone();
                    std::hint::black_box(old[i].input(&sim, &info));
                };
                let mut second = || {
                    changed[i] = b.clone();
                    std::hint::black_box(changed[i].input(&sim, &info));
                };
                if (sim.tick_count() + n as u32) % 2 == 0 {
                    ns[i * 2].push(time(&mut first));
                    ns[i * 2 + 1].push(time(&mut second));
                } else {
                    ns[i * 2 + 1].push(time(&mut second));
                    ns[i * 2].push(time(&mut first));
                }
            }
            if sim.gas_snapshot().is_some() {
                for i in 0..4 {
                    gas_ns[i].push(*ns[i].last().unwrap());
                }
            }
            let mut inputs = [0, 1].map(|_| TickInput {
                buttons: [buttons::LEFT, buttons::RIGHT, 0][(dice(&mut luck) % 3) as usize],
                aim: agent::angle_from_decideg((dice(&mut luck) % 1800) as i32),
                act: Some(Act::Cast {
                    slot: (dice(&mut luck) % 7) as u8,
                    power: 50 + (dice(&mut luck) % 51) as u8,
                }),
            });
            if !sim.tick_count().is_multiple_of(40) {
                inputs.iter_mut().for_each(|i| i.act = None);
            }
            ev.clear();
            sim.tick_multi(&inputs, &mut ev);
        }
        states = states.rotate_left(7) ^ sim.state_hash();
    }
    for (i, mut v) in ns.into_iter().chain(gas_ns).enumerate() {
        v.sort_unstable();
        let n = v.len();
        println!(
            "timing\t{states:016x}\t{i}\t{n}\t{}\t{}\t{}\t{}\t{}",
            v.iter().sum::<u128>() / n as u128,
            v[n / 2],
            v[n * 95 / 100],
            v[n * 99 / 100],
            v[n - 1]
        );
    }
}

use sim::{ArtificerId, SimEvent};

fn trial(seed: u64) -> (Sim, MatchInfo, &'static str) {
    let (t, books) = harness::play::content().unwrap();
    let levels = content::builtin::levels().unwrap();
    let n = seed as usize % levels.len();
    let (name, level) = &levels[n];
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    config.gravity = level.meta.gravity().unwrap();
    config.wind = level.meta.wind();
    let seats = [0, 1, 2].map(|i| content::LocalSeat {
        team: TeamId(i as u8),
        skin: None,
        spellbook: books[(seed as usize / levels.len() + n + i * 2) % 5].clone(),
    });
    let seed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20;
    let (start, blobs) = content::local_start(seed, config, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &t).unwrap();
    (
        Sim::new(t, &init).unwrap(),
        MatchInfo::from_init(&init),
        *name,
    )
}

fn branch(
    mut sim: Sim,
    info: &MatchInfo,
    mut bots: [LiveBot; 3],
    mut inputs: [TickInput; 3],
    i: usize,
    wall: bool,
) -> [[u32; 10]; 2] {
    let mut data = [0u32; 10]; // taken, dealt, self, KO, shots, first shot tick, shots aimed into wall, dig, wall accepted, blocks sight
    data[5] = 360;
    let mut stats = [data; 2];
    let me = ArtificerId(i as u8);
    let Act::CastStroke { stroke, slot } = inputs[i].act.unwrap() else {
        unreachable!()
    };
    let (_, _, radius, mat) = sim::brush_spec(
        sim.tables(),
        &info.book(SeatId(i as u8)).unwrap().slot(slot).unwrap().0.0,
    )
    .unwrap();
    let (x, y) = stroke.pts[0];
    let mut ev = vec![];
    let mut pv = sim::ShotPreview::default();
    let mut halt = false;
    for step in 0..360 {
        if step == 180 {
            stats[0] = data;
        }
        if halt || matches!(sim.needs(), Needs::Finished(_)) {
            continue;
        }
        if step != 0 {
            inputs = std::array::from_fn(|j| bots[j].input(&sim, info));
        }
        // The same bot can get the same opportunity next decision. Suppress
        // only its walls during the control, leaving the other bots free.
        if !wall && matches!(inputs[i].act, Some(Act::CastStroke { .. })) {
            inputs[i].act = None;
        }
        if let Some(Act::Cast { slot, power }) = inputs[i].act {
            let dig = bots[i].digging();
            data[7] += u32::from(dig);
            if wall
                && sim
                    .preview_shot(me, slot, inputs[i].aim, power, 240, &mut pv)
                    .is_ok()
                && let Some(p) = pv.impact
                && matches!(p.hit,sim::PreviewHit::Terrain(m) if m==mat)
                && p.at.x.abs_diff(i32::from(x)) <= u32::from(radius) + 1
                && (i32::from(stroke.pts[1].1) - i32::from(radius)..=i32::from(y)).contains(&p.at.y)
            {
                data[6] += 1;
            }
        }
        ev.clear();
        sim.tick_multi(&inputs, &mut ev);
        if step == 4 && wall {
            data[9] = u32::from(
                (stroke.pts[1].1..=y)
                    .all(|yy| agent::world::blocks(&sim, i32::from(x), i32::from(yy))),
            );
        }
        for e in &ev {
            match *e {
                SimEvent::Cast {
                    artificer, slot: s, ..
                } if artificer == me => {
                    if s == slot {
                        data[8] += 1;
                    } else {
                        data[4] += 1;
                        data[5] = data[5].min(step);
                    }
                }
                SimEvent::Damage {
                    artificer,
                    by,
                    amount,
                    ..
                } => {
                    let own = by == Some(SeatId(i as u8));
                    if artificer == me {
                        data[0] += u32::from(amount);
                        if own {
                            data[2] += u32::from(amount);
                        }
                    } else if own {
                        data[1] += u32::from(amount);
                    }
                }
                SimEvent::Knockout { artificer, .. } | SimEvent::RingOut { artificer, .. }
                    if artificer == me =>
                {
                    data[3] = 1;
                    halt = true;
                }
                _ => {}
            }
        }
    }
    stats[1] = data;
    stats
}

fn chances(seed: u64) {
    let (mut sim, info, map) = trial(seed);
    let mut bots = [0u8, 1, 2].map(|i| LiveBot::new(BotKind::Tactical, SeatId(i)));
    let mut ev = vec![];
    let mut count = 0;
    while !matches!(sim.needs(), Needs::Finished(_)) && sim.tick_count() < 36000 {
        let inputs = std::array::from_fn(|i| bots[i].input(&sim, &info));
        for i in 0..3 {
            if let Some(Act::CastStroke { slot, stroke }) = inputs[i].act {
                let a = branch(sim.clone(), &info, bots.clone(), inputs, i, true);
                let b = branch(sim.clone(), &info, bots.clone(), inputs, i, false);
                let mat = info.seats[i].spellbook.slot(slot).unwrap().0.0[0]
                    .material
                    .unwrap();
                let name = agent::world::mat_name(&sim, mat);
                let tick = sim.tick_count();
                println!(
                    "chance\t{seed}\t{map}\t{tick}\t{i}\t{name}\t{:?}\t{:?}\t{:?}",
                    stroke.pts[0], a, b
                );
                count += 1;
            }
        }
        ev.clear();
        sim.tick_multi(&inputs, &mut ev);
    }
    println!("trials\t{seed}\t{map}\t{count}");
}

fn main() {
    let args: Vec<_> = std::env::args().collect();
    let from: u64 = args[1].parse().unwrap();
    let count: u64 = args[2].parse().unwrap();
    if from == args[3].parse::<u64>().unwrap() {
        cost();
    }
    for seed in from..from + count {
        chances(seed);
        if seed < 7300 {
            duel(seed, BotKind::Tactical, false);
        }
    }
}
