//! After a fall on your own turn: would other footwork, or no cast, have saved you?
use super::explain::{health, pass, play};
use agent::action::Dir;
use agent::{Controller, MatchInfo, Retreat, Step, TurnPlan};
use serde_json::{Value, json};
use sim::{Act, SeatId, Sim, TickInput, TurnPhase, buttons};

/// The tick a cast went out: the state before it and the input.
pub struct Cast {
    pub at: Sim,
    pub input: TickInput,
}

/// Fire the same shot, then hold `keys` for the whole retreat.
fn cast_and(cast: &Cast, victim: usize, keys: u8) -> bool {
    let mut first = true;
    let end = play(cast.at.clone(), |s| {
        if std::mem::take(&mut first) {
            return cast.input;
        }
        TickInput {
            buttons: if s.turn().phase == TurnPhase::Retreat {
                keys
            } else {
                0
            },
            ..TickInput::default()
        }
    });
    health(&end, victim) > 0
}

/// Each way out and whether the player would have stood when the next seat was asked.
pub fn ways_out(start: &Sim, cast: Option<&Cast>, victim: usize, info: &MatchInfo) -> Value {
    use buttons::{HOVER, LEFT, RIGHT};
    let walk = |dir: Dir| {
        let mut feet = Controller::new(SeatId(victim as u8));
        feet.set_plan(
            start,
            &TurnPlan {
                steps: vec![
                    Step::Walk { dir, px: 48 },
                    Step::Cast {
                        slot: 0,
                        aim: 0,
                        power: 1,
                        retreat: Retreat::Stay,
                        only_if_arrived: false,
                        allow_self_blast: true,
                    },
                ],
            },
        );
        let end = play(start.clone(), |s| {
            let mut i = feet.input(s, info);
            if i.act.is_some() {
                i.act = Some(Act::EndTurn);
            }
            i
        });
        health(&end, victim) > 0
    };
    let mut out = json!({
        "pass": health(&play(start.clone(), pass), victim) > 0,
        "walk_and_pass": walk(Dir::Left) || walk(Dir::Right),
    });
    if let Some(c) = cast {
        out["same_cast_stand"] = json!(cast_and(c, victim, 0));
        out["same_cast_walk"] = json!(cast_and(c, victim, LEFT) || cast_and(c, victim, RIGHT));
        out["same_cast_hover"] = json!(
            cast_and(c, victim, LEFT | HOVER)
                || cast_and(c, victim, RIGHT | HOVER)
                || cast_and(c, victim, HOVER)
        );
    }
    out
}
