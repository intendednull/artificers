//! Play the same frozen strategy in a headless round or in a player's room.
//! All priorities, launch settings and the book travel together in the
//! season record. Only data from the bundled podium is loaded in clients.

mod guided;
mod jobs;
pub use jobs::{JobMiss, JobTrial};

use crate::{Controller, MatchInfo};
use sim::{Act, ArtificerView, SLOTS, SeatId, Sim, Spellbook, Tables, TickInput, TurnPhase};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Aim {
    lift: Option<i16>,
    power: Option<u8>,
    min_distance: u16,
    max_distance: Option<u16>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeagueStrategy {
    near: u16,
    close: [u8; SLOTS],
    far: [u8; SLOTS],
    lift: i16,
    power: u8,
    aim: [Aim; SLOTS],
    /// Aim by the guide, decline harmful casts, move and retreat. Off for archived scripts.
    guided: bool,
    /// `guided-2`: also thinks a cast through and minds its feet afterwards. `None` plays rounds 1
    /// and 2 as they were recorded.
    risk: Option<Risk>,
    /// Distances to stand between, for guided scripts.
    stand: Option<(u16, u16)>,
    /// `guided-3`: shortcuts it never fires as a shot, and when it turns to them.
    jobs: [Option<(Job, When)>; SLOTS],
}

/// How much of its own health a `guided-2` script stakes on a cast it has thought through, and how
/// soon it runs from what it started.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Risk {
    /// Only when the rival should lose at least twice as much.
    Careful,
    /// Any trade it should not lose.
    #[default]
    Normal,
    /// Anything that should hurt the rival at all.
    Bold,
}

impl Risk {
    /// Health nobody thinks twice about.
    const SHRUG: i32 = 4;

    fn takes(self, lost: i32, dealt: i32) -> bool {
        lost <= Self::SHRUG
            || match self {
                Risk::Careful => 2 * lost <= dealt,
                Risk::Normal => lost <= dealt,
                Risk::Bold => dealt > 0,
            }
    }

    /// Ticks between looks at its own feet after a cast. Careful is wide awake, normal is as quick
    /// as Easy, and bold stops to admire its work: some of the best explosions take both players.
    fn reaction(self) -> u8 {
        match self {
            Risk::Careful => 6,
            Risk::Normal => 20,
            Risk::Bold => 45,
        }
    }
}

/// What a `guided-3` script uses a shortcut for instead of a shot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Job {
    /// Get its caster somewhere better.
    Move,
    /// Put something between its caster and the rivals.
    Wall,
    /// Leave something that waits for whoever comes near.
    Trap,
}

/// When a script turns to a job.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum When {
    /// There is no good shot this turn.
    #[default]
    NoShot,
    /// It has less health than this.
    Hurt(u16),
    /// On its first turn.
    Opening,
    /// Not at all: the same script with its jobs switched off ([`LeagueStrategy::without_jobs`]).
    Never,
}

/// How a guided script came to its turn, for the log.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Thought {
    /// The rule that decided: `"shot"` for a good shot, `"hurt"`, `"opening"` or `"no_shot"` for a job,
    /// `"burning"` to get out of harm, `"nearest"` for the closest miss, `"nothing"` when nothing was worth
    /// casting.
    pub why: &'static str,
    /// It meant to walk or hop first.
    pub moves: bool,
}

/// Jobs by shortcut, `None` for a shot. The whole of `"jobs"` in a submission.
fn read_jobs(v: &serde_json::Value) -> Option<[Option<(Job, When)>; SLOTS]> {
    let mut out = [None; SLOTS];
    for (key, rule) in v.as_object()? {
        let slot = key
            .parse::<usize>()
            .ok()
            .filter(|n| n.to_string() == *key)?;
        let rule = rule.as_object()?;
        if rule
            .keys()
            .any(|k| !matches!(k.as_str(), "job" | "when" | "below"))
        {
            return None;
        }
        let below = match rule.get("below") {
            None => None,
            Some(v) => Some(u16::try_from(v.as_u64()?).ok().filter(|n| *n > 0)?),
        };
        let when = match (rule.get("when").map(|v| v.as_str()), below) {
            (None | Some(Some("no_shot")), None) => When::NoShot,
            (Some(Some("opening")), None) => When::Opening,
            (Some(Some("hurt")), Some(below)) => When::Hurt(below),
            _ => return None,
        };
        let job = match rule.get("job")?.as_str()? {
            "shot" if !rule.contains_key("when") && below.is_none() => None,
            "move" => Some((Job::Move, when)),
            "wall" => Some((Job::Wall, when)),
            "trap" => Some((Job::Trap, when)),
            _ => return None,
        };
        *out.get_mut(slot.checked_sub(1)?)? = job;
    }
    Some(out)
}

