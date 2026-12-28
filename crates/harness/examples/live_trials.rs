//! What the built-in bots do with whole Live Trials, and how they fare against people who hardly play.
//!
//! ```sh
//! cargo run --release -p harness --example live_trials -- 100 26 TTTTTT EEEEEE PEE PTT BEE
//! ```
//! Seeds from 100, 26 of them, for each line-up. One letter a seat: `T` Tactical, `E` Easy, `P` somebody who never presses
//! a key and drops in after five seconds, `S` somebody who stands still but walks out of what burns, `t` and `e` bots to which
//! a crown means nothing, `B` a beginner who wanders, jumps and fires roughly at the nearest rival in sight. Maps and starter books rotate with the
//! seed. `JSON=DIR` also writes every match as a line: each seat once a second, every cast, hit and knockout. `JOBS` sets the threads.
//!
//! Aims (2026-12-26): `P` wins no more than an even share, nobody casts for 8 s in fewer than 5% of trials, and bots stand on
//! the ground more than half the time.
use serde_json::{Value, json};
use sim::{
    Act, ArtificerView, LiveRules, MatchConfig, MatchMode, Needs, Outcome, SeatId, Sim, SimEvent,
    TeamId, TickInput, buttons,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// SplitMix64.
fn dice(x: &mut u64, sides: u64) -> i32 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    ((z ^ (z >> 31)) % sides) as i32
}

/// Somebody's first Live Trial. Walks towards the nearest rival, away or nowhere for a second or so at a time, jumps now
/// and then or when a wall is in the way, minds the edge, and steps back from what burns or stands too close. Every second
/// or two it fires whatever is ready at that rival if it can see them, a little higher the further away they are and up to
/// 6 degrees off. Knocked out, it takes a second to click somewhere.
struct Beginner {
    luck: u64,
    until: u32,
    dir: i32,
    jump: u32,
    cast: u32,
}

impl Beginner {
    fn input(&mut self, sim: &Sim, seat: SeatId, paint: &[bool]) -> TickInput {
        let now = sim.tick_count();
        let all = sim.artificers();
        let Some(me) = all.iter().find(|a| a.seat == Some(seat)) else {
            return TickInput::default();
        };
        if !(me.alive && me.hp > 0) {
            self.cast = now + 60;
            if !sim.live_pick_open(me.id) || sim.live_life(me.id).is_none_or(|l| l.down > 420) {
                return TickInput::default();
            }
            let mut spots = vec![];
            sim.respawn_spots(me.id, &mut spots);
            if spots.is_empty() {
                return TickInput::default();
            }
            let s = spots[dice(&mut self.luck, spots.len() as u64) as usize];
            return TickInput {
                act: Some(Act::Respawn { x: s.x, y: s.y }),
                ..TickInput::default()
            };
        }
        let Some(foe) = all
            .iter()
            .filter(|f| f.id != me.id && f.alive && f.hp > 0)
            .min_by_key(|f| gap(me, f))
        else {
            return TickInput::default();
        };
        let (dx, up) = (foe.pos.x - me.pos.x, me.pos.y - foe.pos.y);
        let hot = matches!(
            agent::world::danger(sim, me),
            Some(agent::world::Danger::Hot { .. })
        );
        let close = gap(me, foe) < 60;
        if now >= self.until || ((hot || close) && now + 40 < self.until) {
            self.until = now + 40 + dice(&mut self.luck, 80) as u32;
            self.dir = match dice(&mut self.luck, 10) {
                _ if hot || close => -dx.signum(),
                0..=4 => dx.signum(),
                5..=6 => -dx.signum(),
                _ => 0,
            };
            if dice(&mut self.luck, 4) == 0 {
                self.jump = now + 12;
            }
        }
        if self.dir != 0 && me.grounded && agent::world::walk_room(sim, me, self.dir, 12) < 6 {
            if agent::world::low_wall(sim, me, self.dir) {
                self.jump = now + 12;
            } else {
                self.dir = 0;
            }
        }
        let mut out = TickInput {
            buttons: [buttons::LEFT, 0, buttons::RIGHT][(self.dir + 1) as usize]
                | if now < self.jump { buttons::HOVER } else { 0 },
            ..TickInput::default()
        };
        if now >= self.cast
            && let Some((cd, _, 0)) = sim.live_cooldowns(me.id)
        {
            let ready: Vec<u8> = (0..7u8)
                .filter(|&s| cd[usize::from(s)] == 0 && !paint[usize::from(s)])
                .collect();
            let sees = agent::world::line_of_sight(sim, me.pos, foe.pos).is_none();
            if !ready.is_empty() && sees && !close {
                self.cast = now + 50 + dice(&mut self.luck, 70) as u32;
                // Whole degrees are plenty for somebody this far off.
                let straight = (f64::from(up).atan2(f64::from(dx)).to_degrees() * 10.0) as i32;
                let side = if dx >= 0 { 1 } else { -1 };
                out.aim = agent::angle_from_decideg(
                    (straight + side * dx.abs() / 2 + dice(&mut self.luck, 121) - 60)
                        .rem_euclid(3600),
                );
                out.act = Some(Act::Cast {
                    slot: ready[dice(&mut self.luck, ready.len() as u64) as usize],
                    power: 50 + dice(&mut self.luck, 51) as u8,
                });
            }
        }
        out
    }
}

