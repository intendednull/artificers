//! Matched Tactical play and cast-level observations.
use super::*;

// The Lava control changes only the material. Three Ball variants, one
// carried double jet, three short-range double jets. All seven cost 100 in total.
const FULL: [&str; 7] = [
    "ball element:Acid on_impact liquid:Lava",
    "ball element:Acid range_up on_impact liquid:Lava",
    "ball element:Lava on_impact liquid:Acid size_up",
    "ball on_impact liquid:Acid liquid:Lava",
    "liquid:Acid liquid:Lava",
    "liquid:Acid range_up liquid:Lava",
    "liquid:Lava liquid:Acid range_up",
];

// The comparison keeps every detonation and projectile. Only
// substances change, so the common direct blast is still available.
const BURST: [&str; 7] = [
    "ball element:Gunpowder on_impact ball explosive liquid:Acid",
    "ball element:Gunpowder on_impact ball explosive gas element:Electricity",
    "ball element:Acid on_impact liquid:Lava",
    "ball element:Gunpowder on_impact liquid:Lava",
    "line element:Acid explosive",
    "ball element:Gunpowder explosive",
    "ball element:Acid explosive",
];

#[derive(Clone, Copy)]
enum Trial {
    Single(u16),
    Full,
    Burst,
    Choice,
}

impl Trial {
    fn equip(self, t: &Tables, book: &mut sim::Spellbook, mix: bool) {
        for s in book.spells.iter_mut().chain(&mut book.ultimates) {
            s.0.clear();
        }
        let mut put = |slot: u8, text: &str, acid: bool| {
            let recipe = if acid {
                text.to_owned()
            } else {
                text.replace("Acid", "Lava")
                    .replace("Gunpowder", "Lava")
                    .replace("Electricity", "Lava")
            };
            let spell = content::starter::recipe(t, usize::from(slot), &recipe).unwrap();
            assert!(
                sim::rune_activity(t, &spell.0)[..spell.0.len()]
                    .iter()
                    .all(|a| *a),
                "{recipe}"
            );
            *book.slot_mut(slot).unwrap().0 = spell;
        };
        let price = match self {
            Self::Single(p) => {
                put(0, &layers(p, true, "Acid", "Lava"), mix);
                p
            }
            Self::Full | Self::Burst => {
                let spells = if matches!(self, Self::Full) {
                    &FULL
                } else {
                    &BURST
                };
                for (i, s) in spells.iter().enumerate() {
                    put(i as u8, s, mix);
                }
                100
            }
            Self::Choice => {
                put(0, FULL[3], mix);
                put(1, FULL[3], !mix);
                40
            }
        };
        assert_eq!(sim::book_points(t, book), price);
        sim::validate_spellbook(t, book).unwrap();
    }
}

#[derive(Default)]
struct Exposure {
    casts: [u32; 7],
    // Victim's world damage after an equipped cast. The two contacts
    // can arrive on different frames of the same damage tick.
    ticks: u8,
    both: u8,
    any: u8,
    mask: u8,
    histogram: [u32; 11],
    hits: u32,
}

