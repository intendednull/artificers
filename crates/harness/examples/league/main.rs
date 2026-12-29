//! One frozen round of the local spell league. See playtests/league/README.md.
use serde_json::{Value, json};
use sim::{MatchInit, Needs, Outcome, Sim, Spellbook, Tables, TickInput};
use std::sync::Arc;

mod beginner;
mod blame;
mod escape;
mod explain;
mod film;
mod live;
mod measure;
mod kegs;
mod reach;
mod shake;
mod table;
mod turns;

#[derive(Clone)]
struct Entry {
    book: Spellbook,
    script: agent::LeagueStrategy,
    /// How the script plays: "guided-3", "guided-2", "guided" or "blind". Every log says so, because they never
    /// compare.
    /// "easy" and "tactical" are the built-in bots with the entrant's book.
    pilot: &'static str,
}

/// Measurement switches. With none set, a log is what it always was.
#[derive(Clone, Copy, Debug, Default)]
struct Options {
    /// At a table: what would each turn spent on a job have been worth as a pass?
    effect: bool,
    /// Record how long each script thought. Such a log differs from run to run.
    times: bool,
    explain: bool,
    /// Record who made what hurt each player.
    blame: bool,
    /// Record why the built-in bots' shots end far from the rival.
    reach: bool,
    /// Record what each way to retreat would have cost the built-in bots.
    retreats: bool,
    shake: shake::Shake,
    /// Players in a Live Trial. 0 plays duels.
    live: usize,
    /// In each pair, the later entry keeps its own script and the earlier one is played by the
    /// built-in bot: how hard the bot is for a fixed opponent.
    versus: bool,
}

/// Whoever plays one seat.
#[derive(Clone)]
enum Pilot {
    Script(agent::LeaguePilot),
    Bot(agent::Bot, agent::Controller),
    Beginner(beginner::Beginner),
}

impl Pilot {
    fn new(entry: &Entry, seat: sim::SeatId) -> Pilot {
        if entry.pilot == "beginner" {
            return Pilot::Beginner(beginner::Beginner::default());
        }
        match agent::BotKind::parse(entry.pilot) {
            Some(kind) => Pilot::Bot(agent::Bot::new(kind, seat), agent::Controller::new(seat)),
            None => Pilot::Script(agent::LeaguePilot::new(seat)),
        }
    }

    fn input(&mut self, sim: &Sim, info: &agent::MatchInfo, entry: &Entry) -> TickInput {
        match self {
            Pilot::Script(p) => p.input(sim, info, &entry.script),
            Pilot::Beginner(b) => b.input(sim),
            Pilot::Bot(bot, walker) => {
                if walker.wants_plan(sim) {
                    walker.set_plan(sim, &bot.plan(sim, info));
                }
                walker.input(sim, info)
            }
        }
    }
}

/// "guided-3", "guided-2", "guided", "blind" or "mixed" for everyone in a log.
fn pilots(entries: &[Entry]) -> &'static str {
    match entries.first() {
        Some(first) if entries.iter().all(|e| e.pilot == first.pilot) => first.pilot,
        _ => "mixed",
    }
}

fn dictionary(t: &Arc<Tables>, levels: &[(&str, content::LevelData)]) -> Value {
    let runes = t
        .modules
        .iter()
        .filter(|m| ui::workshop_rune(m))
        .map(|m| {
            let materials = m
                .materials
                .iter()
                .filter_map(|mat| t.mat(*mat).map(|p| p.name.as_str()))
                .collect::<Vec<_>>();
            let mut rune = json!({
                "rune": m.id, "card": ui::workshop_card_id(&m.id), "price": m.pts,
                "materials": materials, "effect": ui::keywords::module_summary(&m.id).0
            });
            if let Some(first) = materials.first() {
                rune["write_as"] = json!(format!("{}:{first}", m.id));
            }
            rune
        })
        .collect::<Vec<_>>();
    let maps = levels
        .iter()
        .map(|(id, level)| {
            json!({
                "id": id, "name": level.meta.title, "size": [level.w, level.h],
                "gravity_pct": level.meta.gravity_pct, "wind": level.meta.wind_profile,
                "duel_spawns": level.meta.spawns.iter().take(2).collect::<Vec<_>>(),
                "table_spawns": level.meta.spawns.iter().take(table::SEATS).collect::<Vec<_>>()
            })
        })
        .collect::<Vec<_>>();
    let base_ticks: Vec<_> = (0..=sim::BOOK_MAX_PTS)
        .map(|price| sim::cooldown_ticks_for(price, 0))
        .collect();
    json!({
        "sim": sim::SIM_VERSION, "content": format!("{:016x}", t.content_hash),
        "tide_from_round": sim::MatchConfig::duel().sudden_death.start_round,
        "points": sim::BOOK_MAX_PTS, "runes": runes, "maps": maps, "facts": measure::packet(t),
        "cooldown": {
            "base_ticks_by_price": base_ticks, "floor_ticks": sim::COOLDOWN_FLOOR_TICKS,
            "ticks_per_level": sim::COOLDOWN_LEVEL_TICKS, "ticks_per_turn": sim::TICKS_PER_TURN,
            "ticks_per_second": sim::TICKS_PER_SECOND
        }
    })
}

fn parse(t: &Tables, v: &Value) -> Result<Entry, String> {
    let mut book = t.default_spellbook.clone();
    let name = v["name"].as_str().ok_or("missing name")?;
    if !Spellbook::display_name_ok(name) {
        return Err("invalid book name".into());
    }
    book.name = name.to_owned();
    book.spell_names = match v.get("spell_names") {
        Some(names) => serde_json::from_value(names.clone())
            .map_err(|_| "expected seven text labels in spell_names")?,
        None => Default::default(),
    };
    if !book.spell_names_ok() {
        return Err("invalid spell name".into());
    }
    let recipes = v["spells"]
        .as_array()
        .filter(|a| a.len() == sim::SLOTS)
        .ok_or("expected seven recipes")?;
    for (i, recipe) in recipes.iter().enumerate() {
        *book.slot_mut(i as u8).ok_or("missing shortcut")?.0 =
            content::starter::recipe(t, i, recipe.as_str().ok_or("recipe must be text")?)?;
    }
    // Books from before SIM 39 may hold Split levels that did nothing then. A new one is taken at its
    // word: cutting its Splits to fit would check and play a spell the entrant did not write.
    let pilot = pilot_of(v);
    if !minds_risk(pilot) {
        content::drop_free_splits(t, &mut book);
    }
    sim::validate_spellbook(t, &book).map_err(|e| {
        let prices: Vec<_> = book
            .spells
            .iter()
            .chain(&book.ultimates)
            .map(|s| sim::spell_points(t, &s.0))
            .collect();
        format!(
            "{name}: {e:?}. Points by shortcut: {prices:?}, budget {}",
            sim::BOOK_MAX_PTS
        )
    })?;
    Ok(Entry {
        book,
        script: agent::LeagueStrategy::from_json(v)
            .ok_or("invalid priorities, power, pilot, risk, jobs or aim overrides")?,
        pilot,
    })
}