enum Player {
    Bot(Box<agent::LiveBot>),
    Beginner(Beginner),
    /// Never presses a key. The page drops it in after five seconds, at the safest place.
    Still,
    /// Stands still, but walks out of what burns and climbs from the tide, as an Easy Bot would. Never casts.
    Stander(Box<agent::LiveBot>),
}

/// What the page sends for somebody who does nothing after a knockout.
fn page_drops_in(sim: &Sim, seat: SeatId) -> Option<Act> {
    let me = sim
        .artificers()
        .into_iter()
        .find(|a| a.seat == Some(seat))?;
    let due = sim::DOWN_TOTAL_TICKS - 300;
    (sim.live_pick_open(me.id) && sim.live_life(me.id)?.down <= due).then(|| {
        let (x, y) = sim.respawn_fallback(me.id);
        Act::Respawn { x, y }
    })
}

fn stander(
    bot: &mut agent::LiveBot,
    sim: &Sim,
    info: &agent::MatchInfo,
    seat: SeatId,
) -> TickInput {
    let wish = bot.input(sim, info);
    let all = sim.artificers();
    let Some(me) = all
        .iter()
        .find(|a| a.seat == Some(seat) && a.alive && a.hp > 0)
    else {
        return TickInput {
            act: page_drops_in(sim, seat),
            ..TickInput::default()
        };
    };
    let lava = i32::from(sim.size().1) - i32::from(sim.lava_tide_px());
    let hot = matches!(
        agent::world::danger(sim, me),
        Some(agent::world::Danger::Hot { .. })
    );
    let tide = sim.turn().sudden_death && me.pos.y > lava - 40;
    TickInput {
        buttons: if hot || tide || !me.grounded {
            wish.buttons
        } else {
            0
        },
        ..TickInput::default()
    }
}

fn gap(a: &ArtificerView, b: &ArtificerView) -> i32 {
    agent::world::dist(a.pos.x - b.pos.x, a.pos.y - b.pos.y)
}

/// A meeting at arm's length, for a second and a half.
#[derive(Clone, Copy, Default)]
struct Meeting {
    at: u32,
    gap: i32,
    foe: usize,
    casts: u32,
    own: u32,
    taken: u32,
    dealt: u32,
    to: u32,
    away: u32,
}

/// One second of one seat.
#[derive(Clone, Copy, Default)]
struct Second {
    path: i32,
    from: (i32, i32),
    sideways: u32,
    up: u32,
    thrown: u32,
    flips: u32,
    dir: i32,
    casts: u32,
    ground: u32,
}