impl Exposure {
    fn next_tick(&mut self) {
        if self.ticks > 0 {
            self.both += u8::from(self.mask.count_ones() >= 2);
            self.any += u8::from(self.mask != 0);
            self.mask = 0;
            self.ticks -= 1;
            if self.ticks == 0 {
                self.record();
            }
        }
    }
    fn record(&mut self) {
        self.histogram[usize::from(self.both)] += 1;
        self.hits += u32::from(self.any > 0);
        self.both = 0;
        self.any = 0;
    }
    fn stop(&mut self) {
        if self.ticks > 0 {
            self.next_tick();
        }
        if self.ticks > 0 {
            self.record();
        }
        self.ticks = 0;
    }
}
// Pair the two seat assignments on the same map, wind and spawn order.
fn match_pair(t: &Arc<Tables>, map: &str, seed: u64, trial: Trial, turns: bool) {
    let bot = SeatKind::Bot(BotKind::Tactical);
    let mut spec = MatchSpec::duel(map, seed, bot, bot);
    if !turns {
        spec.config.mode = MatchMode::Live;
    }
    let (_, mut init, _) = harness::play::start(&spec).unwrap();
    for mixed in 0..2 {
        for (i, seat) in init.seats.iter_mut().enumerate() {
            trial.equip(t, &mut seat.spellbook, i == mixed);
        }
        let info = MatchInfo::from_init(&init);
        let mut sim = Sim::new(t.clone(), &init).unwrap();
        let first = sim.turn().active_seat.map_or(255, |s| s.0);
        let seats = [SeatId(0), SeatId(1)];
        let mut live = seats.map(|s| agent::LiveBot::new(BotKind::Tactical, s));
        let mut controllers = seats.map(Controller::new);
        let mut events = vec![];
        let mut taken = [[0u32; 6]; 2];
        let mut exposure = [Exposure::default(), Exposure::default()];
        let mut choices = [None; 2];
        let result = loop {
            if let Needs::Finished(outcome) = sim.needs() {
                break match outcome {
                    sim::Outcome::Win(team) if team == init.seats[mixed].team => "mixed",
                    sim::Outcome::Win(_) => "single",
                    sim::Outcome::Draw => "draw",
                };
            }
            if sim.tick_count() >= spec.max_ticks {
                break "timeout";
            }
            let turn = sim.turn().turn;
            events.clear();
            if turns {
                if let Needs::Input(s) = sim.needs() {
                    let ctl = &mut controllers[usize::from(s.0)];
                    if ctl.wants_plan(&sim) {
                        ctl.set_plan(&sim, &Bot::new(BotKind::Tactical, s).plan(&sim, &info));
                    }
                    let input = ctl.input(&sim, &info);
                    sim.tick(input, &mut events);
                    ctl.observe(&events);
                } else {
                    sim.tick(TickInput::default(), &mut events);
                }
            } else {
                let inputs = live.each_mut().map(|b| b.input(&sim, &info));
                sim.tick_multi(&inputs, &mut events);
            }
            if sim.stats().damage_tick {
                for e in &mut exposure {
                    e.next_tick();
                }
            }
            for event in &events {
                if let SimEvent::Cast {
                    artificer, slot, ..
                } = *event
                {
                    let i = usize::from(artificer.0);
                    let e = &mut exposure[i];
                    e.casts[usize::from(slot)] += 1;
                    e.stop();
                    if slot == 0 || matches!(trial, Trial::Full | Trial::Burst) {
                        e.ticks = 10;
                    }
                    choices[i].get_or_insert(slot);
                }
            }
            for e in &events {
                if let SimEvent::Damage {
                    artificer,
                    kind,
                    amount,
                    ticked,
                    ..
                } = *e
                {
                    let i = usize::from(artificer.0);
                    taken[i][kind as usize] += u32::from(amount);
                    let e = &mut exposure[1 - i];
                    if ticked && e.ticks > 0 {
                        e.mask |= match kind {
                            _ if matches!(trial, Trial::Burst) => 1 << kind as u8,
                            DamageKind::Burn => 1,
                            DamageKind::Corrode => 2,
                            _ => 0,
                        };
                    }
                }
            }
            if turns && sim.turn().turn != turn {
                for e in &mut exposure {
                    e.stop();
                }
            }
            if matches!(trial, Trial::Choice) && choices.iter().all(Option::is_some) {
                break "choice";
            }
        };
        for e in &mut exposure {
            e.stop();
        }
        let mode = if turns { "turns" } else { "live" };
        let points = match trial {
            Trial::Single(p) => p,
            Trial::Full | Trial::Burst => 100,
            Trial::Choice => 40,
        };
        let tag = match trial {
            Trial::Single(_) => "match",
            Trial::Full => "full",
            Trial::Burst => "burst",
            Trial::Choice => "choice",
        };
        for (i, e) in exposure.iter().enumerate() {
            println!(
                "window\t{tag}\t{mode}\t{points}\t{seed}\t{i}\t{}\t{:?}\t{}\t{:?}\t{}",
                i == mixed,
                e.casts,
                e.hits,
                e.histogram,
                choices[i].unwrap_or(255)
            );
        }
        if matches!(trial, Trial::Choice) {
            continue;
        }
        println!(
            "{tag}\t{seed}\t{map}\t{mode}\t{points}\t{mixed}\t{result}\t{}\t{}\t{}\t{:?}\t{:?}\t{first}",
            sim.tick_count(),
            exposure[mixed].casts.iter().sum::<u32>(),
            exposure[1 - mixed].casts.iter().sum::<u32>(),
            taken[mixed],
            taken[1 - mixed]
        );
    }
}