/// The label for the pilot an entry asks for. `LeagueStrategy::from_json` refuses one that doesn't exist.
fn pilot_of(v: &Value) -> &'static str {
    match v["pilot"].as_str() {
        Some("guided-3") => "guided-3",
        Some("guided-2") => "guided-2",
        Some("guided") => "guided",
        _ => "blind",
    }
}

/// From round 3 on, a script thinks a cast through and weighs it by its entrant's `risk`.
fn minds_risk(pilot: &str) -> bool {
    matches!(pilot, "guided-2" | "guided-3")
}

/// Use the same title lookup as the regular client, including the titles
/// of unchanged starter recipes. No level or skin data is needed here.
fn title_catalog(tables: Arc<Tables>) -> Result<ui::Catalog, String> {
    let mut presets = Vec::new();
    let mut spell_names = Vec::new();
    for (book, names) in content::starter::books(&tables)? {
        spell_names.extend(
            book.spells
                .iter()
                .chain(&book.ultimates)
                .cloned()
                .zip(names),
        );
        presets.push(book);
    }
    Ok(ui::Catalog {
        tables,
        presets,
        spell_names,
        former_names: vec![],
        arenas: vec![],
        skins: vec![],
        hazards: vec![],
    })
}

fn strength(stats: sim::CastStats) -> Value {
    use sim::CastExtent::*;
    let (kind, px) = match stats.extent {
        Blast(n) => ("blast_radius", f64::from(n)),
        Field(n) => ("field_radius", f64::from(n)),
        Sensor(n) => ("sensor_radius", f64::from(n)),
        Bore(n) => ("bore", f64::from(n)),
        Reach(n) => ("reach", f64::from(n)),
        BallHundredths(n) => ("ball_radius", f64::from(n) / 100.0),
    };
    json!({"peak_hit":stats.direct,"peak_blast":stats.blast,"extent":kind,"px":px})
}

/// Fire all seven spells on the range at once. Each measurement only reads the shared tables.
fn measurements(t: &Arc<Tables>, e: &Entry, script: &Value) -> Vec<Value> {
    let spells: Vec<_> = e.book.spells.iter().chain(&e.book.ultimates).collect();
    std::thread::scope(|scope| {
        let jobs: Vec<_> = spells
            .chunks(2)
            .enumerate()
            .map(|(pair, chunk)| {
                scope.spawn(move || {
                    let slots = chunk.iter().enumerate();
                    slots
                        .map(|(i, s)| measure::spell(t, s, script, pair * 2 + i))
                        .collect::<Vec<_>>()
                })
            })
            .collect();
        jobs.into_iter().flat_map(|j| j.join().unwrap()).collect()
    })
}

fn lasting_report(t: &Tables, rail: &[sim::ModuleRef]) -> Value {
    let mut map = serde_json::Map::new();
    for h in ui::lasting_damage(t, rail) {
        let mut entry = if h.per_tick > 0 {
            json!({
                "from": h.name,
                "per_tick": h.per_tick,
                "per_second": h.rate,
                "per_turn": h.per_turn(),
            })
        } else {
            let blast = match h.name.as_str() {
                "Gunpowder" => "gunpowder_cell",
                _ => "gas_flash",
            };
            let mut row = json!({
                "from": h.name,
                "on_ignition": true,
            });
            if let Some(b) = t.blasts.iter().find(|b| b.name == blast) {
                row["per_tick"] = json!(b.damage);
            }
            row
        };
        if let Some(hit) = h.discharge {
            entry["lightning_per_hit"] = json!(hit);
        }
        map.insert(format!("{:?}", h.kind), entry);
    }
    Value::Object(map)
}

fn report(catalog: &ui::Catalog, e: &Entry) -> Value {
    let t = &catalog.tables;
    let spells = e
        .book
        .spells
        .iter()
        .chain(&e.book.ultimates)
        .enumerate()
        .map(|(slot, s)| {
            let rail = &s.0;
            let ticks = sim::spell_cooldown_ticks(t, rail);
            json!({
                "title": catalog.display_spell_name(&e.book, slot as u8),
                "stats": sim::cast_stats(t, rail).map(strength),
                "goes_on_hurting": lasting_report(t, rail),
                "points": sim::spell_points(t, rail),
                "price_before_cooldown": sim::spell_weight(t, rail),
                "wait": sim::cooldown_turns(ticks),
                "live_seconds": f64::from(ticks) / f64::from(sim::TICKS_PER_SECOND),
                "warnings": ui::workshop_warnings(t, rail)
            })
        })
        .collect::<Vec<_>>();
    json!({"name":e.book.name,"points":sim::book_points(t,&e.book),"code":content::spellbook_code(&e.book),"spells":spells})
}

/// Selecting an arena in Match Setup sets both physics presets.
fn opening(t: &Tables, level: &content::LevelData, seed: u64) -> MatchInit {
    let mut init = MatchInit::duel(seed, t);
    init.level = level.to_sim();
    init.config.gravity = level.meta.gravity().expect("validated arena gravity");
    init.config.wind = level.meta.wind();
    init
}

fn cause_name(t: &Tables, cause: &sim::DamageCause) -> String {
    match cause {
        sim::DamageCause::Contact { mat } => format!(
            "Contact {}",
            t.mat(*mat).map_or("unknown", |m| m.name.as_str())
        ),
        // A cloud counts as the status it gives.
        sim::DamageCause::Status { stain } => {
            use sim::tables::StatusKind as S;
            let name = [
                S::Wet,
                S::Oiled,
                S::Burning,
                S::Corroding,
                S::Slimed,
                S::Choking,
                S::Chilled,
                S::Shocked,
                S::Polymorphed,
            ]
            .into_iter()
            .find(|k| *k as u8 == *stain);
            format!(
                "Status or cloud {}",
                name.map_or("unknown".to_owned(), |k| format!("{k:?}"))
            )
        }
        other => format!("{other:?}"),
    }
}