fn play(kinds: &str, seed: u64, t: &Arc<sim::Tables>, rules: LiveRules, turned: bool) -> Value {
    let name = kinds;
    let mut kinds: Vec<char> = kinds.chars().collect();
    let n = kinds.len();
    let books = content::starter::books(t).unwrap();
    let levels: Vec<_> = content::builtin::levels()
        .unwrap()
        .into_iter()
        .filter(|(_, l)| l.meta.spawns.len() >= n)
        .collect();
    if turned {
        // Everybody gets every seat, with every map.
        kinds.rotate_right(((seed / levels.len() as u64) % n as u64) as usize);
    }
    let (map, level) = &levels[(seed % levels.len() as u64) as usize];
    let mut config = MatchConfig::duel();
    config.mode = MatchMode::Live;
    config.live_rules = rules;
    config.gravity = level.meta.gravity().unwrap();
    config.wind = level.meta.wind();
    let book = |i: usize| (seed as usize / levels.len() + seed as usize + i * 2) % books.len();
    let seats: Vec<_> = (0..n)
        .map(|i| content::LocalSeat {
            team: TeamId(i as u8),
            skin: None,
            spellbook: books[book(i)].0.clone(),
        })
        .collect();
    let own_seed = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 20;
    let (start, blobs) = content::local_start(own_seed, config, level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, t).unwrap();
    let info = agent::MatchInfo::from_init(&init);
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut lives: Vec<Value> = vec![];
    let mut had = vec![rules.lives(); n];
    let mut players: Vec<_> = (0..n)
        .map(|i| match kinds[i] {
            'T' => Player::Bot(Box::new(agent::LiveBot::new(
                agent::BotKind::Tactical,
                SeatId(i as u8),
            ))),
            'E' => Player::Bot(Box::new(agent::LiveBot::new(
                agent::BotKind::Easy,
                SeatId(i as u8),
            ))),
            'B' => Player::Beginner(Beginner {
                luck: own_seed + i as u64,
                until: 0,
                dir: 0,
                jump: 0,
                cast: 30,
            }),
            // The same bots, but a crown means nothing to them.
            't' => Player::Bot(Box::new(
                agent::LiveBot::new(agent::BotKind::Tactical, SeatId(i as u8)).ignoring_crowns(),
            )),
            'e' => Player::Bot(Box::new(
                agent::LiveBot::new(agent::BotKind::Easy, SeatId(i as u8)).ignoring_crowns(),
            )),
            'P' => Player::Still,
            'S' => Player::Stander(Box::new(agent::LiveBot::new(
                agent::BotKind::Easy,
                SeatId(i as u8),
            ))),
            k => panic!("no such player: {k}"),
        })
        .collect();
    // Which spells the bot can aim at all: it never paints.
    let paint: Vec<Vec<bool>> = (0..n)
        .map(|i| {
            (0..7u8)
                .map(|s| {
                    info.book(SeatId(i as u8))
                        .and_then(|b| b.slot(s))
                        .and_then(|(sp, _)| agent::aim::ShotParams::of_spell(t, &sp.0))
                        .is_none_or(|p| p.kind == sim::tables::DeliveryKind::Paint)
                })
                .collect()
        })
        .collect();
    let (mut ev, mut inputs) = (vec![], vec![TickInput::default(); n]);
    let (mut secs, mut casts, mut hits, mut falls, mut drops, mut near) =
        (vec![vec![]; n], vec![], vec![], vec![], vec![], vec![]);
    let mut acc = vec![Second::default(); n];
    let mut last = vec![(0i32, 0i32); n];
    let mut ready_since = vec![[Some(0u32); 7]; n];
    let mut unused: Vec<[u32; 7]> = vec![[0; 7]; n];
    let mut open: Vec<Option<Meeting>> = vec![None; n];
    let mut step = 0u32;
    let mut sd_at = None;
    while !matches!(sim.needs(), Needs::Finished(_)) && sim.tick_count() < 36_000 {
        let arts = sim.artificers();
        for i in 0..n {
            inputs[i] = match &mut players[i] {
                Player::Bot(b) => b.input(&sim, &info),
                Player::Beginner(b) => b.input(&sim, SeatId(i as u8), &paint[i]),
                Player::Still => TickInput {
                    act: page_drops_in(&sim, SeatId(i as u8)),
                    ..TickInput::default()
                },
                Player::Stander(b) => stander(b, &sim, &info, SeatId(i as u8)),
            };
        }
        for i in 0..n {
            let me = &arts[i];
            if !(me.alive && me.hp > 0) {
                continue;
            }
            let k = inputs[i].buttons;
            let dir = i32::from(k & buttons::RIGHT != 0) - i32::from(k & buttons::LEFT != 0);
            let c = &mut acc[i];
            c.sideways += u32::from(dir != 0);
            c.up += u32::from(k & buttons::HOVER != 0);
            if dir != 0 {
                if c.dir != 0 && c.dir != dir {
                    c.flips += 1;
                }
                c.dir = dir;
            }
            let foe = arts
                .iter()
                .filter(|f| f.id != me.id && f.alive && f.hp > 0)
                .min_by_key(|f| gap(me, f));
            if let Some(f) = foe {
                let g = gap(me, f);
                if open[i].is_none() && g <= 40 {
                    open[i] = Some(Meeting {
                        at: sim.tick_count(),
                        gap: g,
                        foe: usize::from(f.id.0),
                        ..Meeting::default()
                    });
                }
                if let Some(o) = &mut open[i]
                    && dir != 0
                {
                    let to = (arts[o.foe].pos.x - me.pos.x).signum();
                    if to == dir { o.to += 1 } else { o.away += 1 }
                }
            }
            if let Some((cd, _, _)) = sim.live_cooldowns(me.id) {
                for s in 0..7 {
                    if cd[s] == 0 {
                        unused[i][s] += 1;
                        ready_since[i][s].get_or_insert(sim.tick_count());
                    } else {
                        ready_since[i][s] = None;
                    }
                }
            }
        }
        sim.tick_multi(&inputs, &mut ev);
        let now = sim.tick_count();
        let arts = sim.artificers();
        for i in 0..n {
            let l = sim.live_life(arts[i].id).map_or(0, |l| l.lives);
            if l != had[i] {
                had[i] = l;
                lives.push(json!([now, i, l]));
            }
        }
        for e in ev.drain(..) {
            match e {
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    let i = usize::from(artificer.0);
                    acc[i].casts += 1;
                    if let Some(o) = &mut open[i] {
                        o.casts += 1;
                    }
                    let me = &arts[i];
                    let g = arts
                        .iter()
                        .filter(|f| f.id != me.id && f.alive && f.hp > 0)
                        .map(|f| gap(me, f))
                        .min();
                    casts.push(json!([
                        now,
                        i,
                        slot,
                        g,
                        ready_since[i][usize::from(slot)].map(|t| now - t)
                    ]));
                }
                SimEvent::Damage {
                    artificer,
                    amount,
                    cause,
                    by,
                    ..
                } => {
                    let v = usize::from(artificer.0);
                    let name = match cause {
                        sim::DamageCause::Contact { mat } => agent::world::mat_name(&sim, mat),
                        c => format!("{c:?}"),
                    };
                    let who = by.map(|b| usize::from(b.0));
                    if let Some(o) = &mut open[v] {
                        if who == Some(v) {
                            o.own += u32::from(amount)
                        } else {
                            o.taken += u32::from(amount)
                        }
                    }
                    if let Some(b) = who
                        && b != v
                        && let Some(o) = &mut open[b]
                        && o.foe == v
                    {
                        o.dealt += u32::from(amount);
                    }
                    hits.push(json!([now, v, who, name, amount]));
                }
                SimEvent::Knockout { artificer, .. } => falls.push(json!([
                    now,
                    artificer.0,
                    "ko",
                    arts[usize::from(artificer.0)].pos.y,
                    step
                ])),
                SimEvent::RingOut { artificer, .. } => falls.push(json!([
                    now,
                    artificer.0,
                    "out",
                    arts[usize::from(artificer.0)].pos.y,
                    step
                ])),
                SimEvent::Respawned {
                    artificer,
                    at,
                    fallback,
                } => drops.push(json!([now, artificer.0, at.x, at.y, fallback, step])),
                SimEvent::SuddenDeath { round } => {
                    step = u32::from(round);
                    sd_at.get_or_insert(now);
                }
                _ => {}
            }
        }
        for i in 0..n {
            let p = (arts[i].pos.x, arts[i].pos.y);
            let c = &mut acc[i];
            let d = (p.0 - last[i].0).abs() + (p.1 - last[i].1).abs();
            if arts[i].alive && d < 40 {
                c.path += d;
                if inputs[i].buttons & (buttons::LEFT | buttons::RIGHT | buttons::HOVER) == 0
                    && d > 0
                {
                    c.thrown += 1;
                }
            }
            c.ground += u32::from(arts[i].alive && arts[i].grounded);
            last[i] = p;
            if let Some(o) = open[i]
                && (now >= o.at + 90 || !arts[i].alive)
            {
                near.push(json!([
                    o.at,
                    i,
                    o.foe,
                    o.gap,
                    gap(&arts[i], &arts[o.foe]),
                    o.casts,
                    o.own,
                    o.taken,
                    o.dealt,
                    o.to,
                    o.away,
                    arts[i].alive,
                    arts[o.foe].alive
                ]));
                open[i] = None;
            }
        }
        if now.is_multiple_of(60) {
            for i in 0..n {
                let me = &arts[i];
                let life = sim.live_life(me.id);
                let c = std::mem::take(&mut acc[i]);
                acc[i].from = last[i];
                acc[i].dir = c.dir;
                let state = if me.alive && me.hp > 0 {
                    'A'
                } else if life.is_some_and(|l| l.lives > 0) {
                    'D'
                } else {
                    'X'
                };
                if state == 'X'
                    && secs[i]
                        .last()
                        .is_some_and(|x: &serde_json::Value| x[0] == "X")
                {
                    continue;
                }
                let ready = sim.live_cooldowns(me.id).map_or(0, |(cd, _, _)| {
                    (0..7).filter(|&s| cd[s] == 0 && !paint[i][s]).count()
                });
                let near = arts
                    .iter()
                    .filter(|f| f.id != me.id && f.alive && f.hp > 0)
                    .min_by_key(|f| gap(me, f));
                let see = near.is_some_and(|f| {
                    let m = gap(me, f).max(1);
                    (0..=m).step_by(2).all(|k| {
                        !agent::world::blocks(
                            &sim,
                            me.pos.x + (f.pos.x - me.pos.x) * k / m,
                            me.pos.y + (f.pos.y - me.pos.y) * k / m,
                        )
                    })
                });
                // state, x, y, hp, path, net, ticks pressing sideways, hover ticks, ticks moved without keys, flips, casts, ready spells it can aim, gap, in sight, shield, fuel, ticks on the ground
                let net = (last[i].0 - c.from.0)
                    .abs()
                    .max((last[i].1 - c.from.1).abs());
                secs[i].push(json!([
                    state.to_string(),
                    last[i].0,
                    last[i].1,
                    me.hp,
                    c.path,
                    net,
                    c.sideways,
                    c.up,
                    c.thrown,
                    c.flips,
                    c.casts,
                    ready,
                    near.map(|f| gap(me, f)),
                    see,
                    life.map(|l| l.shield),
                    me.hover,
                    c.ground
                ]));
            }
        }
    }
    let win = match sim.needs() {
        Needs::Finished(Outcome::Win(x)) => i32::from(x.0),
        Needs::Finished(Outcome::Draw) => -1,
        _ => -2,
    };
    json!({"rule": rules.key(), "seats": kinds.iter().collect::<String>(), "lives": lives, "kinds": name, "seed": seed, "map": map, "size": [level.w, level.h], "books": (0..n).map(|i| &books[book(i)].0.name).collect::<Vec<_>>(), "paint": paint, "win": win, "ticks": sim.tick_count(), "sd": sd_at, "steps": step, "full": sim.full_lava_tide(),
        "secs": secs, "casts": casts, "hits": hits, "falls": falls, "drops": drops, "near": near, "unused": unused})
}

