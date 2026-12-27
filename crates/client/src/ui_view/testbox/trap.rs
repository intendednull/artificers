//! Give a waiting trap one passer-by. All movement, contact and detonation
//! still belong to the sandbox, including when a trap is out of reach.
use super::*;
use sim::{TICKS_PER_SECOND, buttons};

const CASTER: ArtificerId = ArtificerId(0);
const DUMMY: ArtificerId = ArtificerId(1);

#[derive(PartialEq, Eq, Copy, Clone)]
enum Trap {
    Mine(u32),
    Sensor(u32),
}

#[derive(Default)]
pub(super) struct Walk {
    previous: Vec<Trap>,
    approach: Option<(Trap, u8)>,
}

pub(super) fn starts_with_mine(tables: &Tables, spell: &SpellRef) -> bool {
    let first = spell.0.iter().enumerate().find_map(|(index, rune)| {
        let module = tables.modules.get(usize::from(rune.module))?;
        matches!(module.kind, ModuleKind::Delivery(_)).then_some(index)
    });
    first
        .is_some_and(|index| sim::emitter_kind(tables, &spell.0, index) == Some(DeliveryKind::Mine))
}

fn control(id: ArtificerId) -> Act {
    Act::Sandbox(SandboxOp::Control { artificer: id })
}

pub(super) fn return_control(sim: &Sim) -> Option<TickInput> {
    (sim.turn().active_artificer == Some(DUMMY)
        && sim.artificers().first().is_some_and(|a| a.alive))
    .then(|| TickInput {
        act: Some(control(CASTER)),
        ..default()
    })
}

impl Walk {
    pub(super) fn before_cast(sim: &Sim) -> Self {
        // Manual shots can share a cavern. Include mines still in flight.
        let previous = sim
            .body_adornments()
            .filter(|b| b.mine)
            .map(|b| Trap::Mine(b.id))
            .chain(
                sim.pending_triggers()
                    .filter(|t| !t.on_expire)
                    .map(|t| Trap::Sensor(t.id)),
            )
            .collect();
        Self {
            previous,
            approach: None,
        }
    }

    pub(super) fn input(&mut self, sim: &Sim, elapsed: u32, aim: u16) -> TickInput {
        let mut input = TickInput { aim, ..default() };
        // Give the spell a second to work on its own. Bound the walk even
        // when terrain blocks the route or the trap is high on a wall.
        if (TICKS_PER_SECOND..4 * TICKS_PER_SECOND).contains(&elapsed)
            && let Some(buttons) = self.approach(sim)
        {
            input.buttons = buttons;
            if sim.turn().active_artificer != Some(DUMMY) {
                input.act = Some(control(DUMMY));
            }
        } else if let Some(back) = return_control(sim) {
            input = back;
        }
        input
    }