/// The active seat's script input.
fn seat_input(
    sim: &Sim,
    scripts: &mut [Pilot],
    players: &[&Entry],
    info: &agent::MatchInfo,
    shake: shake::Shake,
) -> TickInput {
    let Needs::Input(seat) = sim.needs() else {
        return TickInput::default();
    };
    let i = usize::from(seat.0);
    let input = scripts[i].input(sim, info, players[i]);
    match scripts[i] {
        Pilot::Script(_) | Pilot::Beginner(_) => {
            shake.apply(info.seed, sim.turn().turn.into(), input)
        }
        // The bots bring their own error.
        Pilot::Bot(..) => input,
    }
}

/// Pixels between the rival and the end of the aim line of the cast in `input` (for a ray, its
/// nearest point), and the same for the best aim that spell had from there.
fn lands_off(sim: &Sim, input: TickInput) -> Option<[i32; 2]> {
    let Some(sim::Act::Cast { slot, power }) = input.act else {
        return None;
    };
    let id = sim.turn().active_artificer?;
    let all = sim.artificers();
    let foe = all.iter().find(|a| a.id != id && a.alive)?;
    let look = sim.lead_previewer(id, slot, 300)?;
    let off = |p: sim::Px| agent::world::dist(p.x - foe.pos.x, p.y - foe.pos.y);
    let mut line = sim::ShotPreview::default();
    let mut ends = |aim, power| {
        look(aim, power, &mut line);
        match line.impact {
            Some(i) if !line.instant => Some(off(i.at)),
            _ if line.instant => line.path.iter().map(|p| off(*p)).min(),
            _ => line.path.last().map(|p| off(*p)),
        }
    };
    let this = ends(input.aim, power)?;
    let best = (0..72)
        .flat_map(|a| [45, 60, 75, 90, 100].map(|p| (agent::angle_from_decideg(a * 50), p)))
        .filter_map(|(aim, power)| ends(aim, power))
        .min();
    Some([this, best.unwrap_or(this).min(this)])
}