fn n(v: &Value) -> i64 {
    v.as_i64().unwrap_or(0)
}
fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

/// One short line a trial, for shares that have to be added up later.
fn row(m: &Value) -> Value {
    let seats = list(&m["books"]).len();
    let sum = |own: bool| -> Vec<i64> {
        (0..seats as i64)
            .map(|i| {
                list(&m["hits"])
                    .iter()
                    .filter(|h| h[2].as_i64() == Some(i) && (n(&h[1]) == i) == own)
                    .map(|h| n(&h[4]))
                    .sum()
            })
            .collect()
    };
    // Whose knockout it was: the last rival to hurt them in five seconds, else whoever hurt them last, themselves
    // included, else nobody. And what took the last health.
    let falls: Vec<Value> = list(&m["falls"])
        .iter()
        .map(|f| {
            let (at, who) = (n(&f[0]), n(&f[1]));
            let recent = || {
                list(&m["hits"])
                    .iter()
                    .rev()
                    .filter(move |h| n(&h[1]) == who && (at - 300..=at).contains(&n(&h[0])))
            };
            let rival = recent().find(|h| h[2].as_i64().is_some_and(|b| b != who));
            let last = recent().next();
            let by = rival
                .or_else(|| recent().find(|h| h[2].is_i64()))
                .map(|h| h[2].clone());
            json!([at, who, by, last.map(|h| &h[3]), f[2]])
        })
        .collect();
    let kos: Vec<usize> = (0..seats as i64)
        .map(|i| {
            falls
                .iter()
                .filter(|f| n(&f[1]) != i && f[2].as_i64() == Some(i))
                .count()
        })
        .collect();
    let casts: Vec<usize> = (0..seats as i64)
        .map(|i| list(&m["casts"]).iter().filter(|c| n(&c[1]) == i).count())
        .collect();
    json!({"kinds": m["kinds"], "rule": m["rule"], "seed": m["seed"], "map": m["map"], "seats": m["seats"], "win": m["win"],
        "ticks": m["ticks"], "sd": m["sd"], "lives": m["lives"], "kos": kos, "falls": falls, "casts": casts,
        "dealt": sum(false), "own": sum(true)})
}