impl LeagueStrategy {
    /// League submissions number shortcuts from one. Require two permutations
    /// of all seven so that the bot cannot miss a ready shot.
    pub fn from_json(entry: &serde_json::Value) -> Option<Self> {
        let priority = |key: &str| {
            let order: [u8; SLOTS] = serde_json::from_value(entry.get(key)?.clone()).ok()?;
            let mut sorted = order;
            sorted.sort_unstable();
            if sorted != [1, 2, 3, 4, 5, 6, 7] {
                return None;
            }
            Some(order.map(|n| n - 1))
        };
        let power = u8::try_from(entry.get("power")?.as_u64()?).ok()?;
        if !(1..=100).contains(&power) {
            return None;
        }
        let lift = i16::try_from(entry.get("lift")?.as_i64()?).ok()?;
        let near = u16::try_from(entry.get("near")?.as_u64()?).ok()?;
        if !(-180..=180).contains(&lift) || near > 2048 {
            return None;
        }
        let mut aim = [Aim::default(); SLOTS];
        if let Some(overrides) = entry.get("aim") {
            for (key, rule) in overrides.as_object()? {
                let slot = key.parse::<usize>().ok()?;
                if slot.to_string() != *key {
                    return None;
                }
                let target = aim.get_mut(slot.checked_sub(1)?)?;
                for (field, value) in rule.as_object()? {
                    match field.as_str() {
                        "lift" => {
                            target.lift = Some(
                                i16::try_from(value.as_i64()?)
                                    .ok()
                                    .filter(|v| (-180..=180).contains(v))?,
                            )
                        }
                        "power" => {
                            target.power = Some(
                                u8::try_from(value.as_u64()?)
                                    .ok()
                                    .filter(|v| (1..=100).contains(v))?,
                            )
                        }
                        "min_distance" => {
                            target.min_distance =
                                u16::try_from(value.as_u64()?).ok().filter(|v| *v <= 2048)?
                        }
                        "max_distance" => {
                            target.max_distance =
                                Some(u16::try_from(value.as_u64()?).ok().filter(|v| *v <= 2048)?)
                        }
                        _ => return None,
                    }
                }
                if target
                    .max_distance
                    .is_some_and(|far| far < target.min_distance)
                {
                    return None;
                }
            }
        }
        let guided = match entry.get("pilot") {
            None => false,
            Some(v) if v == "guided" || v == "guided-2" || v == "guided-3" => true,
            Some(_) => return None,
        };
        let third = entry.get("pilot").is_some_and(|v| v == "guided-3");
        let second = third || entry.get("pilot").is_some_and(|v| v == "guided-2");
        let risk = match entry.get("risk").map(|v| v.as_str()) {
            None => second.then(Risk::default),
            Some(_) if !second => return None,
            Some(Some("careful")) => Some(Risk::Careful),
            Some(Some("normal")) => Some(Risk::Normal),
            Some(Some("bold")) => Some(Risk::Bold),
            Some(_) => return None,
        };
        let jobs = match entry.get("jobs") {
            None => [None; SLOTS],
            Some(v) if third => read_jobs(v)?,
            Some(_) => return None,
        };
        let stand = match entry.get("stand") {
            None => None,
            Some(v) => {
                let (min, max): (u16, u16) = serde_json::from_value(v.clone()).ok()?;
                if !guided || min > max || max > 2048 {
                    return None;
                }
                Some((min, max))
            }
        };
        Some(Self {
            near,
            guided,
            risk,
            stand,
            jobs,
            aim,
            close: priority("close")?,
            far: priority("far")?,
            lift,
            power,
        })
    }