fn duel(
    t: &Arc<Tables>,
    map: &str,
    level: &content::LevelData,
    seed: u64,
    players: [&Entry; 2],
    options: Options,
    inputs: &mut film::Inputs,
) -> Value {
    let mut init = opening(t, level, seed);
    for (seat, entry) in init.seats.iter_mut().zip(players) {
        seat.spellbook = entry.book.clone();
    }
    let mut sim = Sim::new(t.clone(), &init).expect("valid duel");
    let info = agent::MatchInfo::from_init(&init);
    let mut scripts = [0, 1].map(|i| Pilot::new(players[usize::from(i)], sim::SeatId(i)));
    let mut ledger = options.blame.then(|| blame::Ledger::new(&sim));
    // [turn, victim, when, "maker:cause", health], when each seat was first asked, every cast.
    let mut hurt: Vec<Value> = Vec::new();
    let mut first_asked = [None; 2];
    let mut cast_log: Vec<[u32; 3]> = Vec::new();
    // With `--blame`: [turn, seat, pixels between the rival and where the aim line ends, the same for the
    // best aim that spell had].
    let mut landed: Vec<[i64; 4]> = Vec::new();
    // With `--reach`: [turn, seat, and what `reach::chances` found].
    let mut chances: Vec<Value> = Vec::new();
    // With `--retreats`: [turn, seat, slot from 1, and what `reach::retreats` found].
    let mut ways: Vec<Value> = Vec::new();
    // What was wrong with the last turn each seat got: could it have lived?
    let mut this_turn: Option<(Sim, Option<escape::Cast>)> = None;
    let mut history: Vec<explain::Before> = Vec::new();
    let terrain = |s: &Sim| {
        s.cells()
            .iter()
            .filter(|c| t.mat(c.mat).is_some_and(|m| m.phase == sim::Phase::Solid))
            .count()
    };
    let before = terrain(&sim);
    let mut casts = [[0u32; 7]; 2];
    let mut damage = [[0u32; 7]; 2];
    // Hits a player takes from their own spells, by the last slot they cast, and hits nobody
    // is credited with. Without these a round decided by self-damage looks like a clean win.
    let mut self_damage = [[0u32; 7]; 2];
    let mut uncredited = [0u32; 2];
    let mut by_type: std::collections::BTreeMap<String, u32> = Default::default();
    let mut last_hit: [Option<(&str, String)>; 2] = [None, None];
    let mut falls = Vec::new();
    let mut denied = 0;
    let mut events = Vec::new();
    let mut last = [None; 2];
    let mut asked = None;
    // What each turn was spent on, once a script can do more than shoot.
    let mut turn_log = players
        .iter()
        .any(|p| p.pilot == "guided-3")
        .then(|| turns::Log::new(options.times));
    let mut slow=(0u64,0u32,0usize);
    let mut shots=0u32;
    let mut falls_of_pieces=0u32;
    let winner = loop {
        assert!(sim.tick_count() < 100_000, "stalled duel {seed} {map}");
        let input = match sim.needs() {
            Needs::Input(seat) => {
                if asked != Some(sim.turn().turn) {
                    first_asked[usize::from(seat.0)].get_or_insert(sim.turn().turn + 1);
                    if let Some(log) = &mut turn_log {
                        log.close(&scripts, &players);
                        log.open(sim.turn().turn, usize::from(seat.0));
                    }
                    this_turn = options.blame.then(|| (sim.clone(), None));
                    asked = Some(sim.turn().turn);
                    history.push(explain::Before::new(&sim, &scripts, seat));
                    if options.retreats
                        && let Pilot::Bot(bot, _) = &scripts[usize::from(seat.0)]
                    {
                        let plan = bot.plan(&sim, &info);
                        if let Some(agent::Step::Cast { slot, .. }) = plan.steps.last()
                            && let Some(found) = reach::retreats(&sim, &plan, &info)
                        {
                            ways.push(json!([sim.turn().turn + 1, seat.0, slot + 1, found]));
                        }
                    }
                }
                let from = options.times.then(std::time::Instant::now);
                let input = seat_input(&sim, &mut scripts, &players, &info, options.shake);
                if let (Some(log), Some(from)) = (&mut turn_log, from) {
                    log.thought_for(from.elapsed());
                }
                input
            }
            Needs::Nothing => TickInput::default(),
            Needs::Finished(Outcome::Win(team)) => break Some(team.0),
            Needs::Finished(Outcome::Draw) => break None,
            Needs::All => unreachable!(),
        };
        events.clear();
        if let Needs::Input(seat) = sim.needs() {
            inputs.push((seat, sim.turn().turn, input));
        }
        // Read before the tick: a fall can end the turn it happened in.
        let acting = sim.turn().active_artificer.map(|a| usize::from(a.0));
        let turn = sim.turn().turn;
        let casting = matches!(
            input.act,
            Some(sim::Act::Cast { .. } | sim::Act::CastStroke { .. })
        );
        let at = (options.explain && casting).then(|| sim.clone());
        if options.blame
            && let (Some(i), Some([off, best])) = (acting, lands_off(&sim, input))
        {
            landed.push([
                i64::from(turn) + 1,
                i as i64,
                i64::from(off),
                i64::from(best),
            ]);
        }
        if options.reach
            && let Some(i) = acting.filter(|i| matches!(scripts[*i], Pilot::Bot(..)))
            && let Some(found) = reach::chances(&sim, input, &info)
        {
            chances.push(json!([turn + 1, i, found]));
        }
        if casting && let Some((_, cast)) = &mut this_turn {
            *cast = Some(escape::Cast {
                at: sim.clone(),
                input,
            });
        }
        let clock=std::time::Instant::now();
        sim.tick(input, &mut events);
        let elapsed=clock.elapsed().as_nanos() as u64;
        if elapsed>slow.0 {slow=(elapsed,sim.tick_count(),events.len());}
        for event in &events {
            if matches!(event,sim::SimEvent::Damage{ticked:true,kind:sim::DamageKind::Blast,..}){shots+=1;}
            if matches!(event,sim::SimEvent::SupportLost{..}){falls_of_pieces+=1;}
        }

        if let Some(book) = &mut ledger {
            let cast = cast_log.last().is_some_and(|c| c[0] == turn + 1);
            for (v, what, amount) in book.saw(&sim, &events) {
                let when = match acting {
                    Some(a) if a == v && cast => "after_cast",
                    Some(a) if a == v => "before_cast",
                    _ => "rival_turn",
                };
                match hurt.last_mut() {
                    Some(h) if h[0] == turn + 1 && h[1] == v && h[2] == when && h[3] == what => {
                        h[4] = json!(h[4].as_u64().unwrap_or(0) + u64::from(amount));
                    }
                    _ => hurt.push(json!([turn + 1, v, when, what, amount])),
                }
            }
        }
        if let Some(now) = history.last_mut() {
            now.saw(at, input, &events);
        }
        for ev in &events {
            match *ev {
                sim::SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    let i = usize::from(artificer.0);
                    casts[i][usize::from(slot)] += 1;
                    last[i] = Some(usize::from(slot));
                    cast_log.push([turn + 1, i as u32, u32::from(slot) + 1]);
                    if let Some(log) = &mut turn_log {
                        log.cast(slot);
                    }
                }
                sim::SimEvent::Damage {
                    artificer,
                    by,
                    amount,
                    kind,
                    cause,
                    ..
                } => {
                    let v = usize::from(artificer.0);
                    let amount = u32::from(amount);
                    *by_type.entry(format!("{kind:?}")).or_default() += amount;
                    let source = match by {
                        Some(seat) if seat.0 != artificer.0 => {
                            let i = usize::from(seat.0);
                            if let Some(j) = last[i] {
                                damage[i][j] += amount;
                            }
                            "rival"
                        }
                        Some(_) => {
                            if let Some(j) = last[v] {
                                self_damage[v][j] += amount;
                            }
                            "self"
                        }
                        None => {
                            uncredited[v] += amount;
                            "none"
                        }
                    };
                    last_hit[v] = Some((source, cause_name(t, &cause)));
                }
                sim::SimEvent::Knockout { artificer, .. }
                | sim::SimEvent::RingOut { artificer, .. } => {
                    let v = usize::from(artificer.0);
                    let how = if matches!(ev, sim::SimEvent::RingOut { .. }) {
                        "ring_out"
                    } else {
                        "knockout"
                    };
                    let (by, cause) = last_hit[v].clone().unwrap_or(("none", String::new()));
                    let mut fall = json!({"seat":v,"how":how,"last_hit_by":by,"last_cause":cause,
                        "caused_by":explain::cause(&history, v, turn, players, &info, options.shake),
                        "turn":sim.turn().turn+1,"on_own_turn":acting==Some(v),"last_slot":last[v].map(|j| j + 1)});
                    if let Some(book) = &ledger {
                        fall["lost_to"] = json!(book.lost[v]);
                        if acting == Some(v)
                            && let Some((start, cast)) = &this_turn
                        {
                            fall["escapes"] = escape::ways_out(start, cast.as_ref(), v, &info);
                        }
                    }
                    falls.push(fall);
                }
                sim::SimEvent::InputRejected { .. } => denied += 1,
                _ => {}
            }
        }
    };
    let mut row = json!({"slow":slow,"reaction_hits":shots,"pieces":falls_of_pieces,"map":map,"gravity_pct":level.meta.gravity_pct,"wind":level.meta.wind_profile,"seed":seed,"seats":players.map(|p|&p.book.name),"pilots":players.map(|p|p.pilot),"winner":winner,"turns":sim.turn().turn+1,
        "ticks":sim.tick_count(),"hash":format!("{:016x}",sim.state_hash()),"casts":casts,"damage":damage,"denied":denied,
        "self_damage":self_damage,"uncredited_damage":uncredited,"damage_by_type":by_type,"falls":falls,
        "solid_loss_pct":100*before.saturating_sub(terrain(&sim))/before.max(1)});
    if let Some(mut log) = turn_log {
        log.close(&scripts, &players);
        row["turn_log"] = json!(log.rows);
    }
    if options.blame {
        row["hurt"] = json!(hurt);
        row["first_asked"] = json!(first_asked);
        row["landed"] = json!(landed);
        row["cast_log"] = json!(cast_log);
    }
    if options.retreats {
        row["retreats"] = json!(ways);
    }
    if options.reach {
        row["reach"] = json!(chances);
    }
    if options.explain {
        let ends = history.iter().skip(1).map(|h| &h.sim).chain([&sim]);
        row["trace"] = history
            .iter()
            .zip(ends)
            .map(|(h, end)| explain::turn(h, end, players, &info))
            .collect();
    }
    row
}

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().collect();
    let (t, _) = harness::play::content()?;
    let input = args
        .get(1)
        .ok_or("use --catalog, --check FILE, --range RECIPES, --range-walk RECIPES [SAMPLES] or FILE|--starters ROUND REPEATS [--guided] [--guided-2[=careful|normal|bold]] [--guided-3] [--tables] [--effect] [--part=FROM,COUNT] [--idle-jobs] [--times] [--explain] [--blame] [--reach] [--retreats] [--aim-error=DEGREES,POWER] [--replay=INDEX,FILE] [--bot=easy|tactical] [--live=PLAYERS] [--versus] [--beginner]")?;
    if input == "--kegs" {return kegs::run(&t,&args[2..]);}
    if input == "--range-walk" {
        let file = args.get(2).ok_or("expected a file of recipes")?;
        let n = args
            .get(3)
            .map_or(Some(1), |s| s.parse::<usize>().ok())
            .filter(|n| (1..=99).contains(n))
            .ok_or("expected 1 to 99 samples")?;
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        for recipe in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
            for gap in [40, 100, 220] {
                match measure::walk::samples(&t, recipe, gap, n) {
                    Ok(rows) => {
                        for row in rows {
                            println!("{row}");
                        }
                    }
                    Err(e) => println!("{}", json!({"shot":recipe,"gap":gap,"error":e})),
                }
            }
        }
        return Ok(());
    }
    if input == "--catalog" {
        let levels = content::builtin::levels().map_err(|e| format!("{e:?}"))?;
        println!("{}", dictionary(&t, &levels));
        return Ok(());
    }
    if input == "--range" {
        let file = args.get(2).ok_or("expected a file of recipes")?;
        let text = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        let recipes: Vec<&str> = text.lines().filter(|l| !l.is_empty()).collect();
        for batch in recipes.chunks(4) {
            std::thread::scope(|scope| {
                let jobs: Vec<_> = batch
                    .iter()
                    .map(|r| scope.spawn(|| measure::range(&t, r, &[100, 160, 220], 30)))
                    .collect();
                for (job, r) in jobs.into_iter().zip(batch) {
                    let row = job.join().unwrap();
                    println!(
                        "{}",
                        row.unwrap_or_else(|e| json!({"recipe": r, "error": e}))
                    );
                }
            });
        }
        return Ok(());
    }
    let check = input == "--check";
    let path = if check {
        args.get(2).ok_or("expected draft file")?
    } else {
        input
    };
    let mut options = Options::default();
    let (mut guided, mut bot, mut beginner) = (None, None, false);
    let (mut tables, mut idle_jobs) = (false, false);
    let mut part: Option<(usize, usize)> = None;
    let mut replay = None;
    for o in args.get(4..).unwrap_or_default() {
        let bad = || format!("unknown option {o}");
        match o.split_once('=') {
            None if o == "--explain" => options.explain = true,
            None if o == "--guided" => guided = Some(("guided", None)),
            // `--guided-2=bold` overrides what the entrants chose.
            None if o == "--guided-2" => guided = Some(("guided-2", None)),
            None if o == "--guided-3" => guided = Some(("guided-3", None)),
            // Four at a table instead of duels.
            None if o == "--tables" => tables = true,
            None if o == "--effect" => options.effect = true,
            // Only these matches of the round, as FROM,COUNT. All parts together are the whole log.
            Some(("--part", v)) => {
                let (from, count) = v.split_once(',').ok_or_else(bad)?;
                let n = |s: &str| s.parse::<usize>().map_err(|_| bad());
                part = Some((n(from)?, n(count)?));
            }
            None if o == "--idle-jobs" => idle_jobs = true,
            None if o == "--times" => options.times = true,
            Some(("--guided-2", risk)) => guided = Some(("guided-2", Some(risk.to_owned()))),
            None if o == "--blame" => options.blame = true,
            None if o == "--reach" => options.reach = true,
            None if o == "--retreats" => options.retreats = true,
            None if o == "--versus" => options.versus = true,
            None if o == "--beginner" => beginner = true,
            Some(("--replay", v)) => {
                let (i, file) = v.split_once(',').ok_or_else(bad)?;
                replay = Some((i.parse::<usize>().map_err(|_| bad())?, file.to_owned()));
            }
            Some(("--aim-error", v)) => {
                options.shake = shake::Shake::parse(v).ok_or_else(bad)?;
            }
            Some(("--live", v)) => {
                options.live = v
                    .parse()
                    .ok()
                    .filter(|n| (2..=6).contains(n))
                    .ok_or_else(bad)?;
            }
            Some(("--bot", "easy")) => bot = Some("easy"),
            Some(("--bot", "tactical")) => bot = Some("tactical"),
            _ => return Err(bad()),
        }
    }
    let mut entrants: Vec<Value> = if input == "--starters" {
        vec![]
    } else {
        serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    };
    let fly = |entry: &mut Value| {
        // Compare frozen books with the same ones flown by another pilot.
        if let Some((pilot, risk)) = &guided {
            entry["pilot"] = json!(pilot);
            if let Some(risk) = risk {
                entry["risk"] = json!(risk);
            }
            if let Some(entry) = entry.as_object_mut() {
                // An older pilot refuses what it doesn't know.
                if !minds_risk(pilot) {
                    entry.remove("risk");
                }
                if *pilot != "guided-3" {
                    entry.remove("jobs");
                }
            }
        }
    };
    entrants.iter_mut().for_each(fly);
    let mut entries = entrants
        .iter()
        .enumerate()
        .map(|(i, v)| parse(&t, v).map_err(|e| format!("entry {}: {e}", i + 1)))
        .collect::<Result<Vec<_>, _>>()?;
    if input == "--starters" {
        // The books every new player gets, for the built-in bots.
        for (book, _) in content::starter::books(&t)? {
            let mut entry = json!({"near": 0, "lift": 0, "power": 80, "pilot": "guided",
                "close": [1,2,3,4,5,6,7], "far": [1,2,3,4,5,6,7]});
            fly(&mut entry);
            entries.push(Entry {
                book,
                script: agent::LeagueStrategy::from_json(&entry).ok_or("starter script")?,
                pilot: pilot_of(&entry),
            });
        }
    }
    if beginner {
        entries.iter_mut().for_each(|e| e.pilot = "beginner");
    }
    if idle_jobs {
        // The same shots, and nothing but shots.
        entries
            .iter_mut()
            .for_each(|e| e.script = e.script.without_jobs());
    }
    let scripts = entries.clone();
    if let Some(kind) = bot {
        entries.iter_mut().for_each(|e| e.pilot = kind);
    }
    let round = if check {
        0
    } else {
        args.get(2)
            .and_then(|s| s.parse::<u64>().ok())
            .filter(|n| (1..=99).contains(n))
            .ok_or("invalid round")?
    };
    let catalog = title_catalog(t.clone())?;
    let mut books: Vec<_> = entries.iter().map(|e| report(&catalog, e)).collect();
    if check {
        for ((book, e), script) in books.iter_mut().zip(&entries).zip(&entrants) {
            for (i, row) in measurements(&t, e, script).into_iter().enumerate() {
                book["spells"][i]["measured"] = row;
            }
        }
    }
    for ((book, e), script) in books.iter_mut().zip(&entries).zip(&entrants) {
        book["pilot"] = json!(e.pilot);
        if minds_risk(e.pilot) {
            book["risk"] = json!(script["risk"].as_str().unwrap_or("normal"));
        }
        if let Some(jobs) = script.get("jobs").filter(|_| e.pilot == "guided-3") {
            book["jobs"] = jobs.clone();
        }
    }
    if !check {
        let guided = entries.iter().filter(|e| e.script.guided()).count();
        eprintln!("Scripts: {guided} guided, {} blind", entries.len() - guided);
    }
    let mut header = json!({"sim":sim::SIM_VERSION,"pilots":pilots(&entries),"content":format!("{:016x}",t.content_hash),
        "round":round,"books":books});
    let shake = options.shake;
    if shake.aim > 0 || shake.power > 0 {
        header["aim_error"] = json!({"degrees": shake.aim / 10, "power": shake.power});
    }
    if tables {
        header["table"] = json!(table::SEATS);
    }
    if idle_jobs {
        header["idle_jobs"] = json!(true);
    }
    println!("{header}");
    if check {
        return Ok(());
    }
    let repeats = args
        .get(3)
        .and_then(|s| s.parse::<usize>().ok())
        .filter(|n| (1..=99).contains(n))
        .ok_or("invalid repeats")?;
    let levels = content::builtin::levels().map_err(|e| format!("{e:?}"))?;
    if tables {
        let round = (round, repeats);
        return table::run(&t, &levels, &entries, round, options, part, replay);
    }
    let jobs = schedule(entries.len(), levels.len(), round, repeats);
    // With `--versus` the later entry of a pair keeps its own script.
    let who = |pair: [usize; 2]| {
        let own = pair[0].max(pair[1]);
        pair.map(|i| {
            if options.versus && i == own {
                &scripts[i]
            } else {
                &entries[i]
            }
        })
    };
    if let Some((index, file)) = replay {
        // The one duel, by its line in the log (the first is 0), and the file to watch it from.
        let &(map, seed, pair) = jobs.get(index).ok_or("no such duel")?;
        let (name, level) = &levels[map];
        let players = who(pair);
        let mut inputs = Vec::new();
        let row = duel(&t, name, level, seed, players, options, &mut inputs);
        let mut init = opening(&t, level, seed);
        for (seat, entry) in init.seats.iter_mut().zip(players) {
            seat.spellbook = entry.book.clone();
        }
        let end = u64::from_str_radix(row["hash"].as_str().unwrap_or_default(), 16);
        let names = players.map(|p| p.book.name.as_str());
        let bytes = film::save(
            &t,
            level,
            &init,
            &inputs,
            &names,
            end.map_err(|e| e.to_string())?,
        )?;
        std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
        println!("{row}");
        return Ok(());
    }
    // Fixed output order regardless of wall clock and worker count.
    for batch in slice(&jobs, part).chunks(4) {
        std::thread::scope(|scope| {
            let results: Vec<_> = batch
                .iter()
                .map(|&(map, seed, pair)| {
                    let (name, level) = &levels[map];
                    let players = who(pair);
                    let t = &t;
                    let entries = &entries;
                    scope.spawn(move || {
                        if options.live == 0 {
                            return duel(t, name, level, seed, players, options, &mut Vec::new());
                        }
                        // The pair, then whoever follows them in the roster.
                        let first = pair[0].max(pair[1]) + 1;
                        let more = (0..entries.len()).map(|k| (first + k) % entries.len());
                        let more = more.filter(|k| !pair.contains(k)).take(options.live - 2);
                        let seats: Vec<_> =
                            pair.into_iter().chain(more).map(|k| &entries[k]).collect();
                        live::trial(t, name, level, seed, &seats, options)
                    })
                })
                .collect();
            for job in results {
                println!("{}", job.join().unwrap());
            }
        });
    }
    Ok(())
}