    fn approach(&mut self, sim: &Sim) -> Option<u8> {
        let mut waiting = sim
            .body_adornments()
            .filter(|b| b.mine && b.planted && b.sensor_armed)
            .map(|b| (Trap::Mine(b.id), b.at.x))
            .chain(
                sim.pending_triggers()
                    .filter(|t| !t.on_expire)
                    .map(|t| (Trap::Sensor(t.id), t.at.x)),
            );
        let (trap, x) = waiting.find(|(id, _)| match self.approach {
            Some((target, _)) => *id == target,
            None => !self.previous.contains(id),
        })?;
        let actors = sim.artificers();
        let [caster, dummy] = actors.as_slice() else {
            return None;
        };
        if !caster.alive || !dummy.alive {
            return None;
        }
        let button = match x.cmp(&dummy.pos.x) {
            std::cmp::Ordering::Less => buttons::LEFT,
            std::cmp::Ordering::Greater => buttons::RIGHT,
            std::cmp::Ordering::Equal => return None,
        };
        // Never turn around to chase a drifting cloud.
        let (_, direction) = *self.approach.get_or_insert((trap, button));
        (button == direction).then_some(button)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn preview(recipe: &str) -> LiveTestbox {
        let t = &crate::play::real_catalog().tables;
        let mut book = t.default_spellbook.clone();
        book.spells[0] = content::starter::recipe(t, 0, recipe).unwrap();
        let mut tb = LiveTestbox::default();
        tb.reset(t, &book, 0);
        assert!(tb.spell_valid);
        tb
    }

    fn world(tb: &LiveTestbox) -> &Sim {
        tb.sim.as_ref().unwrap()
    }

    const MINE: &str = "ball when_near explosive gas element:Acid";

    #[test]
    fn the_dummy_sets_off_a_real_mine_and_returns_control() {
        let mut tb = preview(MINE);
        tb.cast_now(tb.last_aim, tb.last_power);
        let start = world(&tb).artificers()[1].pos.x;
        for _ in 0..TICKS_PER_SECOND {
            tb.step_one_tick();
            assert_eq!(world(&tb).artificers()[1].pos.x, start);
        }
        let mine = world(&tb)
            .body_adornments()
            .find(|b| b.mine && b.planted)
            .unwrap();
        for _ in 0..120 {
            tb.step_one_tick();
            if tb
                .events
                .iter()
                .any(|e| matches!(e, SimEvent::Impact { body, .. } if body.0 == mine.id))
            {
                assert!(world(&tb).artificers()[1].pos.x < start);
                assert!(tb.dummy_hp < DUMMY_HP);
                tb.step_one_tick();
                assert_eq!(world(&tb).turn().active_artificer, Some(CASTER));
                return;
            }
        }
        panic!(
            "mine at {:?}, dummy at {:?}",
            mine.at,
            world(&tb).artificers()[1].pos
        );
    }

    #[test]
    fn a_click_during_the_walk_belongs_to_the_caster() {
        let mut tb = preview(MINE);
        tb.cast_now(0, 55);
        for _ in 0..100 {
            tb.step_one_tick();
            if world(&tb).turn().active_artificer == Some(DUMMY) {
                break;
            }
        }
        assert_eq!(world(&tb).turn().active_artificer, Some(DUMMY));
        tb.cast_now(16384, 80);
        assert!(tb.events.iter().any(|e| matches!(
            e,
            SimEvent::Cast {
                artificer: CASTER,
                ..
            }
        )));
        assert_eq!(world(&tb).turn().active_artificer, Some(CASTER));
        // The old floor mine is still there. Only the new ceiling mine is eligible.
        let old = world(&tb).body_adornments().find(|b| b.planted).unwrap().id;
        assert!(tb.walk.previous.contains(&Trap::Mine(old)));
        for _ in 0..SETTLE_TICKS {
            tb.step_one_tick();
        }
        assert_eq!(world(&tb).turn().active_artificer, Some(CASTER));
        assert!(
            world(&tb)
                .body_adornments()
                .any(|b| b.mine && b.sensor_armed)
        );
    }

    #[test]
    fn a_waiting_wire_releases_its_payload_on_contact() {
        let mut tb = preview("brush:Water when_near ball");
        let stroke = sim::Stroke::from_slice(&[(70, 89), (72, 89)]).unwrap();
        tb.ticks_since_fire = 0;
        tb.step_sim_only(TickInput {
            act: Some(Act::CastStroke { slot: 0, stroke }),
            ..default()
        });
        for _ in 0..55 {
            tb.step_one_tick();
        }
        assert!(world(&tb).pending_triggers().any(|t| !t.on_expire));
        for _ in 0..90 {
            tb.step_one_tick();
            if tb
                .events
                .iter()
                .any(|e| matches!(e, SimEvent::BodySpawned { .. }))
            {
                assert!(world(&tb).pending_triggers().next().is_none());
                assert_eq!(world(&tb).turn().active_artificer, Some(DUMMY));
                return;
            }
        }
        panic!("the wire never fired");
    }

    #[test]
    fn no_walk_for_an_ordinary_shot_or_expiry() {
        for recipe in [
            "ball",
            "line repulsion on_expire ball",
            "ball timed_fuse gas",
        ] {
            let mut tb = preview(recipe);
            tb.cast_now(0, 55);
            for _ in 0..SETTLE_TICKS {
                tb.step_one_tick();
                assert_ne!(world(&tb).turn().active_artificer, Some(DUMMY), "{recipe}");
            }
        }
    }
}