    /// What this shortcut (from 0) is for: `"shot"`, `"move"`, `"wall"` or `"trap"`.
    pub fn job(&self, slot: u8) -> &'static str {
        match self.jobs.get(usize::from(slot)).copied().flatten() {
            None => "shot",
            Some((Job::Move, _)) => "move",
            Some((Job::Wall, _)) => "wall",
            Some((Job::Trap, _)) => "trap",
        }
    }

    /// The casts this script would consider for the job of `slot` where `seat` stands now, each played
    /// forward. An error if it can't even try. For the checker: a match never asks.
    pub fn job_trials(
        &self,
        sim: &Sim,
        info: &MatchInfo,
        seat: SeatId,
        slot: u8,
    ) -> Result<Vec<JobTrial>, JobMiss> {
        let all = sim.artificers();
        let me = all.iter().find(|a| a.seat == Some(seat) && a.alive);
        let (Some(me), Some(book)) = (me, info.book(seat)) else {
            return Err(JobMiss::NotReady);
        };
        jobs::trials(sim, info, self, book, me, slot)
    }

    /// The same script, never turning to a job. The shortcuts that have one stay idle, so the shots are the
    /// same and only the jobs differ.
    pub fn without_jobs(mut self) -> Self {
        for (_, when) in self.jobs.iter_mut().flatten() {
            *when = When::Never;
        }
        self
    }

    /// Whether this script aims by the guide, moves and retreats.
    pub fn guided(&self) -> bool {
        self.guided
    }

    /// Shortcuts allowed at this distance, in the entrant's order.
    fn order(&self, me: &ArtificerView, foe: &ArtificerView) -> impl Iterator<Item = u8> + '_ {
        let square = |px: u16| i64::from(px).pow(2);
        let d2 = i64::from(foe.pos.x - me.pos.x).pow(2) + i64::from(foe.pos.y - me.pos.y).pow(2);
        let list = if d2 <= square(self.near) {
            self.close
        } else {
            self.far
        };
        list.into_iter().filter(move |i| {
            let rule = self.aim[usize::from(*i)];
            self.jobs[usize::from(*i)].is_none()
                && d2 >= square(rule.min_distance)
                && rule.max_distance.is_none_or(|far| d2 <= square(far))
        })
    }

    /// Shortcuts whose job is wanted `now`, in the entrant's order for this distance.
    fn jobs_in_order(
        &self,
        me: &ArtificerView,
        foe: &ArtificerView,
        now: impl Fn(Job, When) -> bool,
    ) -> Vec<(u8, Job, When)> {
        let near = i64::from(self.near).pow(2)
            >= i64::from(foe.pos.x - me.pos.x).pow(2) + i64::from(foe.pos.y - me.pos.y).pow(2);
        let list = if near { self.close } else { self.far };
        list.into_iter()
            .filter_map(|slot| {
                let (job, when) = self.jobs[usize::from(slot)]?;
                (when != When::Never && now(job, when)).then_some((slot, job, when))
            })
            .collect()
    }

    /// The lift in degrees and power the entrant asked for. A Line aims straight by default.
    pub fn launch(&self, sim: &Sim, book: &Spellbook, slot: u8) -> (i16, u8) {
        let line = book
            .slot(slot)
            .and_then(|(spell, _)| spell.0.first())
            .and_then(|r| sim.tables().modules.get(usize::from(r.module)))
            .is_some_and(|m| m.id == "line");
        let own = self.aim[usize::from(slot)];
        (
            own.lift.unwrap_or(if line { 0 } else { self.lift }),
            own.power.unwrap_or(self.power),
        )
    }

    /// Take the first living opponent in actor order, cast the first ready
    /// spell in the applicable list, then end retreat immediately.
    pub fn input(&self, sim: &Sim, book: &Spellbook) -> TickInput {
        let pass = TickInput {
            act: Some(Act::EndTurn),
            ..TickInput::default()
        };
        let turn = sim.turn();
        if turn.phase != TurnPhase::Action {
            return pass;
        }
        let actors = sim.artificers();
        let Some(me) = actors.iter().find(|a| Some(a.id) == turn.active_artificer) else {
            return pass;
        };
        let Some(foe) = actors.iter().find(|a| a.team != me.team && a.alive) else {
            return pass;
        };
        let dx = foe.pos.x - me.pos.x;
        let dy = me.pos.y - foe.pos.y;
        let Some(slot) = self
            .order(me, foe)
            .find(|i| me.cooldowns[usize::from(*i)] == 0)
        else {
            return pass;
        };
        let (lift, power) = self.launch(sim, book, slot);
        let lift = 10 * i32::from(lift) * dx.signum();
        TickInput {
            aim: crate::angle_from_decideg(bearing(dx, dy) + lift),
            act: Some(Act::Cast { slot, power }),
            buttons: 0,
        }
    }
}

/// Runs one seat's strategy through a match. Archived scripts fire blind, exactly as they were
/// recorded. A guided one plans each turn once and then walks, casts and retreats like any bot.
#[derive(Clone, Debug)]
pub struct LeaguePilot {
    seat: SeatId,
    walker: Controller,
    thought: Option<Thought>,
}

impl LeaguePilot {
    pub fn new(seat: SeatId) -> Self {
        Self {
            seat,
            walker: Controller::new(seat),
            thought: None,
        }
    }

    /// How it came to the turn it planned last. `None` for a script that fires blind.
    pub fn thought(&self) -> Option<Thought> {
        self.thought
    }

    /// The input for this tick. Call only when the sim needs this seat's input.
    pub fn input(&mut self, sim: &Sim, info: &MatchInfo, script: &LeagueStrategy) -> TickInput {
        if !script.guided {
            return info
                .book(self.seat)
                .map_or_else(TickInput::default, |book| script.input(sim, book));
        }
        if self.walker.wants_plan(sim) {
            let (plan, thought) = guided::plan(sim, info, self.seat, script);
            self.thought = Some(thought);
            self.walker.set_plan(sim, &plan);
        }
        self.walker.input(sim, info)
    }
}

/// Pair by exact encoded book, including its name and material selections.
/// A custom book named after a winner does not inherit that winner's strategy.
pub fn league_entries(tables: &Tables) -> Vec<(Spellbook, LeagueStrategy)> {
    let entries =
        serde_json::from_str::<Vec<serde_json::Value>>(content::LEAGUE).unwrap_or_default();
    entries
        .iter()
        .filter_map(|entry| {
            let book = content::decode_spellbook_code(entry.get("code")?.as_str()?, tables).ok()?;
            // The client calls `LeagueStrategy::input`, which has no plan to follow.
            let strategy = LeagueStrategy::from_json(entry).filter(|s| !s.guided)?;
            Some((book, strategy))
        })
        .collect()
}