/// The matches a run is asked for, all of them without a `part`.
fn slice<T>(jobs: &[T], part: Option<(usize, usize)>) -> &[T] {
    let (from, count) = part.unwrap_or((0, jobs.len()));
    let from = from.min(jobs.len());
    &jobs[from..from.saturating_add(count).min(jobs.len())]
}

/// Each opponent pair continues around the roster next round. The two
/// seats always see the same arena and seed. A stride of three used to
/// repeat after just five arenas in a fifteen-map roster.
fn schedule(
    players: usize,
    maps: usize,
    round: u64,
    repeats: usize,
) -> Vec<(usize, u64, [usize; 2])> {
    let mut jobs = Vec::new();
    let offset = (round as usize - 1) * repeats;
    for i in 0..players {
        for j in 0..i {
            for _ in 0..repeats {
                let serial = jobs.len() / 2;
                let seed = round * 10000 + serial as u64;
                let map = (offset + serial) % maps;
                jobs.extend([(map, seed, [i, j]), (map, seed, [j, i])]);
            }
        }
    }
    jobs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pilots_check_titles_stats_and_the_actual_share_code_without_running_a_match() {
        let (t, _) = harness::play::content().unwrap();
        let catalog = title_catalog(t.clone()).unwrap();
        let mut input = json!({
            "name": "🐚".repeat(20),
            "spells": [
                "ball on_impact gas element:Acid",
                "gas element:Water",
                "ball",
                "ball element:Acid on_impact liquid:Lava",
                "gas element:Electricity",
                "ball element:Gunpowder",
                "ball on_impact explosive"
            ],
            "near": 80, "close": [1,2,3,4,5,6,7], "far": [7,6,5,4,3,2,1], "lift": 7, "power": 90
        });
        let base = parse(&t, &input).unwrap();
        let bare = report(&catalog, &base);
        assert!(bare["code"].as_str().unwrap().starts_with("arb2."));
        input["spell_names"] = json!(["Verdigris", "", "", "", "", "", ""]);
        let named = parse(&t, &input).unwrap();
        let info = report(&catalog, &named);
        let code = info["code"].as_str().unwrap();
        assert!(code.starts_with("arb4."));
        assert_eq!(
            content::decode_spellbook_code(code, &t).unwrap(),
            named.book
        );
        assert_eq!(info["points"], bare["points"]);
        assert_eq!(info["spells"][0]["title"], "Verdigris");
        assert_eq!(info["spells"][1]["title"], bare["spells"][1]["title"]);
        assert_eq!(
            info["spells"][0]["stats"],
            json!({"peak_hit":14, "peak_blast":0, "extent":"ball_radius", "px":3.0})
        );
        let ticks_per_sec = (sim::TICKS_PER_SECOND / sim::DAMAGE_TICK) as u16;
        let ticks_per_turn = (u32::from(sim::WORLD_TICKS_PER_TURN) / sim::DAMAGE_TICK) as u16;
        let contact = |name: &str| {
            t.materials
                .iter()
                .find(|m| m.name == name)
                .unwrap()
                .contact_damage
                .unwrap()
                .per_tick
        };
        let steam = sim::CLOUD_DAMAGE[1].1;
        let mist = sim::CLOUD_DAMAGE[2].1;
        let gunpowder = t
            .blasts
            .iter()
            .find(|b| b.name == "gunpowder_cell")
            .unwrap()
            .damage;
        assert_eq!(
            info["spells"][0]["goes_on_hurting"],
            json!({"Corrode": {"from": "Acid", "per_tick": mist, "per_second": mist * ticks_per_sec, "per_turn": mist * ticks_per_turn}})
        );
        assert_eq!(
            info["spells"][1]["goes_on_hurting"],
            json!({"Burn": {"from": "Steam", "per_tick": steam, "per_second": steam * ticks_per_sec, "per_turn": steam * ticks_per_turn}})
        );
        assert_eq!(info["spells"][2]["goes_on_hurting"], json!({}));
        assert_eq!(
            info["spells"][3]["goes_on_hurting"],
            json!({
                "Burn": {"from": "Lava", "per_tick": contact("Lava"), "per_second": contact("Lava") * ticks_per_sec, "per_turn": contact("Lava") * ticks_per_turn},
                "Corrode": {"from": "Acid", "per_tick": contact("Acid"), "per_second": contact("Acid") * ticks_per_sec, "per_turn": contact("Acid") * ticks_per_turn},
            })
        );
        assert_eq!(
            info["spells"][4]["goes_on_hurting"],
            json!({
                "Shock": {
                    "from": "Charged mist",
                    "per_tick": sim::CHARGED_MIST * 2,
                    "per_second": sim::CHARGED_MIST * 2 * ticks_per_sec,
                    "per_turn": sim::CHARGED_MIST * 2 * ticks_per_turn,
                    "lightning_per_hit": sim::FOG_LIGHTNING * 2
                }
            })
        );
        assert_eq!(
            info["spells"][5]["goes_on_hurting"],
            json!({"Blast": {"from": "Gunpowder", "on_ignition": true, "per_tick": gunpowder}})
        );
        assert!(
            info["spells"][6]["warnings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|w| w
                    .as_str()
                    .is_some_and(|s| s.contains("Place an emitter between them"))),
            "{}",
            info["spells"][6]["warnings"]
        );
        for bad in [
            "   ",
            "in\u{202e}visible",
            "A\u{200b}B",
            "an overlong spell title",
        ] {
            let mut copy = input.clone();
            copy["name"] = json!(bad);
            assert!(parse(&t, &copy).is_err());
            copy = input.clone();
            copy["spell_names"][0] = json!(bad);
            assert!(parse(&t, &copy).is_err());
        }
    }

    /// Four of ten entrants in season 1, round 3 met this: a book of 101 to 107 points passed at 79 to 100.
    #[test]
    fn a_new_book_over_budget_is_refused_and_not_trimmed() {
        let (t, _) = harness::play::content().unwrap();
        let doll =
            |to: &str, splits: usize| format!("{to} ball{} explosive", " split".repeat(splits));
        let mut v = json!({
            "name": "Nesting Dolls", "near": 80, "close": [1,2,3,4,5,6,7], "far": [1,2,3,4,5,6,7],
            "lift": 0, "power": 90, "pilot": "guided-2", "spells": [
                doll("ball on_impact", 8), doll("ball airburst", 6), doll("ball lob on_impact", 5),
                doll("line on_impact", 6), doll("ball warp on_impact", 2), "", ""]
        });
        let refused = parse(&t, &v).err().expect("102 points");
        assert!(refused.contains("BookOverBudget"), "{refused}");
        // Written before SIM 39, the levels past the fourth never counted.
        v["pilot"] = json!("guided");
        assert!(sim::book_points(&t, &parse(&t, &v).unwrap().book) <= sim::BOOK_MAX_PTS);
    }

    /// A fan that opens where it lands reaches a standing target. The same shot at one who has
    /// stepped 200 px away does nothing, and the first of the two places it is tried is the nearer.
    #[test]
    fn the_range_fires_one_cast_at_a_target_that_stood_and_one_that_moved() {
        let (t, _) = harness::play::content().unwrap();
        let fan = "ball on_impact ball explosive split split split";
        let row = |moved| measure::range(&t, fan, &[220], moved).unwrap()["rows"][0].clone();
        assert_eq!(row(0)["moved"], json!([row(0)["still"], row(0)["still"]]));
        let far = row(200);
        // More than the 14 of the Ball that carries it: the rays share what one Ball would do.
        assert!(
            far["cast"] == true && far["still"].as_i64() > Some(14),
            "{far}"
        );
        assert_eq!(far["moved"][1], 0);
        assert!(measure::range(&t, "ball wibble", &[220], 0).is_err());
    }

    #[test]
    fn a_log_says_whether_its_scripts_were_guided_or_blind() {
        let (t, _) = harness::play::content().unwrap();
        let entry = |pilot: Option<&str>| {
            let mut v = json!({
                "name": "Plain", "spells": ["ball","ball","ball","ball","ball","ball","ball"],
                "near": 80, "close": [1,2,3,4,5,6,7], "far": [1,2,3,4,5,6,7], "lift": 0, "power": 90
            });
            if let Some(p) = pilot {
                v["pilot"] = json!(p);
            }
            parse(&t, &v).unwrap()
        };
        assert_eq!(pilots(&[entry(None), entry(None)]), "blind");
        assert_eq!(
            pilots(&[entry(Some("guided")), entry(Some("guided"))]),
            "guided"
        );
        assert_eq!(pilots(&[entry(Some("guided")), entry(None)]), "mixed");
    }

    /// Four things to use a shortcut for, and what the range says of each.
    #[test]
    fn the_checker_answers_for_the_job_a_shortcut_has() {
        let (t, _) = harness::play::content().unwrap();
        let mut v = json!({
            "name": "Handyman", "near": 80, "close": [1,2,3,4,5,6,7], "far": [1,2,3,4,5,6,7],
            "lift": 10, "power": 90, "pilot": "guided-3",
            "jobs": {"2": {"job": "wall"}, "3": {"job": "trap"}, "4": {"job": "move"}, "5": {"job": "wall"}, "6": {"job": "trap"}},
            "spells": ["ball explosive", "ball create_terrain:Stone size_up size_up size_up",
                "ball sticky when_near ball explosive size_up size_up", "ball warp", "ball explosive",
                "ball create_terrain:Lava size_up", ""]
        });
        let entry = parse(&t, &v).unwrap();
        assert_eq!(entry.pilot, "guided-3");
        let rows = measurements(&t, &entry, &v);
        assert!(rows[0]["against_a_standing_target"][0]["damage_that_turn"].as_i64() > Some(0));
        let some = |row: &Value, want: &dyn Fn(&Value) -> bool| {
            let places = row["on_the_range"].as_array().unwrap();
            assert!(places.iter().any(want), "{row}");
        };
        let more = |v: &Value, than: i64| v.as_i64().is_some_and(|n| n > than);
        some(&rows[1], &|r| {
            r["they_see_you"] == json!({"before": true, "after": false})
                && more(&r["height_px"], 10)
                && more(&r["turns_it_stood"], 0)
        });
        some(&rows[2], &|r| {
            // Embers and flames go on after the walk: it showed 33 health without them.
            r["damage_if_they_stand"] == 0 && more(&r["damage_if_they_walk"], 40)
        });
        some(&rows[3], &|r| {
            more(&r["moved_px"]["sideways"], 23)
                && r["gap_after_px"].as_i64() > r["gap_px"].as_i64()
        });
        // An explosion is no wall. The checker says so by finding no place for it.
        let none = rows[4]["on_the_range"].as_array().unwrap();
        assert!(none.iter().all(|r| r["cast"].is_null()), "{}", rows[4]);
        assert!(
            none.iter().all(|r| {
                let why = r["no_cast_because"].as_str().unwrap_or("");
                why.starts_with("nothing it built came between you") || why.contains("your risk")
            }),
            "{}",
            rows[4]
        );
        // The pool lies where they stand, and burns them as soon as their turn is over.
        some(&rows[5], &|r| {
            more(&r["damage_if_they_stand"], 40)
                && more(&r["damage_if_they_walk"], 40)
                && more(&r["still_bites_after_turns"], 1)
        });
        // Every job without a cast says why, and no job with one does.
        for row in rows[1..6]
            .iter()
            .flat_map(|r| r["on_the_range"].as_array().unwrap())
        {
            assert_eq!(
                row["cast"].is_null(),
                row["no_cast_because"].is_string(),
                "{row}"
            );
        }

        v["pilot"] = json!("guided-2");
        assert!(parse(&t, &v).is_err(), "round 3's pilot knows no jobs");
        v["pilot"] = json!("guided-3");
        v["jobs"]["2"]["job"] = json!("dance");
        assert!(parse(&t, &v).is_err());
    }

    #[test]
    fn mirrored_seats_visit_all_fifteen_maps_without_early_repeats() {
        let mut visits = vec![vec![0; 15]; 10];
        for round in 1..=3 {
            let jobs = schedule(5, 15, round, 5);
            assert_eq!(jobs.len(), 100);
            let mut counts = [0; 15];
            for (i, pair) in jobs.chunks_exact(2).enumerate() {
                let (map, seed, [a, b]) = pair[0];
                assert_eq!(pair[1], (map, seed, [b, a]));
                counts[map] += 1;
                visits[i / 5][map] += 1;
            }
            assert!(counts.iter().all(|n| (3..=4).contains(n)));
        }
        assert!(visits.iter().flatten().all(|n| *n == 1));
    }

    #[test]
    fn catalog_and_match_setup_agree_on_the_first_two_spawns_and_physics() {
        let (t, _) = harness::play::content().unwrap();
        let levels = content::builtin::levels().unwrap();
        let info = dictionary(&t, &levels);
        for (i, (id, level)) in levels.iter().enumerate() {
            let init = opening(&t, level, 7);
            let row = &info["maps"][i];
            assert_eq!(row["id"], *id);
            assert_eq!(row["duel_spawns"], json!(init.level.spawns[..2]));
            assert_eq!(
                row["table_spawns"],
                json!(init.level.spawns[..table::SEATS])
            );
            assert_eq!(row["gravity_pct"], init.config.gravity.pct());
            assert_eq!(init.config.wind, level.meta.wind());
        }
    }
}
