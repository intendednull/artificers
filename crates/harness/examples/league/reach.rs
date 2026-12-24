//! Why does a shot end far from the rival (`--reach`)? The wrong spell, a wall, too far away, or a
//! bad place that a few steps would mend.
use agent::action::{Dir, Retreat, Step};
use agent::footwork::Care;
use agent::{Controller, MatchInfo, TurnPlan, angle_from_decideg, world::dist};
use sim::{Act, ArtificerId, DamageCause, Needs, Px, ShotPreview, Sim, SimEvent, TickInput};

/// How far each walk goes, in pixels.
const WALKS: [u16; 3] = [48, 96, 160];

/// For a cast that is about to go out, pixels from the rival to where the best aim ends:
/// `[slot from 1, the chosen spell, the chosen spell if nothing solid stood in the way, any ready
/// spell, any ready spell after walking up to 48, 96 and 160 px]`, whichever way is better.
pub fn chances(sim: &Sim, input: TickInput, info: &MatchInfo) -> Option<[i32; 7]> {
    let (Some(Act::Cast { slot, .. }), Needs::Input(seat)) = (input.act, sim.needs()) else {
        return None;
    };
    let me = sim.turn().active_artificer?;
    let foe = sim
        .artificers()
        .into_iter()
        .find(|a| a.id != me && a.alive)?;
    let ready: Vec<u8> = (0..sim::SLOTS as u8)
        .filter(|s| agent::action::check_cast(sim, info, me, *s).is_ok())
        .collect();
    let any = |s: &Sim| {
        ready
            .iter()
            .filter_map(|x| nearest(s, me, *x, foe.pos, false))
            .min()
    };
    let own = nearest(sim, me, slot, foe.pos, false)?;
    let mut open = sim.clone();
    let (w, h) = sim.size();
    for y in 0..h {
        for x in 0..w {
            if agent::world::blocks(sim, i32::from(x), i32::from(y)) {
                open.paint_cell(x, y, sim::MatId::AIR);
            }
        }
    }
    let here = any(sim)?;
    let mut out = [
        i32::from(slot) + 1,
        own,
        nearest(&open, me, slot, foe.pos, true)?,
        here,
        here,
        here,
        here,
    ];
    for dir in [Dir::Left, Dir::Right] {
        for (i, px) in WALKS.into_iter().enumerate() {
            let there = agent::rehearse(sim, info, seat, &[Step::Walk { dir, px }]);
            let best = there.and_then(|r| any(&r.sim)).unwrap_or(here);
            out[4 + i..].iter_mut().for_each(|o| *o = best.min(*o));
        }
    }
    Some(out)
}

/// Pixels from `to` to the end of the best aim line of `slot`, or for a ray, and with `passing` for
/// any shot, to its nearest point. Without ground to land on, a good shot only flies past.
pub fn nearest(sim: &Sim, me: ArtificerId, slot: u8, to: Px, passing: bool) -> Option<i32> {
    let look = sim.lead_previewer(me, slot, 300)?;
    let off = |p: Px| dist(p.x - to.x, p.y - to.y);
    let mut line = ShotPreview::default();
    (0..72)
        .flat_map(|a| [45, 60, 75, 90, 100].map(|p| (angle_from_decideg(a * 50), p)))
        .filter_map(|(aim, power)| {
            look(aim, power, &mut line);
            match line.impact {
                Some(i) if !line.instant && !passing => Some(off(i.at)),
                _ if line.instant || passing => line.path.iter().map(|p| off(*p)).min(),
                _ => line.path.last().map(|p| off(*p)),
            }
        })
        .min()
}

/// What the last step of a bot's plan would cost it with each way to retreat (`--retreats`), until
/// its next turn, the rival passing: `[all, from acid]` for its own choice, standing still, left,
/// right, up and left, up and right, and dodging. `sim` is where the plan began.
pub fn retreats(sim: &Sim, plan: &TurnPlan, info: &MatchInfo) -> Option<Vec<[i32; 2]>> {
    let Some(Step::Cast { retreat, .. }) = plan.steps.last() else {
        return None;
    };
    let dodge = Retreat::Dodge(Care {
        delay: 6,
        cover: false,
    });
    let ways = [
        *retreat,
        Retreat::Stay,
        Retreat::Left,
        Retreat::Right,
        Retreat::HoverLeft,
        Retreat::HoverRight,
        dodge,
    ];
    let run = |way: Retreat| {
        let mut plan = plan.clone();
        if let Some(Step::Cast { retreat, .. }) = plan.steps.last_mut() {
            *retreat = way;
        }
        lost(sim, &plan, info)
    };
    ways.into_iter().map(run).collect()
}

fn lost(start: &Sim, plan: &TurnPlan, info: &MatchInfo) -> Option<[i32; 2]> {
    let t = start.tables();
    let acid = |m: sim::MatId| t.mat(m).is_some_and(|m| m.name == "Acid");
    let Needs::Input(seat) = start.needs() else {
        return None;
    };
    let me = start.turn().active_artificer?;
    let (mut s, mut feet) = (start.clone(), Controller::new(seat));
    feet.set_plan(&s, plan);
    let (turn, mut out, mut ev) = (s.turn().turn, [0; 2], vec![]);
    for _ in 0..6_000 {
        let input = match s.needs() {
            Needs::Input(x) if x == seat && s.turn().turn == turn => feet.input(&s, info),
            Needs::Input(x) if x == seat => break,
            Needs::Input(_) => TickInput {
                act: Some(Act::EndTurn),
                ..TickInput::default()
            },
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        s.tick(input, &mut ev);
        feet.observe(&ev);
        for e in ev.drain(..) {
            if let SimEvent::Damage {
                artificer,
                amount,
                cause,
                ..
            } = e
                && artificer == me
            {
                out[0] += i32::from(amount);
                let corroding = sim::tables::StatusKind::Corroding as usize;
                if match cause {
                    DamageCause::Contact { mat } => acid(mat),
                    DamageCause::Status { stain } => stain as usize == corroding,
                    _ => false,
                } {
                    out[1] += i32::from(amount);
                }
            }
        }
    }
    Some(out)
}
