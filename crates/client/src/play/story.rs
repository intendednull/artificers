//! How a trial by the leader's rules was decided, in one line under the winner, and whom a cast took a life from.
//! The cast log's recorder keeps it, so the summary and the replay viewer read the same. It says nothing that
//! this page has not seen.

use sim::{
    ArtificerId, DamageCause, KNOCKOUT_CREDIT_TICKS, Outcome, SeatId, Sim, SimEvent, TeamId,
};

/// What an Artificer was hurt by last.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Hurt {
    /// Nobody's: lava, a fall, a pool that nobody owns.
    #[default]
    World,
    Themselves,
    /// Somebody may have had a hand in it, and the simulation doesn't say who.
    Unclear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Fall {
    victim: SeatId,
    hurt: Hurt,
    /// Who gets the knockout, and the slot of their cast if it is known.
    by: Option<(SeatId, Option<u8>)>,
}

/// A life that `by` took at tick `at` with the cast of tick `cast`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Steal {
    by: SeatId,
    cast: u32,
    at: u32,
    from: SeatId,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Ending {
    tick: u32,
    winners: Vec<SeatId>,
    falls: Vec<Fall>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Story {
    teams: Vec<TeamId>,
    /// The first tick this page has seen of the match.
    from: u32,
    /// Bit per seat that has hurt somebody else.
    fought: u16,
    /// By [`ArtificerId`].
    last_hurt: Vec<Hurt>,
    /// The knockouts of the tick in hand.
    falls: Vec<Fall>,
    steals: Vec<Steal>,
    ending: Option<Ending>,
    outcome: Option<Outcome>,
}

fn bit(seat: SeatId) -> u16 {
    1u16.checked_shl(u32::from(seat.0)).unwrap_or(0)
}

fn seat_of(sim: &Sim, id: ArtificerId) -> Option<SeatId> {
    let all = sim.artificers();
    all.iter().find(|a| a.id == id).and_then(|a| a.seat)
}

/// Two players of one name, as two bots of a kind, get their number from the health cards.
pub(crate) fn told_apart(names: &[String]) -> Vec<String> {
    // One without a name is called by their number anyway.
    let twice = |name: &String| !name.is_empty() && names.iter().filter(|n| *n == name).count() > 1;
    (names.iter().enumerate())
        .map(|(i, name)| {
            if twice(name) {
                format!("P{} {name}", i + 1)
            } else {
                name.clone()
            }
        })
        .collect()
}

impl Story {
    pub fn new(teams: Vec<TeamId>, from: u32) -> Self {
        Self {
            teams,
            from,
            fought: 0,
            last_hurt: Vec::new(),
            falls: Vec::new(),
            steals: Vec::new(),
            ending: None,
            outcome: None,
        }
    }

    /// Takes in what a tick hurts, before its knockouts.
    pub fn note(&mut self, sim: &Sim, events: &[SimEvent]) {
        self.falls.clear();
        // Whatever still hits somebody without health is reported too, so in one tick only what all agree on is sure.
        let mut now = 0u16;
        for e in events {
            let SimEvent::Damage {
                artificer,
                by,
                amount: 1..,
                cause,
                ..
            } = *e
            else {
                continue;
            };
            let own = seat_of(sim, artificer);
            let hurt = match by {
                None if cause == DamageCause::Crush => Hurt::Unclear,
                None => Hurt::World,
                Some(by) if own == Some(by) => Hurt::Themselves,
                Some(by) => {
                    self.fought |= bit(by);
                    Hurt::Unclear
                }
            };
            let i = usize::from(artificer.0);
            if self.last_hurt.len() <= i {
                self.last_hurt.resize(i + 1, Hurt::World);
            }
            let first = now & bit(SeatId(artificer.0)) == 0;
            now |= bit(SeatId(artificer.0));
            self.last_hurt[i] = if first || self.last_hurt[i] == hurt {
                hurt
            } else {
                Hurt::Unclear
            };
        }
    }

    /// A knockout, with whom it goes to by the rules and the tick and slot of their cast.
    pub fn fell(
        &mut self,
        sim: &Sim,
        event: &SimEvent,
        by: Option<SeatId>,
        cast: Option<(u32, u8)>,
        events: &[SimEvent],
    ) {
        let (id, out) = match *event {
            SimEvent::Knockout { artificer, .. } => (artificer, false),
            SimEvent::RingOut { artificer, .. } => (artificer, true),
            _ => return,
        };
        let Some(victim) = seat_of(sim, id) else {
            return;
        };
        let last = self.last_hurt.get_mut(usize::from(id.0));
        let last = last.map(std::mem::take).unwrap_or_default();
        // Out of the arena nothing else finishes them.
        let hurt = if out { Hurt::World } else { last };
        if sim.live_life(id).is_some_and(|l| l.lives == 0) {
            let by = by.map(|by| (by, cast.map(|c| c.1)));
            self.falls.push(Fall { victim, hurt, by });
        }
        let taker = events.iter().find_map(|e| match *e {
            SimEvent::LifeTaken {
                artificer, from, ..
            } if from == id => seat_of(sim, artificer),
            _ => None,
        });
        if let (Some(taker), Some((cast, _))) = (taker.filter(|t| by == Some(*t)), cast) {
            self.steals.push(Steal {
                by: taker,
                cast,
                at: sim.tick_count(),
                from: victim,
            });
        }
    }

    pub fn ended(&mut self, tick: u32, outcome: Outcome) {
        self.outcome = Some(outcome);
        let Outcome::Win(team) = outcome else {
            return;
        };
        let of_team = |s: SeatId| self.teams.get(usize::from(s.0)) == Some(&team);
        let mut falls = std::mem::take(&mut self.falls);
        falls.retain(|f| !of_team(f.victim));
        // The last rival can also have left the room, which is no fall.
        if falls.is_empty() {
            return;
        }
        let seats = (0..self.teams.len()).map(|i| SeatId(i as u8)); // ≤ MAX_SEATS
        self.ending = Some(Ending {
            tick,
            winners: seats.filter(|s| of_team(*s)).collect(),
            falls,
        });
    }

    /// Who won, as far as the simulation has come.
    pub fn winner(&self, names: &[String]) -> Option<String> {
        match self.outcome? {
            Outcome::Win(team) => {
                let won = (self.teams.iter().enumerate()).filter(|(_, t)| **t == team);
                let won: Vec<_> = won.map(|(i, _)| name(names, SeatId(i as u8))).collect(); // ≤ MAX_SEATS
                (!won.is_empty()).then(|| format!("Winner · {}", won.join(" & ")))
            }
            Outcome::Draw => Some("Draw".to_owned()),
        }
    }

    /// The names of those whom the cast of `by` at tick `cast` has taken a life from until tick `now`.
    pub fn stolen(&self, by: SeatId, cast: u32, now: u32, names: &[String]) -> Vec<String> {
        let of_cast = |s: &&Steal| s.by == by && s.cast == cast && s.at <= now;
        let from = self.steals.iter().filter(of_cast).map(|s| s.from);
        from.map(|s| name(names, s)).collect()
    }

    /// How the match was decided. `spell` names a slot of a seat's book.
    pub fn why(&self, names: &[String], spell: impl Fn(SeatId, u8) -> String) -> Option<String> {
        let end = self.ending.as_ref()?;
        let time = ui::model::format_tick_mmss(end.tick);
        // More names than two would fill the line.
        let all: Vec<_> = end.falls.iter().map(|f| name(names, f.victim)).collect();
        let many = all.len() > 2;
        let last = if many {
            format!("the last {} rivals", all.len())
        } else {
            all.join(" and ")
        };
        let fell = if many { "fell at once" } else { "fell last" };
        if self.from == 0 && end.winners.iter().all(|w| self.fought & bit(*w) == 0) {
            let winners: Vec<_> = end.winners.iter().map(|w| name(names, *w)).collect();
            let winners = if winners.len() > 2 {
                "the winners".to_owned()
            } else {
                winners.join(" and ")
            };
            return Some(format!(
                "The Art of Waiting: {winners} hit nobody, and {last} {fell} at {time}"
            ));
        }
        let first = end.falls[0];
        let same = end.falls.iter().all(|f| f.by == first.by);
        if let Some((by, slot)) = first.by.filter(|_| same) {
            let rivals = match all.len() {
                1 => ", the last rival",
                2 => ", the last rivals",
                _ => "",
            };
            let with = slot.map_or_else(String::new, |s| format!(", with {}", spell(by, s)));
            let by = name(names, by);
            return Some(format!("{time} · {by} knocked out {last}{rivals}{with}"));
        }
        // A page that came in just before the end can have missed whose it was.
        let sure = self.from == 0 || end.tick.wrapping_sub(self.from) > KNOCKOUT_CREDIT_TICKS;
        let every = |hurt: Hurt| sure && end.falls.iter().all(|f| f.by.is_none() && f.hurt == hurt);
        let hand = if every(Hurt::World) {
            ", by nobody's hand"
        } else if every(Hurt::Themselves) {
            ", by their own hand"
        } else {
            ""
        };
        Some(format!("{time} · {last} {fell}{hand}"))
    }
}

fn name(names: &[String], seat: SeatId) -> String {
    let i = usize::from(seat.0);
    let known = names.get(i).filter(|n| !n.is_empty()).cloned();
    known.unwrap_or_else(|| format!("Artificer {}", i + 1))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fall(victim: u8, by: Option<(u8, Option<u8>)>, hurt: Hurt) -> Fall {
        Fall {
            victim: SeatId(victim),
            hurt,
            by: by.map(|(s, slot)| (SeatId(s), slot)),
        }
    }

    /// Everybody for themselves unless `teams` says otherwise. The first one wins at 1:59.
    fn told(teams: &[u8], fought: u16, from: u32, falls: Vec<Fall>) -> Option<String> {
        let names = [
            "Mara",
            "Theo",
            "Easy Bot",
            "Nina",
            "Easy Bot",
            "Tactical Bot",
        ];
        let names = told_apart(&names.map(String::from));
        let mut story = Story::new(teams.iter().map(|t| TeamId(*t)).collect(), from);
        (story.fought, story.falls) = (fought, falls);
        story.ended(119 * sim::TICKS_PER_SECOND, Outcome::Win(TeamId(0)));
        story.why(&names, |seat, slot| format!("Spell {}{slot}", seat.0))
    }

    #[test]
    fn the_line_says_what_is_known_and_no_more() {
        const ALONE: [u8; 6] = [0, 1, 2, 3, 4, 5];
        let nobody = |victim| fall(victim, None, Hurt::World);
        let cases: [(u16, u32, Vec<Fall>, &str); 14] = [
            (
                1,
                0,
                vec![fall(3, Some((0, Some(4))), Hurt::Unclear)],
                "1:59 · Mara knocked out Nina, the last rival, with Spell 04",
            ),
            // Somebody already out is named the same way.
            (
                1,
                0,
                vec![fall(3, Some((1, Some(2))), Hurt::World)],
                "1:59 · Theo knocked out Nina, the last rival, with Spell 12",
            ),
            (
                1,
                0,
                vec![fall(3, Some((0, None)), Hurt::World)],
                "1:59 · Mara knocked out Nina, the last rival",
            ),
            (
                0,
                0,
                vec![nobody(2)],
                "The Art of Waiting: Mara hit nobody, and P3 Easy Bot fell last at 1:59",
            ),
            (
                0,
                0,
                vec![fall(3, Some((1, Some(2))), Hurt::World)],
                "The Art of Waiting: Mara hit nobody, and Nina fell last at 1:59",
            ),
            (
                1,
                0,
                vec![nobody(2)],
                "1:59 · P3 Easy Bot fell last, by nobody's hand",
            ),
            (
                1,
                0,
                vec![fall(3, None, Hurt::Themselves)],
                "1:59 · Nina fell last, by their own hand",
            ),
            // A piece somebody may have cut loose.
            (
                1,
                0,
                vec![fall(3, None, Hurt::Unclear)],
                "1:59 · Nina fell last",
            ),
            (
                1,
                0,
                vec![nobody(1), nobody(3)],
                "1:59 · Theo and Nina fell last, by nobody's hand",
            ),
            (
                1,
                0,
                vec![nobody(1), fall(3, Some((0, None)), Hurt::World)],
                "1:59 · Theo and Nina fell last",
            ),
            (
                1,
                0,
                [1, 2, 3]
                    .map(|v| fall(v, Some((0, Some(1))), Hurt::World))
                    .into(),
                "1:59 · Mara knocked out the last 3 rivals, with Spell 01",
            ),
            // A page that came in late can't say that somebody hit nobody.
            (
                0,
                600,
                vec![nobody(3)],
                "1:59 · Nina fell last, by nobody's hand",
            ),
            // Nor, just before the end, that nobody had a hand in it.
            (0, 118 * 60, vec![nobody(3)], "1:59 · Nina fell last"),
            (
                0,
                118 * 60,
                vec![fall(3, Some((0, None)), Hurt::World)],
                "1:59 · Mara knocked out Nina, the last rival",
            ),
        ];
        for (fought, from, falls, want) in cases {
            assert_eq!(told(&ALONE, fought, from, falls).as_deref(), Some(want));
        }
        // The last rival left the room, or the winners' own side fell in that tick.
        assert_eq!(told(&ALONE, 1, 0, vec![]), None);
        assert_eq!(told(&ALONE, 1, 0, vec![nobody(0)]), None);
        // Two on a side, and then one of them fought.
        let pairs = [0, 0, 1, 1];
        assert_eq!(
            told(&pairs, 0, 0, vec![nobody(3)]).as_deref(),
            Some("The Art of Waiting: Mara and Theo hit nobody, and Nina fell last at 1:59")
        );
        assert_eq!(
            told(&pairs, 2, 0, vec![nobody(3)]).as_deref(),
            Some("1:59 · Nina fell last, by nobody's hand")
        );
    }

    #[test]
    fn the_longest_line_is_no_longer_than_the_layout_tests_draw() {
        let names = vec!["M".repeat(content::profile::DISPLAY_NAME_MAX); 6];
        let names = told_apart(&names);
        let most = ui::model::message_limit(ui::ids::READOUT_POST_WHY.0);
        for teams in [[0, 1, 2, 3, 4, 5], [0, 0, 1, 1, 2, 2], [0, 0, 0, 1, 1, 1]] {
            for falls in 1..=3u8 {
                for (fought, by) in [(0, None), (1, None), (1, Some((0, Some(1))))] {
                    let mut story = Story::new(teams.map(TeamId).into(), 0);
                    story.fought = fought;
                    let last = (6 - falls)..6;
                    story.falls = last.map(|v| fall(v, by, Hurt::Themselves)).collect();
                    story.ended(3_599 * sim::TICKS_PER_SECOND, Outcome::Win(TeamId(0)));
                    let spell = |_, _| "W".repeat(sim::Spellbook::NAME_MAX);
                    let line = story.why(&names, spell).unwrap();
                    assert!(line.chars().count() <= most, "{line}");
                }
            }
        }
    }

    /// Lava still burns whoever a piece or their own bomb has just finished.
    #[test]
    fn what_a_tick_disagrees_on_is_not_claimed() {
        let (sim, _) = crate::play::tests::a_four_player_fight();
        let me = sim.artificers()[1];
        let hurt = |by, cause| SimEvent::Damage {
            artificer: me.id,
            amount: 5,
            kind: sim::DamageKind::Impact,
            at: me.pos,
            cause,
            by,
            ticked: false,
        };
        let own = hurt(me.seat, DamageCause::Blast);
        let lava = hurt(None, DamageCause::Tide);
        let piece = hurt(None, DamageCause::Crush);
        let cases = [
            (vec![own.clone(), own.clone()], Hurt::Themselves),
            (vec![lava.clone(), lava.clone()], Hurt::World),
            (vec![own.clone(), lava.clone()], Hurt::Unclear),
            (vec![lava.clone(), own.clone()], Hurt::Unclear),
            (vec![piece, lava.clone()], Hurt::Unclear),
        ];
        for (events, want) in cases {
            let mut story = Story::new(vec![TeamId(0); 4], 0);
            // An earlier tick doesn't count.
            story.note(&sim, std::slice::from_ref(&own));
            story.note(&sim, &events);
            assert_eq!(story.last_hurt[usize::from(me.id.0)], want, "{events:?}");
            assert_eq!(story.fought, 0);
        }
    }

    #[test]
    fn a_stolen_life_shows_only_once_it_is_stolen() {
        let names = ["Mara", "Nina"].map(String::from);
        let mut story = Story::new(vec![TeamId(0), TeamId(1)], 0);
        let (by, from) = (SeatId(0), SeatId(1));
        let (cast, at) = (1_200, 1_440);
        story.steals.push(Steal { by, cast, at, from });
        assert!(story.stolen(by, cast, 1_439, &names).is_empty());
        assert_eq!(story.stolen(by, cast, 1_440, &names), ["Nina"]);
        assert!(story.stolen(from, cast, 1_440, &names).is_empty());
    }

    #[test]
    fn the_winner_is_who_the_simulation_says() {
        let names = ["Mara", "Nina", "Theo"].map(String::from);
        let mut story = Story::new([0, 1, 0].map(TeamId).into(), 0);
        assert_eq!(story.winner(&names), None);
        story.ended(60, Outcome::Win(TeamId(0)));
        assert_eq!(
            story.winner(&names).as_deref(),
            Some("Winner · Mara & Theo")
        );
        story.ended(60, Outcome::Win(TeamId(7)));
        assert_eq!(story.winner(&names), None);
        story.ended(60, Outcome::Draw);
        assert_eq!(story.winner(&names).as_deref(), Some("Draw"));
    }

    #[test]
    fn only_shared_names_get_a_number() {
        assert_eq!(told_apart(&[String::new(), String::new()]), ["", ""]);
        let names = ["Mara", "Easy Bot", "Nina", "Easy Bot"].map(String::from);
        assert_eq!(
            told_apart(&names),
            ["Mara", "P2 Easy Bot", "Nina", "P4 Easy Bot"]
        );
    }
}
