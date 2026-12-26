//! Spells that pay off after the bot's own turn: traps, and terrain as cover.
//!
//! A trap wakes when the turn changes, so a rehearsal of the bot's own turn never sees it do
//! anything. These plans are played on into the rival's turn instead.
use super::*;

/// Trap placements rehearsed per turn.
const TRAP_TRIES: usize = 3;
/// How far a shot may come down from the place it is meant for; a trap's own reach is 22 px.
const TRAP_SLACK: i32 = 20;
/// The usual search is coarse. A shot that comes down this close to the place is worth a finer one,
/// this much to each side, in tenths of a degree and percent.
const TRAP_NEAR: i32 = 72;
const FINER_AIMS: [i32; 5] = [0, -12, 12, -24, 24];
const FINER_POWERS: [i32; 5] = [0, -4, 4, -8, 8];
/// Never this close to the bot itself.
const TRAP_CLEAR: i32 = 60;
/// Where a rival who comes closer will pass, in px from where it stands.
const ON_THE_WAY: [i32; 2] = [40, 84];
/// How far the rival walks in the rehearsal.
const RIVAL_WALK: u16 = 120;
/// A trap goes off within a second of a turn beginning if anyone stands in it.
const RIVAL_WAIT: u16 = 60;
/// Of 518 turns in which a bot did nothing, its rival then stayed within 12 px in 54% and came
/// closer in 24%.
const STAYS_PCT: i32 = 54;
const COMES_PCT: i32 = 24;
/// Least expected worth of a trap, in tenths of a health point.
const TRAP_WORTH: i32 = 100;
/// Heaps of terrain rehearsed as cover per turn, and how far ahead they should come down.
const COVER_TRIES: usize = 2;
const COVER_AHEAD: i32 = 40;