/// The figures the aims are about.
fn show(name: &str, trials: &[Value]) {
    let count = trials.len();
    let quiet = trials
        .iter()
        .filter(|m| {
            let mut at: Vec<i64> = list(&m["casts"])
                .iter()
                .map(|c| n(&c[0]))
                .chain([0, n(&m["ticks"])])
                .collect();
            at.sort_unstable();
            at.windows(2).any(|w| w[1] - w[0] >= 480)
        })
        .count();
    let mut ticks: Vec<i64> = trials.iter().map(|m| n(&m["ticks"])).collect();
    ticks.sort_unstable();
    println!(
        "{name}: {count} trials, median {} s, nobody casts for 8 s in {quiet} ({:.0}%)",
        ticks[count / 2] / 60,
        100.0 * quiet as f64 / count as f64
    );
    let mut kinds: Vec<char> = name.chars().collect();
    kinds.sort_unstable();
    kinds.dedup();
    for k in kinds {
        let share = name.chars().filter(|c| *c == k).count();
        let (
            mut wins,
            mut alive,
            mut ground,
            mut casting,
            mut casts,
            mut lives,
            mut kos,
            mut pits,
            mut own_pits,
            mut falls,
            mut dealt,
            mut own,
        ) = (0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0);
        for m in trials {
            for (i, _) in name.chars().enumerate().filter(|(_, c)| *c == k) {
                let me = i as i64;
                wins += usize::from(n(&m["win"]) == me);
                for s in list(&m["secs"][i]).iter().filter(|s| s[0] == "A") {
                    alive += 1;
                    ground += n(&s[16]);
                    casting += usize::from(n(&s[10]) > 0);
                }
                casts += list(&m["casts"]).iter().filter(|c| n(&c[1]) == me).count();
                let down: Vec<&Value> = list(&m["falls"])
                    .iter()
                    .filter(|f| n(&f[1]) == me)
                    .collect();
                lives += down.len() + usize::from(down.len() < 4);
                kos += down.len();
                for f in down.iter().filter(|f| f[2] == "out") {
                    pits += 1;
                    let thrown = list(&m["hits"]).iter().any(|h| {
                        n(&h[1]) == me
                            && (n(&f[0]) - 120..=n(&f[0])).contains(&n(&h[0]))
                            && ["Hit", "Blast", "Arc", "Slam"].iter().any(|c| h[3] == *c)
                    });
                    own_pits += usize::from(!thrown);
                }
                for h in list(&m["hits"]) {
                    let (whom, by) = (n(&h[1]), h[2].as_i64());
                    if whom == me && h[3] == "Fall" {
                        falls += n(&h[4]);
                    }
                    if whom == me && by == Some(me) {
                        own += n(&h[4]);
                    }
                    if whom != me && by == Some(me) {
                        dealt += n(&h[4]);
                    }
                }
            }
        }
        let (a, l) = (alive.max(1) as f64, lives.max(1) as f64);
        println!(
            "  {k}: wins {:.0}% (even {:.0}%); on the ground {:.0}%, casts in {:.0}% of its seconds, {:.1} a life; a life deals {:.0}, costs {:.0} of its own and {:.0} in falls; into a pit {pits} of {kos} knockouts, {own_pits} of them unforced",
            100.0 * wins as f64 / count as f64,
            100.0 * share as f64 / name.len() as f64,
            100.0 * ground as f64 / 60.0 / a,
            100.0 * casting as f64 / a,
            casts as f64 / l,
            dealt as f64 / l,
            own as f64 / l,
            falls as f64 / l
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(from), Some(count)) = (
        args.first().and_then(|a| a.parse::<u64>().ok()),
        args.get(1).and_then(|a| a.parse::<u64>().ok()),
    ) else {
        eprintln!("live_trials FROM COUNT LINE-UP...");
        std::process::exit(2);
    };
    let t =
        Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap());
    let jobs = std::env::var("JOBS")
        .ok()
        .and_then(|j| j.parse().ok())
        .unwrap_or_else(|| std::thread::available_parallelism().map_or(1, usize::from));
    // `rows=standard,leader` prints a line for each trial by each set of rules, with the seats turned.
    let rows = args.iter().find_map(|a| a.strip_prefix("rows="));
    if let Some(rules) = rows {
        for name in args[2..].iter().filter(|a| !a.contains('=')) {
            for rules in rules.split(',') {
                let rules = LiveRules::ALL.into_iter().find(|r| r.key() == rules);
                let rules = rules.expect("standard or leader");
                for seed in from..from + count {
                    println!("{}", row(&play(name, seed, &t, rules, true)));
                }
            }
        }
        return;
    }
    for name in &args[2..] {
        let next = AtomicU64::new(from);
        let mut trials: Vec<(u64, Value)> = std::thread::scope(|s| {
            let work: Vec<_> = (0..jobs)
                .map(|_| {
                    s.spawn(|| {
                        let mut done = vec![];
                        loop {
                            let seed = next.fetch_add(1, Ordering::Relaxed);
                            if seed >= from + count {
                                return done;
                            }
                            done.push((seed, play(name, seed, &t, LiveRules::Standard, false)));
                        }
                    })
                })
                .collect();
            work.into_iter()
                .flat_map(|w| w.join().expect("a trial failed"))
                .collect()
        });
        trials.sort_by_key(|(seed, _)| *seed);
        let trials: Vec<Value> = trials.into_iter().map(|(_, m)| m).collect();
        if let Ok(dir) = std::env::var("JSON") {
            let lines: String = trials.iter().map(|m| format!("{m}\n")).collect();
            std::fs::write(format!("{dir}/{name}.jsonl"), lines).unwrap();
        }
        show(name, &trials);
    }
}