/// Vectoring CORDIC gives atan2 rounded to a tenth of a degree without
/// platform math libraries. Each step is round(atan(2^-i) * 1800/π * 2^36).
/// Scaling the input to 56 bits leaves room for CORDIC gain and enough
/// precision to preserve the league runner's rounding on every map offset.
fn bearing(dx: i32, dy: i32) -> i32 {
    const STEPS: [i64; 40] = [
        30923764531200,
        18255364163539,
        9645633064550,
        4896273952320,
        2457638268828,
        1230017204029,
        615158689535,
        307598116012,
        153801404733,
        76900995718,
        38450534528,
        19225271848,
        9612636497,
        4806318320,
        2403159169,
        1201579586,
        600789793,
        300394896,
        150197448,
        75098724,
        37549362,
        18774681,
        9387341,
        4693670,
        2346835,
        1173418,
        586709,
        293354,
        146677,
        73339,
        36669,
        18335,
        9167,
        4584,
        2292,
        1146,
        573,
        286,
        143,
        72,
    ];
    let shift = dx.unsigned_abs().max(dy.unsigned_abs()).leading_zeros() + 24;
    let mut x = i64::from(dx).abs() << shift;
    let mut y = i64::from(dy).abs() << shift;
    let mut theta = 0;
    for (i, delta) in STEPS.iter().enumerate() {
        if y == 0 {
            break;
        }
        let sign = y.signum();
        (x, y) = (x + sign * (y >> i), y - sign * (x >> i));
        theta += sign * delta;
    }
    let mut dd = ((theta + (1 << 35)) >> 36) as i32;
    if dx < 0 {
        dd = 1800 - dd;
    }
    if dy < 0 { -dd } else { dd }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sim::{MatchInit, Needs, Tables};
    use std::sync::Arc;

    #[test]
    fn all_map_offsets_match_the_original_league_rounding() {
        for dx in -1024i32..=1024 {
            for dy in -576i32..=576 {
                // Reference only. The shipped strategy uses integer math.
                let expected =
                    (f64::from(dy).atan2(f64::from(dx)).to_degrees() * 10.).round() as i32;
                assert_eq!(bearing(dx, dy), expected, "dx={dx} dy={dy}");
            }
        }
    }

    #[test]
    fn league_priorities_are_permutations_and_power_is_bounded() {
        let mut entry = serde_json::json!({
            "near": 120, "close": [1,2,3,4,5,6,7], "far": [7,6,5,4,3,2,1],
            "lift": -2, "power": 97
        });
        assert_eq!(LeagueStrategy::from_json(&entry).unwrap().far[0], 6);
        entry["power"] = 101.into();
        assert!(LeagueStrategy::from_json(&entry).is_none());
        entry["power"] = 70.into();
        entry["close"][0] = 4.into();
        assert!(LeagueStrategy::from_json(&entry).is_none());
    }

    #[test]
    fn slot_overrides_avoid_close_hazards_and_aim_independently() {
        let t = Arc::new(Tables::minimal());
        let mut init = MatchInit::duel(4, &t);
        init.config.phase_ticks.intro = 1;
        let book = init.seats[0].spellbook.clone();
        let mut sim = Sim::new(t, &init).unwrap();
        sim.tick(TickInput::default(), &mut vec![]);
        let mut entry = serde_json::json!({"near":100,"close":[1,2,3,4,5,6,7],"far":[1,2,3,4,5,6,7],"power":90,"lift":0,
            "aim":{"1":{"min_distance":300},"2":{"lift":12,"power":65}}});
        let s = LeagueStrategy::from_json(&entry).unwrap();
        let input = s.input(&sim, &book);
        assert_eq!(input.act, Some(Act::Cast { slot: 1, power: 65 }));
        assert_eq!(input.aim, crate::angle_from_decideg(120));
        for bad in [
            serde_json::json!({"8":{"lift":1}}),
            serde_json::json!({"0":{}}),
            serde_json::json!({"1":{"power":0}}),
            serde_json::json!({"2":{"script":"invalid"}}),
        ] {
            entry["aim"] = bad;
            assert!(LeagueStrategy::from_json(&entry).is_none());
        }
    }

    #[test]
    fn all_podium_scripts_fire_their_own_book_then_leave_retreat() {
        let content = content::load(&content::builtin::files()).unwrap();
        let tables = Arc::new(content::compile(&content).unwrap());
        let entries = league_entries(&tables);
        assert_eq!(entries.len(), 3);
        let books = content::league_books(&tables);
        for ((book, strategy), published) in entries.iter().zip(&books) {
            assert_eq!(book, published);
            let mut init = MatchInit::duel(9, &tables);
            init.config.phase_ticks.intro = 1;
            // Keep the target alive so this fixture exercises retreat even on a direct hit.
            init.config.hp = 1000;
            for s in &mut init.seats {
                s.spellbook = book.clone();
            }
            let mut sim = Sim::new(tables.clone(), &init).unwrap();
            let mut events = vec![];
            sim.tick(TickInput::default(), &mut events);
            assert!(matches!(sim.needs(), Needs::Input(_)));
            let tick = strategy.input(&sim, book);
            let actors = sim.artificers();
            let me = actors
                .iter()
                .find(|a| Some(a.id) == sim.turn().active_artificer)
                .unwrap();
            for (near, order) in [(0, strategy.far), (u16::MAX, strategy.close)] {
                let predicted = order
                    .into_iter()
                    .find(|slot| me.cooldowns[usize::from(*slot)] == 0)
                    .unwrap();
                let test = LeagueStrategy { near, ..*strategy };
                assert_eq!(
                    test.input(&sim, book).act,
                    Some(Act::Cast {
                        slot: predicted,
                        power: strategy.power
                    })
                );
            }
            sim.tick(tick, &mut events);
            assert_eq!(sim.turn().phase, TurnPhase::Retreat);
            sim.tick(strategy.input(&sim, book), &mut events);
            assert_eq!(sim.turn().phase, TurnPhase::Chaos);
        }
    }

    /// A real table set, level stone and one recipe in the first shortcut of both books.
    fn range(recipe: &str, gap: u16, wall: Option<u16>) -> (Sim, MatchInfo) {
        let content = content::load(&content::builtin::files()).unwrap();
        let t = Arc::new(content::compile(&content).unwrap());
        // With this seed seat 0 acts first.
        let mut init = MatchInit::duel(2, &t);
        init.config.phase_ticks.intro = 1;
        init.config.wind = sim::WindPreset::Calm;
        init.level = sim::Level::flat(512, 200);
        let id = |name: &str| {
            let at = t.materials.iter().position(|m| m.name == name).unwrap();
            sim::MatId(at as u8)
        };
        init.level.cells[512 * 150..512 * 199].fill(id("Stone"));
        if let Some(x) = wall {
            for y in 60..150 {
                let from = 512 * y + usize::from(x);
                init.level.cells[from..from + 6].fill(id("Stone"));
            }
        }
        init.level.spawns = vec![(120, 149), (120 + gap, 149)];
        for seat in &mut init.seats {
            let book = &mut seat.spellbook;
            for s in book.spells.iter_mut().chain(&mut book.ultimates) {
                s.0.clear();
            }
            book.spells[0] = content::starter::recipe(&t, 0, recipe).unwrap();
        }
        let mut sim = Sim::new(t, &init).unwrap();
        while sim.turn().phase == TurnPhase::TurnIntro {
            sim.tick(TickInput::default(), &mut vec![]);
        }
        assert_eq!(sim.turn().active_seat, Some(SeatId(0)));
        (sim, MatchInfo::from_init(&init))
    }

    /// Only the first shortcut may fire, so a decline is visible.
    fn guided_entry() -> serde_json::Value {
        let mut aim = serde_json::Map::new();
        for slot in 2..=7 {
            aim.insert(slot.to_string(), serde_json::json!({"min_distance": 2048}));
        }
        serde_json::json!({"pilot": "guided", "near": 0, "close": [1,2,3,4,5,6,7],
            "far": [1,2,3,4,5,6,7], "lift": 0, "power": 100, "aim": aim})
    }

    /// Play seat 0's turn. Its cast (aim, power) and the health each seat lost.
    fn one_turn(
        sim: &mut Sim,
        info: &MatchInfo,
        script: &LeagueStrategy,
    ) -> (Option<(i32, u8)>, [i32; 2]) {
        let mut pilot = LeaguePilot::new(SeatId(0));
        let before = sim.artificers();
        let turn = sim.turn().turn;
        let mut cast = None;
        while sim.turn().turn == turn && !matches!(sim.needs(), Needs::Finished(_)) {
            let input = match sim.needs() {
                Needs::Input(_) => pilot.input(sim, info, script),
                _ => TickInput::default(),
            };
            if let Some(Act::Cast { power, .. }) = input.act {
                cast = Some((crate::decideg_from_angle(input.aim), power));
            }
            sim.tick(input, &mut vec![]);
        }
        let after = sim.artificers();
        let lost = [0, 1].map(|i| i32::from(before[i].hp) - i32::from(after[i].hp));
        (cast, lost)
    }

    #[test]
    fn a_guided_fan_is_tilted_clear_of_the_ground_a_blind_one_hits() {
        let (mut sim, info) = range(&(strong("split") + &" range_up".repeat(9)), 60, None);
        let mut entry = guided_entry();
        let guided = LeagueStrategy::from_json(&entry).unwrap();
        entry.as_object_mut().unwrap().remove("pilot");
        let blind = LeagueStrategy::from_json(&entry).unwrap();
        let (cast, lost) = one_turn(&mut sim.clone(), &info, &blind);
        assert_eq!(cast, Some((0, 100)));
        assert!(lost[0] > 10, "the low rays hit the ground: {lost:?}");
        let blind = lost[0];
        let (cast, lost) = one_turn(&mut sim, &info, &guided);
        assert!(cast.is_some_and(|(aim, _)| (200..=600).contains(&aim)));
        // A spark of what it lights may still set the caster on fire.
        assert!(
            lost[0] * 2 < blind && lost[1] > lost[0],
            "{lost:?}, blind {blind}"
        );
    }

    /// Five exploding rays that pay for their shares: each has the Power and Size of a whole spell. Their
    /// reach is still shared.
    fn strong(split: &str) -> String {
        let (rays, whole) = ([split; 4].join(" "), " power_up size_up".repeat(20));
        format!("ball straight explosive {rays}{whole}")
    }

    #[test]
    fn a_spell_that_would_hit_its_caster_gives_way_to_the_next_one() {
        // However a five-way ring is turned, one ray explodes in the ground beside the caster.
        let ring = &strong("split_ring");
        let mut entry = guided_entry();
        entry["aim"].as_object_mut().unwrap().remove("2");
        let script = LeagueStrategy::from_json(&entry).unwrap();
        let (sim, info) = range(ring, 200, None);
        let (plan, _) = guided::plan(&sim, &info, SeatId(0), &script);
        assert!(
            matches!(plan.steps[..], [crate::Step::Cast { slot: 1, .. }]),
            "{plan:?}"
        );
    }

    #[test]
    fn a_guided_shot_goes_over_a_wall() {
        let script = LeagueStrategy::from_json(&guided_entry()).unwrap();
        let (mut sim, info) = range("ball explosive", 200, Some(200));
        let (cast, lost) = one_turn(&mut sim, &info, &script);
        assert!(cast.is_some_and(|(aim, _)| aim > 450), "{cast:?}");
        assert!(lost[0] == 0 && lost[1] > 0, "{lost:?}");
    }

    fn second(risk: Option<&str>) -> LeagueStrategy {
        let mut entry = guided_entry();
        entry["pilot"] = "guided-2".into();
        if let Some(risk) = risk {
            entry["risk"] = risk.into();
        }
        LeagueStrategy::from_json(&entry).unwrap()
    }

    /// Every way to throw this ring blows up beside its caster too, for about as much.
    #[test]
    fn only_a_bold_script_blows_itself_up_with_its_rival() {
        let ring = &strong("split_ring");
        for risk in ["careful", "normal"] {
            let (mut sim, info) = range(ring, 30, None);
            let (cast, lost) = one_turn(&mut sim, &info, &second(Some(risk)));
            assert_eq!((cast, lost), (None, [0, 0]), "{risk}");
        }
        let (mut sim, info) = range(ring, 30, None);
        let (cast, lost) = one_turn(&mut sim, &info, &second(Some("bold")));
        assert!(cast.is_some() && lost[0] >= 40 && lost[1] > 0, "{lost:?}");
    }

    /// The old pilot stands where its volcano comes down, and never risks one that close.
    #[test]
    fn a_normal_script_takes_a_winning_trade() {
        let volcano = "ball lob on_impact line volcano";
        let (mut sim, info) = range(volcano, 60, None);
        let (_, lost) = one_turn(&mut sim, &info, &second(None));
        assert!(lost[0] > 0 && lost[1] > lost[0], "{lost:?}");
        let (mut sim, info) = range(volcano, 60, None);
        let (_, lost) = one_turn(&mut sim, &info, &second(Some("careful")));
        assert!(lost[0] <= 4 && lost[1] > 0, "{lost:?}");
    }

    /// The same cloud of acid from the same spot. Normal walks out of it, bold is still watching.
    #[test]
    fn a_bold_script_stops_to_watch() {
        let lost = |risk| {
            let (mut sim, info) = range("gas element:Acid", 60, None);
            let (cast, lost) = one_turn(&mut sim, &info, &second(Some(risk)));
            (cast.unwrap(), lost)
        };
        let ((same, normal), (cast, bold)) = (lost("normal"), lost("bold"));
        assert_eq!(cast, same);
        // Three damage ticks of the mist apart.
        assert!(
            bold[0] - normal[0] >= 12 && bold[0] >= 15,
            "{normal:?} {bold:?}"
        );
    }

    /// The same shot bursts into electric fog near both casters. The first guided pilot stays in it (26 lost), and
    /// so would the second without its feet.
    #[test]
    fn the_second_pilot_gets_out_of_its_own_fog() {
        let fog = "ball on_impact gas element:Electricity size_up";
        let (sim, info) = range(fog, 45, None);
        let first = LeagueStrategy::from_json(&guided_entry()).unwrap();
        let (same, stayed) = one_turn(&mut sim.clone(), &info, &first);
        assert!(stayed[0] >= 15, "{stayed:?}");
        let (cast, lost) = one_turn(&mut sim.clone(), &info, &second(None));
        assert!(cast.is_some() && cast == same, "{cast:?}, not {same:?}");
        assert!(
            lost[0] * 2 <= stayed[0] && lost[1] > lost[0],
            "{lost:?}, the first {stayed:?}"
        );
    }

    #[test]
    fn only_the_second_pilot_has_a_risk() {
        assert_eq!(second(None).risk, Some(Risk::Normal));
        assert_eq!(second(Some("bold")).risk, Some(Risk::Bold));
        let mut entry = guided_entry();
        assert_eq!(LeagueStrategy::from_json(&entry).unwrap().risk, None);
        entry["risk"] = "bold".into();
        assert!(LeagueStrategy::from_json(&entry).is_none());
        entry["pilot"] = "guided-2".into();
        for bad in [serde_json::json!("reckless"), serde_json::json!(2)] {
            entry["risk"] = bad;
            assert!(LeagueStrategy::from_json(&entry).is_none());
        }
    }

    fn third(jobs: serde_json::Value) -> Option<LeagueStrategy> {
        let mut entry = guided_entry();
        entry["pilot"] = "guided-3".into();
        entry["jobs"] = jobs;
        LeagueStrategy::from_json(&entry)
    }

    #[test]
    fn jobs_are_read_as_written_and_nonsense_is_refused() {
        use serde_json::json;
        let script = third(json!({"5": {"job": "wall", "when": "hurt", "below": 60},
            "6": {"job": "trap"}, "7": {"job": "move", "when": "opening"}, "1": {"job": "shot"}}));
        let mut want = [None; SLOTS];
        want[4] = Some((Job::Wall, When::Hurt(60)));
        want[5] = Some((Job::Trap, When::NoShot));
        want[6] = Some((Job::Move, When::Opening));
        assert_eq!(script.unwrap().jobs, want);
        for bad in [
            json!({"8": {"job": "wall"}}),
            json!({"0": {"job": "wall"}}),
            json!({"5": {"job": "dance"}}),
            json!({"5": {"when": "hurt", "below": 60}}),
            json!({"5": {"job": "wall", "when": "hurt"}}),
            json!({"5": {"job": "wall", "below": 60}}),
            json!({"5": {"job": "wall", "when": "sometimes"}}),
            json!({"5": {"job": "wall", "wen": "opening"}}),
            json!({"5": {"job": "shot", "when": "opening"}}),
            json!(["wall"]),
        ] {
            assert!(third(bad.clone()).is_none(), "{bad}");
        }
        let mut old = guided_entry();
        old["pilot"] = "guided-2".into();
        old["jobs"] = json!({"5": {"job": "wall"}});
        assert!(
            LeagueStrategy::from_json(&old).is_none(),
            "round 3's pilot has no jobs"
        );
    }

    #[test]
    fn job_trials_refuses_an_unknown_slot() {
        let (sim, info) = range("ball", 100, None);
        let script = third(serde_json::json!({})).unwrap();
        for slot in [SLOTS as u8, u8::MAX] {
            assert!(matches!(
                script.job_trials(&sim, &info, SeatId(0), slot),
                Err(JobMiss::NotReady)
            ));
        }
        let trials = script.job_trials(&sim, &info, SeatId(0), 0).unwrap();
        assert!(trials.is_empty());
    }

    #[test]
    fn a_shortcut_with_a_job_is_never_fired_as_a_shot() {
        let (mut sim, info) = range("ball explosive", 100, None);
        let plain = third(serde_json::json!({})).unwrap();
        let second = one_turn(&mut sim.clone(), &info, &second(None));
        assert_eq!(
            one_turn(&mut sim.clone(), &info, &plain),
            second,
            "no jobs, no difference"
        );
        assert!(second.0.is_some());
        let all: serde_json::Map<_, _> = (1..=SLOTS)
            .map(|n| (n.to_string(), serde_json::json!({"job": "trap"})))
            .collect();
        let none = third(all.into()).unwrap();
        assert_eq!(one_turn(&mut sim, &info, &none), (None, [0, 0]));
    }

    /// The only shortcut has a job, on open ground with a rival `gap` px away: the world before and after
    /// the turn, and whether it was cast.
    fn at_work(recipe: &str, job: &str, gap: u16) -> (Sim, Sim, bool) {
        let (before, info) = range(recipe, gap, None);
        let script = third(serde_json::json!({"1": {"job": job}})).unwrap();
        let mut after = before.clone();
        let (cast, _) = one_turn(&mut after, &info, &script);
        (before, after, cast.is_some())
    }

    /// The log says which rule led to a turn, and a script with its jobs switched off never turns to one.
    #[test]
    fn a_turn_says_why_and_jobs_can_be_switched_off() {
        let wall = "ball create_terrain:Stone size_up size_up size_up";
        let (sim, info) = range(wall, 160, None);
        let why = |script: &LeagueStrategy| guided::plan(&sim, &info, SeatId(0), script).1.why;
        let entry = |when: &str| {
            let mut job = serde_json::json!({"job": "wall", "when": when});
            if when == "hurt" {
                job["below"] = 200.into();
            }
            third(serde_json::json!({ "1": job })).unwrap()
        };
        for when in ["no_shot", "hurt", "opening"] {
            let script = entry(when);
            assert_eq!((why(&script), script.job(0)), (when, "wall"));
            let off = script.without_jobs();
            assert_eq!(off.job(0), "wall", "the log still knows what it was for");
            let (cast, _) = one_turn(&mut sim.clone(), &info, &off);
            assert_eq!((why(&off), cast), ("nothing", None));
        }
        // Not hurt, but nothing to shoot either: better a wall now than a turn for nothing.
        let hurt = serde_json::json!({"job": "wall", "when": "hurt", "below": 1});
        let early = third(serde_json::json!({ "1": hurt })).unwrap();
        assert_eq!(why(&early), "no_shot");
        let (sim, info) = range("ball explosive", 100, None);
        let shot = third(serde_json::json!({})).unwrap();
        assert_eq!(guided::plan(&sim, &info, SeatId(0), &shot).1.why, "shot");
        assert_eq!(shot.job(0), "shot");
    }

    #[test]
    fn a_wall_goes_up_between_the_script_and_its_rival() {
        let wall = "ball create_terrain:Stone size_up size_up size_up";
        let (before, after, cast) = at_work(wall, "wall", 160);
        let at = |s: &Sim, i: usize| s.artificers()[i].pos;
        let sees = |s: &Sim| crate::world::line_of_sight(s, at(s, 1), at(s, 0)).is_none();
        assert!(cast && sees(&before) && !sees(&after));
        // A shot has no business here, however good.
        assert!(!at_work("ball explosive", "wall", 160).2);
    }

    #[test]
    fn a_move_takes_the_script_somewhere_better() {
        let (before, after, cast) = at_work("ball warp", "move", 60);
        let gap = |s: &Sim| {
            let [me, foe] = [0, 1].map(|i| s.artificers()[i].pos);
            crate::world::dist(me.x - foe.x, me.y - foe.y)
        };
        assert!(
            cast && gap(&after) >= gap(&before) + 24,
            "{} to {}",
            gap(&before),
            gap(&after)
        );
        assert!(!at_work("ball explosive", "move", 60).2);
    }

    #[test]
    fn a_trap_waits_for_a_rival_who_walks() {
        let trap = "ball sticky when_near ball explosive size_up size_up";
        let (_, after, cast) = at_work(trap, "trap", 160);
        assert!(cast);
        assert_eq!(after.artificers()[1].hp, 120, "it has not gone off yet");
        assert!(!after.bodies().is_empty(), "it is still there");
        // This one goes off at once and leaves nothing.
        assert!(!at_work("ball straight explosive", "trap", 160).2);
    }

    #[test]
    fn a_guided_script_leaves_the_fire_it_stands_in() {
        let script = LeagueStrategy::from_json(&guided_entry()).unwrap();
        let (mut sim, info) = range("ball", 200, None);
        let lava = sim
            .tables()
            .materials
            .iter()
            .position(|m| m.name == "Lava")
            .unwrap();
        for x in 116..126 {
            sim.paint_cell(x, 149, sim::MatId(lava as u8));
        }
        let me = |s: &Sim| s.artificers()[0];
        let hot = |s: &Sim| {
            matches!(
                crate::world::danger(s, &me(s)),
                Some(crate::world::Danger::Hot { .. })
            )
        };
        assert!(hot(&sim));
        let from = me(&sim).pos.x;
        let mut pilot = LeaguePilot::new(SeatId(0));
        while sim.turn().phase == TurnPhase::Action {
            let input = pilot.input(&sim, &info, &script);
            sim.tick(input, &mut vec![]);
        }
        assert!((me(&sim).pos.x - from).abs() >= 8 && !hot(&sim));
    }

    #[test]
    fn every_emitter_gets_a_guided_shot_and_plans_repeat_exactly() {
        let script = LeagueStrategy::from_json(&guided_entry()).unwrap();
        for recipe in [
            "ball",
            "line",
            "gas",
            "liquid:Water",
            "brush:Stone",
            "ball warp",
            "ball homing_drift airburst ball split_ring explosive",
            "ball black_hole",
        ] {
            let (sim, info) = range(recipe, 90, None);
            let before = sim.snapshot();
            let (plan, _) = guided::plan(&sim, &info, SeatId(0), &script);
            assert_eq!(plan, guided::plan(&sim, &info, SeatId(0), &script).0);
            assert_eq!(before, sim.snapshot(), "planning only reads");
            assert!(
                matches!(plan.steps.last(), Some(crate::Step::Cast { slot: 0, .. })),
                "{recipe}: {plan:?}"
            );
        }
    }

    #[test]
    fn distances_and_the_pilot_are_checked_and_never_reach_the_client() {
        let entry = guided_entry();
        let with = |key: &str, v: serde_json::Value| {
            let mut e = entry.clone();
            e[key] = v;
            LeagueStrategy::from_json(&e)
        };
        assert_eq!(
            with("stand", serde_json::json!([60, 120])).unwrap().stand,
            Some((60, 120))
        );
        for bad in [
            serde_json::json!([120, 60]),
            serde_json::json!([1]),
            serde_json::json!([0, 4000]),
        ] {
            assert!(with("stand", bad).is_none());
        }
        assert!(with("pilot", "clever".into()).is_none());
        assert!(
            with(
                "aim",
                serde_json::json!({"1": {"min_distance": 9, "max_distance": 8}})
            )
            .is_none()
        );
        // At exactly the maximum the key still fires. One pixel past it the next one does.
        let mut e = entry.clone();
        e.as_object_mut().unwrap().remove("pilot");
        let (sim, info) = range("ball", 200, None);
        for (far, slot) in [(200, 0), (199, 1)] {
            e["aim"] = serde_json::json!({"1": {"max_distance": far}});
            let act = LeagueStrategy::from_json(&e)
                .unwrap()
                .input(&sim, info.book(SeatId(0)).unwrap())
                .act;
            assert_eq!(act, Some(Act::Cast { slot, power: 100 }));
        }
    }
}