/// What the rival's next turn is worth to the bot, on [`verify_plan`]'s scale, if the rival plays `steps`.
async fn rival_turn(
    after: &Sim,
    info: &MatchInfo,
    me: ArtificerId,
    foe: &ArtificerView,
    steps: Vec<Step>,
) -> i32 {
    let Some(seat) = foe.seat else { return 0 };
    let hp = |s: &Sim, id: ArtificerId| {
        (s.artificers().iter())
            .find(|w| w.id == id && w.alive)
            .map_or(0, |w| i32::from(w.hp))
    };
    let (mine, theirs) = (hp(after, me), hp(after, foe.id));
    if theirs == 0 || after.turn().active_seat != Some(seat) {
        return 0;
    }
    let mut s = after.clone();
    breathe().await;
    let turn = s.turn().turn;
    let mut ctl = Controller::new(seat);
    let mut plan = Some(TurnPlan { steps });
    let mut ev = Vec::new();
    for _ in 0..VERIFY_TICKS {
        if s.turn().turn != turn {
            break;
        }
        let input = match s.needs() {
            Needs::Input(x) if x == seat => {
                if let Some(plan) = plan.take() {
                    ctl.set_plan(&s, &plan);
                }
                ctl.input(&s, info)
            }
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        s.tick(input, &mut ev);
        breathe().await;
        ctl.observe(&ev);
        ev.clear();
    }
    let (left, own) = (hp(&s, foe.id), hp(&s, me));
    let ko = |hp: i32, worth: i32| if hp == 0 { worth } else { 0 };
    10 * (theirs - left) + ko(left, 650) - 20 * (mine - own) - ko(own, 2_200)
}

/// No shot does anything from here: leave something at the rival's feet or on its way that waits
/// for it. Cast only if playing on into the rival's turn shows that it is worth it.
#[allow(clippy::too_many_arguments)]
pub(super) async fn set_trap(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    cands: &[Candidate],
    baseline: VerifyOutcome,
) -> Option<Vec<Step>> {
    let book = info.book(seat).unwrap_or(&sim.tables().default_spellbook);
    let waits = |slot: u8| {
        book.slot(slot)
            .and_then(|(spell, _)| SpellProfile::of_spell(sim.tables(), roles, slot, &spell.0))
            .is_some_and(|p| p.waits)
    };
    let traps: Vec<u8> = (0..sim::SLOTS as u8).filter(|&s| waits(s)).collect();
    let shots: Vec<(Candidate, Px)> = cands
        .iter()
        .filter(|c| traps.contains(&c.slot))
        .filter_map(|c| Some((*c, c.at?)))
        .filter(|(_, at)| dist(at.x - me.pos.x, at.y - me.pos.y) >= TRAP_CLEAR)
        .collect();
    if shots.is_empty() {
        return None;
    }
    let mut foe = nearest_enemy(sim, me)?;
    if enemies(sim, me).len() > 1 {
        // Whoever plays next walks into it first.
        let (_, after) = verify_plan_with_sim(sim, info, seat, roles, &[Step::EndTurn], None).await;
        foe = active_view(&after).filter(|w| w.team != me.team && w.hp > 0)?;
    }
    let homeward = if me.pos.x >= foe.pos.x { 1 } else { -1 };
    let on_the_way = ON_THE_WAY.iter().filter_map(|d| {
        let x = foe.pos.x + homeward * d;
        let y = world::stand_below(sim, x, (foe.pos.y - 24).max(16))?;
        Some(Px { x, y })
    });
    let mut picks: Vec<Candidate> = Vec::new();
    let mut pv = sim::ShotPreview::default();
    for goal in std::iter::once(foe.pos).chain(on_the_way) {
        let off = |at: Px| dist(at.x - goal.x, at.y - goal.y);
        let nearest = (shots.iter())
            .map(|(c, at)| (off(*at), c))
            .min_by_key(|(d, c)| (*d, c.slot, c.aim, c.power));
        let Some((mut d, c)) = nearest.filter(|(d, _)| *d <= TRAP_NEAR) else {
            continue;
        };
        let mut c = *c;
        let shot = book
            .slot(c.slot)
            .and_then(|(spell, _)| ShotParams::of_spell(sim.tables(), &spell.0));
        if d > TRAP_SLACK / 2
            && let Some(shot) = shot
            && let Some(preview) = sim.lead_previewer(me.id, c.slot, HORIZON)
        {
            let (aim, power) = (c.aim, i32::from(c.power));
            for da in FINER_AIMS {
                for dp in FINER_POWERS {
                    let a = (aim + da).rem_euclid(3600);
                    let p = (power + dp).clamp(20, 100) as u8; // clamped
                    preview(angle_from_decideg(a), p, &mut pv);
                    breathe().await;
                    if let Some(at) = effective_landing(&shot, pv.impact, &pv.path)
                        && off(at) < d
                        && dist(at.x - me.pos.x, at.y - me.pos.y) >= TRAP_CLEAR
                    {
                        d = off(at);
                        (c.aim, c.power, c.at) = (a, p, Some(at));
                    }
                }
            }
        }
        if d <= TRAP_SLACK && !picks.contains(&c) {
            picks.push(c);
        }
    }

    let mut best: Option<(i32, Step)> = None;
    for c in picks.iter().take(TRAP_TRIES) {
        let (_, step) = cast_step(sim, info, roles, me, c);
        let (out, after) =
            verify_plan_with_sim(sim, info, seat, roles, &[step], Some(c.slot)).await;
        if !out.clean || out.self_hurt > baseline.self_hurt {
            continue;
        }
        let wait = vec![Step::Wait { ticks: RIVAL_WAIT }, Step::EndTurn];
        let stays = rival_turn(&after, info, me.id, &foe, wait).await;
        if stays < 0 {
            continue;
        }
        // At its feet it goes off whatever the rival does.
        let comes = if stays > 0 {
            stays
        } else {
            let walk = Step::Walk {
                dir: if homeward > 0 { Dir::Right } else { Dir::Left },
                px: RIVAL_WALK,
            };
            rival_turn(&after, info, me.id, &foe, vec![walk, Step::EndTurn]).await
        };
        let worth = (STAYS_PCT * stays + COMES_PCT * comes) / 100;
        if worth >= TRAP_WORTH && best.is_none_or(|(w, _)| worth > w) {
            best = Some((worth, step));
            if stays > 0 {
                break;
            }
        }
    }
    best.map(|(_, step)| vec![step])
}

/// In plain sight of a rival with nothing to hit it with: drop a heap of terrain in between, if that
/// really closes the line. Behind a heap the line is closed already, so there is never a second one.
#[allow(clippy::too_many_arguments)]
pub(super) async fn take_cover(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    roles: &MaterialRoles,
    me: &ArtificerView,
    cands: &[Candidate],
    baseline: VerifyOutcome,
) -> Option<Vec<Step>> {
    let foe = nearest_enemy(sim, me)?;
    let gap = dist(foe.pos.x - me.pos.x, foe.pos.y - me.pos.y);
    if gap > WALL_GAP || line_of_sight(sim, me.pos, foe.pos).is_some() {
        return None;
    }
    let book = info.book(seat).unwrap_or(&sim.tables().default_spellbook);
    let heaps = |slot: u8| {
        book.slot(slot)
            .and_then(|(spell, _)| SpellProfile::of_spell(sim.tables(), roles, slot, &spell.0))
            .is_some_and(|p| {
                p.places_solid
                    && !p.is_paint
                    && !p.is_bridge
                    && !p.is_dome
                    && p.max_blast_radius == 0
            })
    };
    let slots: Vec<u8> = (0..sim::SLOTS as u8).filter(|&s| heaps(s)).collect();
    let toward = if foe.pos.x >= me.pos.x { 1 } else { -1 };
    let mut shots: Vec<(i32, Candidate)> = cands
        .iter()
        .filter(|c| slots.contains(&c.slot))
        .filter_map(|c| {
            let ahead = (c.at?.x - me.pos.x) * toward;
            (ahead >= COVER_AHEAD / 2 && ahead <= gap * 2 / 3)
                .then_some(((ahead - COVER_AHEAD).abs(), *c))
        })
        .collect();
    shots.sort_by_key(|(off, c)| (*off, c.slot, c.aim, c.power));
    let mut tried: Vec<i32> = Vec::new();
    for (off, c) in shots {
        if tried.len() >= COVER_TRIES {
            break;
        }
        if tried.iter().any(|t| (t - off).abs() < 12) {
            continue;
        }
        tried.push(off);
        let step = Step::Cast {
            slot: c.slot,
            aim: c.aim,
            power: c.power,
            retreat: Retreat::Stay,
            only_if_arrived: false,
            allow_self_blast: true,
        };
        let (out, after) =
            verify_plan_with_sim(sim, info, seat, roles, &[step], Some(c.slot)).await;
        let at = |id: ArtificerId| {
            (after.artificers().into_iter())
                .find(|w| w.id == id && w.alive)
                .map(|w| w.pos)
        };
        if out.clean
            && out.self_hurt <= baseline.self_hurt
            && out.score >= baseline.score
            && let (Some(a), Some(b)) = (at(me.id), at(foe.id))
            && line_of_sight(&after, a, b).is_some()
        {
            return Some(vec![step]);
        }
    }
    None
}

fn nearest_enemy(sim: &Sim, me: &ArtificerView) -> Option<ArtificerView> {
    enemies(sim, me)
        .into_iter()
        .min_by_key(|w| (dist(w.pos.x - me.pos.x, w.pos.y - me.pos.y), w.id))
}
