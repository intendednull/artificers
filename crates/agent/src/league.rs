//! Play the same frozen strategy in a headless round or in a player's room.
//! All priorities, launch settings and the book travel together in the
//! season record. Only data from the bundled podium is loaded in clients.

use sim::{Act, SLOTS, Sim, Spellbook, Tables, TickInput, TurnPhase};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Aim {
    lift: Option<i16>,
    power: Option<u8>,
    min_distance: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeagueStrategy {
    near: u16,
    close: [u8; SLOTS],
    far: [u8; SLOTS],
    lift: i16,
    power: u8,
    aim: [Aim; SLOTS],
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
                        _ => return None,
                    }
                }
            }
        }
        Some(Self {
            near,
            aim,
            close: priority("close")?,
            far: priority("far")?,
            lift,
            power,
        })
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
        let d2 = i64::from(dx).pow(2) + i64::from(dy).pow(2);
        let priority = if d2 <= i64::from(self.near).pow(2) {
            self.close
        } else {
            self.far
        };
        let Some(slot) = priority.into_iter().find(|i| {
            me.cooldowns[usize::from(*i)] == 0
                && d2 >= i64::from(self.aim[usize::from(*i)].min_distance).pow(2)
        }) else {
            return pass;
        };
        let line = book
            .slot(slot)
            .and_then(|(spell, _)| spell.0.first())
            .and_then(|r| sim.tables().modules.get(usize::from(r.module)))
            .is_some_and(|m| m.id == "line");
        let profile = self.aim[usize::from(slot)];
        let lift =
            10 * i32::from(profile.lift.unwrap_or(if line { 0 } else { self.lift })) * dx.signum();
        TickInput {
            aim: crate::angle_from_decideg(bearing(dx, dy) + lift),
            act: Some(Act::Cast {
                slot,
                power: profile.power.unwrap_or(self.power),
            }),
            buttons: 0,
        }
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
            let strategy = LeagueStrategy::from_json(entry)?;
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
}