pub(super) fn matches(t: &Arc<Tables>, part: usize, parts: usize, seed: u64) {
    let mut index = 0;
    for (i, (map, _)) in content::builtin::LEVELS.iter().enumerate() {
        for &(points, _) in SETS {
            for turns in [false, true] {
                if index % parts == part {
                    match_pair(t, map, seed + i as u64, Trial::Single(points), turns);
                }
                index += 1;
            }
        }
    }
}

pub(super) fn audit(t: &Arc<Tables>, part: usize, parts: usize, seed: u64) {
    matches(t, part, parts, 8401);
    // Both assignments on all 15 maps. Twelve seeds per map in turns,
    // six in Live. Choice probes use both slot orders on both seats.
    for index in (part..270).step_by(parts) {
        let map = content::builtin::LEVELS[index % content::builtin::LEVELS.len()].0;
        let trial_seed = seed + (index % 180) as u64;
        match_pair(t, map, trial_seed, Trial::Full, index < 180);
        if index < 60 {
            match_pair(t, map, trial_seed, Trial::Choice, index < 30);
        }
    }
}

pub(super) fn impact(t: &Arc<Tables>, part: usize, parts: usize, seed: u64) {
    for index in (part..270).step_by(parts) {
        let map = content::builtin::LEVELS[index % content::builtin::LEVELS.len()].0;
        let trial_seed = seed + (index % 180) as u64;
        match_pair(t, map, trial_seed, Trial::Burst, index < 180);
        if index < 180 {
            match_pair(t, map, trial_seed, Trial::Full, true);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_frame_overlap_and_an_interrupted_window_count_once() {
        let mut e = Exposure {
            ticks: 10,
            ..Default::default()
        };
        e.mask |= 1;
        e.mask |= 2;
        e.next_tick();
        e.mask |= 1;
        e.stop();
        e.stop();
        assert_eq!((e.hits, e.histogram[1]), (1, 1));
        e.ticks = 10;
        for _ in 0..10 {
            e.mask |= 3;
            e.next_tick();
        }
        e.stop();
        assert_eq!((e.hits, e.histogram[10]), (2, 1));
        assert_eq!(e.histogram.iter().sum::<u32>(), 2);
    }

    #[test]
    fn all_seven_spells_have_a_same_price_control() {
        let (t, _) = harness::play::content().unwrap();
        let mut a = t.default_spellbook.clone();
        let mut b = a.clone();
        for trial in [Trial::Full, Trial::Burst] {
            trial.equip(&t, &mut a, true);
            trial.equip(&t, &mut b, false);
            for slot in 0..sim::SLOTS as u8 {
                let mixed = &a.slot(slot).unwrap().0.0;
                let single = &b.slot(slot).unwrap().0.0;
                assert_ne!(mixed, single);
                assert_eq!(sim::spell_points(&t, mixed), sim::spell_points(&t, single));
            }
        }
    }
}
