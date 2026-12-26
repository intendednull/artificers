//! The turn plan (tech §5.3, CD §6): a list of steps an agent sends all at once or one at a
//! time. JSON in, validated and quantised into integer [`Step`]s, which the
//! [`crate::Controller`] compiles into per-tick `TickInput`s.
//!
//! ```json
//! {"steps": [
//!   {"move_to": {"x": 140, "y": 198, "max_ticks": 240}},
//!   {"cast": {"slot": 2, "aim_deg": 38.0, "power": 0.75, "retreat": "flee"}}
//! ]}
//! ```
//!
//! Degrees: 0 = right, 90 = up, 180 = left (counter-clockwise, y up), quantised to 0.1°.
//! Power: a fraction in `(0, 1]`, quantised to 1 %. Spells are numbered 1–7 as in the
//! observation. Any spell can be Ultimate. Coordinates are pixels, `x` right and `y` **down**,
//! the same frame as the observation's `pos` (an artificer's hitbox centre).

use serde::{Deserialize, Serialize};
use sim::{ArtificerId, RejectReason, Sim, TurnPhase, validate_spellbook};

use crate::MatchInfo;

/// Steps per plan.
pub const MAX_STEPS: usize = 16;
/// Longest single movement or wait, in ticks (the default `Action` phase is 1 200).
pub const MAX_STEP_TICKS: u16 = 1_800;

/// A horizontal direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Dir {
    Left,
    Right,
}

impl Dir {
    pub fn sign(self) -> i32 {
        match self {
            Dir::Left => -1,
            Dir::Right => 1,
        }
    }
}

/// What the caster does during `Retreat` (CD §6 `retreat_intent`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Retreat {
    /// Walk (and hop) away from where the shot is heading.
    #[default]
    #[serde(alias = "flee_away_from_shot")]
    Flee,
    Left,
    Right,
    HoverLeft,
    HoverRight,
    Stay,
    /// Greedy walk-and-hover towards a point.
    To([i32; 2]),
    /// Keep looking for somewhere safer ([`crate::footwork`]). The bots' own; the action text
    /// for agents does not offer it.
    Dodge(crate::footwork::Care),
}

/// One validated, quantised step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Walk `px` pixels (stops early at a wall it cannot step up).
    Walk {
        dir: Dir,
        px: u16,
    },
    /// Hover for `ticks`, optionally drifting sideways. Stops when the gauge is empty.
    Hover {
        dir: Option<Dir>,
        ticks: u16,
    },
    /// Greedy walk-and-hover to a hitbox-centre position; refuses unsafe drops.
    MoveTo {
        x: i32,
        y: i32,
        max_ticks: u16,
    },
    /// Along a planned way, hovering where it leaves the ground. Bots only: agents are not told
    /// about it, and in JSON it is a `move_to` to where it ends.
    Follow {
        way: Way,
        max_ticks: u16,
    },
    Wait {
        ticks: u16,
    },
    /// The swift utility. `aim` in tenths of a degree, `power` in percent.
    Swift {
        aim: i32,
        power: u8,
    },
    /// The primary cast; ends `Action`. `slot` is 0-based here (`0..=6`).
    Cast {
        slot: u8,
        aim: i32,
        power: u8,
        retreat: Retreat,
        /// Skip the cast (and pass) when an earlier movement step this turn did not arrive
        /// (blocked, partial, refused a drop, ran out of time). JSON default `true`.
        only_if_arrived: bool,
        /// Cast even when the full-length preview impacts within the spell's blast radius of
        /// the caster. JSON default `false`: such a cast is refused and the turn passes.
        allow_self_blast: bool,
    },
    /// Painted cast (`DeliveryKind::Paint`); ends `Action`. `slot` is 0-based (`0..=6`).
    CastStroke {
        slot: u8,
        stroke: sim::Stroke,
        retreat: Retreat,
        /// Skip the cast (and pass) when an earlier movement step this turn did not arrive.
        /// JSON default `true`.
        only_if_arrived: bool,
    },
    EndTurn,
}

/// Points at most on a [`Way`].
pub const WAY_POINTS: usize = 24;

/// Hitbox centres, each in a straight line from the one before.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Way {
    n: u8,
    pts: [[u16; 2]; WAY_POINTS],
}

impl Way {
    /// `None` without a point. Whatever is over [`WAY_POINTS`] or off the grid is left out.
    pub fn new(points: &[sim::Px]) -> Option<Way> {
        let mut way = Way {
            n: 0,
            pts: [[0; 2]; WAY_POINTS],
        };
        for p in points {
            if let (Ok(x), Ok(y)) = (u16::try_from(p.x), u16::try_from(p.y))
                && let Some(slot) = way.pts.get_mut(usize::from(way.n))
            {
                *slot = [x, y];
                way.n += 1;
            }
        }
        (way.n > 0).then_some(way)
    }

    pub fn points(&self) -> impl ExactSizeIterator<Item = sim::Px> + '_ {
        self.pts[..usize::from(self.n)].iter().map(|p| sim::Px {
            x: i32::from(p[0]),
            y: i32::from(p[1]),
        })
    }
}

impl core::fmt::Debug for Way {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_list()
            .entries(&self.pts[..usize::from(self.n)])
            .finish()
    }
}

impl Step {
    pub fn name(&self) -> &'static str {
        match self {
            Step::Walk { .. } => "walk",
            Step::Hover { .. } => "hover",
            Step::MoveTo { .. } => "move_to",
            Step::Follow { .. } => "follow",
            Step::Wait { .. } => "wait",
            Step::Swift { .. } => "swift",
            Step::Cast { .. } => "cast",
            Step::CastStroke { .. } => "cast_stroke",
            Step::EndTurn => "end_turn",
        }
    }

    /// Ends the `Action` phase.
    pub fn is_final(&self) -> bool {
        matches!(
            self,
            Step::Cast { .. } | Step::CastStroke { .. } | Step::EndTurn
        )
    }
}

/// A validated turn plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TurnPlan {
    pub steps: Vec<Step>,
}

/// Why a plan or step was refused. `step` is the 0-based index in the plan, when it applies.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ActionError {
    pub step: Option<usize>,
    pub message: String,
}

impl core::fmt::Display for ActionError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self.step {
            Some(i) => write!(f, "step {}: {}", i + 1, self.message),
            None => f.write_str(&self.message),
        }
    }
}

fn err(step: Option<usize>, message: impl Into<String>) -> ActionError {
    ActionError {
        step,
        message: message.into(),
    }
}

// ---------------------------------------------------------------------------- JSON shape

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PlanJson {
    steps: Vec<StepJson>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum StepJson {
    Walk {
        dir: Dir,
        px: i64,
    },
    Hover {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dir: Option<HoverDir>,
        ticks: i64,
    },
    MoveTo {
        x: i64,
        y: i64,
        #[serde(default = "default_move_ticks")]
        max_ticks: i64,
    },
    Wait {
        ticks: i64,
    },
    Swift {
        aim_deg: f64,
        power: f64,
    },
    Cast {
        slot: i64,
        aim_deg: f64,
        power: f64,
        #[serde(default)]
        retreat: Retreat,
        #[serde(default = "yes")]
        only_if_arrived: bool,
        #[serde(default)]
        allow_self_blast: bool,
    },
    CastStroke {
        #[serde(alias = "wand")]
        slot: i64,
        points: Vec<[i64; 2]>,
        #[serde(default)]
        retreat: Retreat,
        #[serde(default = "yes")]
        only_if_arrived: bool,
    },
    EndTurn,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum HoverDir {
    Left,
    Right,
    Up,
}

fn default_move_ticks() -> i64 {
    240
}

fn decideg(step: usize, deg: f64) -> Result<i32, ActionError> {
    if !deg.is_finite() || deg.abs() > 720.0 {
        return Err(err(
            Some(step),
            format!("aim_deg must be a number in -720..=720 (0 = right, 90 = up), got {deg}"),
        ));
    }
    Ok((deg * 10.0).round() as i32) // |deg| ≤ 720: fits
}

fn percent(step: usize, p: f64) -> Result<u8, ActionError> {
    if !p.is_finite() || p <= 0.0 || p > 1.0 {
        return Err(err(
            Some(step),
            format!("power must be a fraction in (0, 1], e.g. 0.75; got {p}"),
        ));
    }
    Ok(((p * 100.0).round() as u8).clamp(1, 100)) // p in (0, 1]
}

fn ticks(step: usize, what: &str, n: i64) -> Result<u16, ActionError> {
    if !(1..=i64::from(MAX_STEP_TICKS)).contains(&n) {
        return Err(err(
            Some(step),
            format!("{what} must be 1..={MAX_STEP_TICKS} ticks (60 per second), got {n}"),
        ));
    }
    Ok(n as u16) // checked above
}

impl TurnPlan {
    /// Parses and quantises a plan (`{"steps": [...]}`, or a bare step list), checking its shape
    /// but not the game state (see [`TurnPlan::check`]).
    pub fn from_json(text: &str) -> Result<TurnPlan, ActionError> {
        let value: serde_json::Value =
            serde_json::from_str(text).map_err(|e| err(None, format!("not valid JSON: {e}")))?;
        TurnPlan::from_value(value)
    }

    pub fn from_value(value: serde_json::Value) -> Result<TurnPlan, ActionError> {
        let value = match value {
            serde_json::Value::Array(_) => serde_json::json!({ "steps": value }),
            v => v,
        };
        let plan: PlanJson = serde_json::from_value(value).map_err(|e| {
            err(
                None,
                format!(
                    "bad plan: {e}. Expected {{\"steps\": [ ... ]}} with steps walk, hover, \
                     move_to, wait, swift, cast, cast_stroke, end_turn"
                ),
            )
        })?;
        let mut steps = Vec::with_capacity(plan.steps.len());
        for (i, s) in plan.steps.into_iter().enumerate() {
            steps.push(match s {
                StepJson::Walk { dir, px } => {
                    if !(1..=1024).contains(&px) {
                        return Err(err(Some(i), format!("walk px must be 1..=1024, got {px}")));
                    }
                    Step::Walk {
                        dir,
                        px: px as u16, // checked above
                    }
                }
                StepJson::Hover { dir, ticks: t } => Step::Hover {
                    dir: match dir {
                        Some(HoverDir::Left) => Some(Dir::Left),
                        Some(HoverDir::Right) => Some(Dir::Right),
                        Some(HoverDir::Up) | None => None,
                    },
                    ticks: ticks(i, "hover ticks", t)?,
                },
                StepJson::MoveTo { x, y, max_ticks } => Step::MoveTo {
                    x: i32::try_from(x).map_err(|_| err(Some(i), "move_to x out of range"))?,
                    y: i32::try_from(y).map_err(|_| err(Some(i), "move_to y out of range"))?,
                    max_ticks: ticks(i, "move_to max_ticks", max_ticks)?,
                },
                StepJson::Wait { ticks: t } => Step::Wait {
                    ticks: ticks(i, "wait ticks", t)?,
                },
                StepJson::Swift { aim_deg, power } => Step::Swift {
                    aim: decideg(i, aim_deg)?,
                    power: percent(i, power)?,
                },
                StepJson::Cast {
                    slot,
                    aim_deg,
                    power,
                    retreat,
                    only_if_arrived,
                    allow_self_blast,
                } => {
                    if !(1..=sim::SLOTS as i64).contains(&slot) {
                        return Err(err(
                            Some(i),
                            format!("slot must be 1..={}, got {slot}", sim::SLOTS),
                        ));
                    }
                    Step::Cast {
                        slot: (slot - 1) as u8, // checked above
                        aim: decideg(i, aim_deg)?,
                        power: percent(i, power)?,
                        retreat,
                        only_if_arrived,
                        allow_self_blast,
                    }
                }
                StepJson::CastStroke {
                    slot,
                    points,
                    retreat,
                    only_if_arrived,
                } => {
                    if !(1..=sim::SLOTS as i64).contains(&slot) {
                        return Err(err(
                            Some(i),
                            format!("slot must be 1..={}, got {slot}", sim::SLOTS),
                        ));
                    }
                    if points.is_empty() || points.len() > sim::STROKE_MAX_PTS {
                        return Err(err(
                            Some(i),
                            format!(
                                "cast_stroke points must have 1..={} [x, y] waypoints, got {}",
                                sim::STROKE_MAX_PTS,
                                points.len()
                            ),
                        ));
                    }
                    let mut pts = [(0u16, 0u16); sim::STROKE_MAX_PTS];
                    for (dst, [x, y]) in pts.iter_mut().zip(points.iter().copied()) {
                        let ux = u16::try_from(x).map_err(|_| {
                            err(
                                Some(i),
                                format!("cast_stroke point x must be in 0..=65535, got {x}"),
                            )
                        })?;
                        let uy = u16::try_from(y).map_err(|_| {
                            err(
                                Some(i),
                                format!("cast_stroke point y must be in 0..=65535, got {y}"),
                            )
                        })?;
                        *dst = (ux, uy);
                    }
                    Step::CastStroke {
                        slot: (slot - 1) as u8, // checked above
                        stroke: sim::Stroke {
                            n: points.len() as u8, // checked 1..=16 above
                            pts,
                        },
                        retreat,
                        only_if_arrived,
                    }
                }
                StepJson::EndTurn => Step::EndTurn,
            });
        }
        let plan = TurnPlan { steps };
        plan.check_shape()?;
        Ok(plan)
    }

    /// The plan back as JSON (for transcripts and replays of agent decisions).
    pub fn to_json(&self) -> serde_json::Value {
        let steps: Vec<StepJson> = self
            .steps
            .iter()
            .map(|s| match *s {
                Step::Walk { dir, px } => StepJson::Walk {
                    dir,
                    px: i64::from(px),
                },
                Step::Hover { dir, ticks } => StepJson::Hover {
                    dir: dir.map(|d| match d {
                        Dir::Left => HoverDir::Left,
                        Dir::Right => HoverDir::Right,
                    }),
                    ticks: i64::from(ticks),
                },
                Step::Follow { way, max_ticks } => {
                    let end = way.points().last().unwrap_or(sim::Px { x: 0, y: 0 });
                    StepJson::MoveTo {
                        x: i64::from(end.x),
                        y: i64::from(end.y),
                        max_ticks: i64::from(max_ticks),
                    }
                }
                Step::MoveTo { x, y, max_ticks } => StepJson::MoveTo {
                    x: i64::from(x),
                    y: i64::from(y),
                    max_ticks: i64::from(max_ticks),
                },
                Step::Wait { ticks } => StepJson::Wait {
                    ticks: i64::from(ticks),
                },
                Step::Swift { aim, power } => StepJson::Swift {
                    aim_deg: f64::from(aim) / 10.0,
                    power: f64::from(power) / 100.0,
                },
                Step::Cast {
                    slot,
                    aim,
                    power,
                    retreat,
                    only_if_arrived,
                    allow_self_blast,
                } => StepJson::Cast {
                    slot: i64::from(slot) + 1,
                    aim_deg: f64::from(aim) / 10.0,
                    power: f64::from(power) / 100.0,
                    retreat,
                    only_if_arrived,
                    allow_self_blast,
                },
                Step::CastStroke {
                    slot,
                    stroke,
                    retreat,
                    only_if_arrived,
                } => {
                    let count = usize::from(stroke.n).min(sim::STROKE_MAX_PTS);
                    StepJson::CastStroke {
                        slot: i64::from(slot) + 1,
                        points: stroke.pts[..count]
                            .iter()
                            .map(|&(x, y)| [i64::from(x), i64::from(y)])
                            .collect(),
                        retreat,
                        only_if_arrived,
                    }
                }
                Step::EndTurn => StepJson::EndTurn,
            })
            .collect();
        serde_json::to_value(PlanJson { steps }).unwrap_or(serde_json::Value::Null)
    }

    /// Structural rules: 1..=16 steps, a cast or end_turn only last, at most one swift.
    pub fn check_shape(&self) -> Result<(), ActionError> {
        if self.steps.is_empty() {
            return Err(err(None, "a plan needs at least one step"));
        }
        if self.steps.len() > MAX_STEPS {
            return Err(err(
                None,
                format!(
                    "at most {MAX_STEPS} steps per plan, got {}",
                    self.steps.len()
                ),
            ));
        }
        if let Some(i) = self.steps[..self.steps.len() - 1]
            .iter()
            .position(Step::is_final)
        {
            return Err(err(
                Some(i),
                format!(
                    "{} ends the action phase, so it must be the last step",
                    self.steps[i].name()
                ),
            ));
        }
        if self
            .steps
            .iter()
            .filter(|s| matches!(s, Step::Swift { .. }))
            .count()
            > 1
        {
            return Err(err(None, "at most one swift utility per turn"));
        }
        Ok(())
    }

    /// Game-state rules for `artificer` now: it is its `Action` phase, and every cast and swift
    /// would be accepted (cooldown).
    pub fn check(
        &self,
        sim: &Sim,
        info: &MatchInfo,
        artificer: ArtificerId,
    ) -> Result<(), ActionError> {
        self.check_shape()?;
        let t = sim.turn();
        if t.outcome.is_some() {
            return Err(err(None, "the match is over"));
        }
        if t.active_artificer != Some(artificer) {
            return Err(err(None, "it is not your turn"));
        }
        if t.phase != TurnPhase::Action {
            return Err(err(
                None,
                format!("plans are accepted in the Action phase, not {:?}", t.phase),
            ));
        }
        let (w, h) = sim.size();
        for (i, s) in self.steps.iter().enumerate() {
            match *s {
                Step::MoveTo { x, y, .. }
                    if x < 0 || y < 0 || x >= i32::from(w) || y >= i32::from(h) =>
                {
                    return Err(err(
                        Some(i),
                        format!("move_to ({x}, {y}) is off the {w}×{h} map"),
                    ));
                }
                Step::Cast { slot, .. } => {
                    check_cast(sim, info, artificer, slot).map_err(|m| err(Some(i), m))?;
                }
                Step::CastStroke { slot, stroke, .. } => {
                    check_cast_stroke(sim, info, artificer, slot, stroke)
                        .map_err(|m| err(Some(i), m))?;
                }
                Step::Swift { .. } => {
                    check_swift(sim, info, artificer).map_err(|m| err(Some(i), m))?;
                }
                _ => {}
            }
        }
        Ok(())
    }
}

/// Would the sim accept a cast of `slot` (0-based, `0..=6`) by `artificer` now? Mirrors the
/// sim's checks in order; the message is phrased for an agent.
pub fn check_cast(
    sim: &Sim,
    info: &MatchInfo,
    artificer: ArtificerId,
    slot: u8,
) -> Result<(), String> {
    let w = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == artificer)
        .ok_or("no such artificer")?;
    if !w.alive || w.hp == 0 {
        return Err("you are knocked out".into());
    }
    let book = w
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook);
    let costs = validate_spellbook(sim.tables(), book)
        .map_err(|_| "your spellbook is invalid; no spell can be cast".to_string())?;
    let Some((spell, _)) = book.slot(slot) else {
        return Err(format!(
            "slot {} does not exist (1..={})",
            slot + 1,
            sim::SLOTS
        ));
    };
    if costs.get(usize::from(slot)).is_none() {
        return Err(format!(
            "slot {} does not exist (1..={})",
            slot + 1,
            sim::SLOTS
        ));
    }
    if crate::aim::ShotParams::of_spell(sim.tables(), &spell.0).is_none() {
        return Err(format!("slot {} has no delivery module", slot + 1));
    }
    let cd = w.cooldowns[usize::from(slot)];
    if cd > 0 {
        return Err(format!(
            "slot {} is on cooldown for {cd} more turn{}",
            slot + 1,
            if cd == 1 { "" } else { "s" }
        ));
    }
    if sim.bodies().len() >= 256 {
        return Err("too many bodies in flight; try again next turn".into());
    }
    Ok(())
}

/// Would the sim accept `Act::CastStroke` on `slot` (`0..=6`) with `stroke` now?
pub fn check_cast_stroke(
    sim: &Sim,
    info: &MatchInfo,
    artificer: ArtificerId,
    slot: u8,
    stroke: sim::Stroke,
) -> Result<(), String> {
    check_cast(sim, info, artificer, slot)?;
    if stroke.n == 0 || usize::from(stroke.n) > sim::STROKE_MAX_PTS {
        return Err(format!(
            "cast_stroke needs 1..={} waypoints, got {}",
            sim::STROKE_MAX_PTS,
            stroke.n
        ));
    }
    let w = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == artificer)
        .ok_or("no such wizard")?;
    let book = book_of(sim, info, &w);
    let (spell, _) = book
        .slot(slot)
        .ok_or_else(|| format!("wand {} does not exist (1..={})", slot + 1, sim::SLOTS))?;
    let shot = crate::aim::ShotParams::of_spell(sim.tables(), &spell.0)
        .ok_or_else(|| format!("wand {} has no delivery module", slot + 1))?;
    if shot.kind != sim::tables::DeliveryKind::Paint {
        return Err(format!(
            "wand {} is not a Paint spell; use cast instead",
            slot + 1
        ));
    }
    Ok(())
}

/// How far ahead the self-blast guard and an LLM's long preview look (3 s).
pub const LONG_PREVIEW_TICKS: u16 = 180;

/// The cast's spellbook for `artificer`.
fn book_of<'a>(sim: &'a Sim, info: &'a MatchInfo, w: &sim::ArtificerView) -> &'a sim::Spellbook {
    w.seat
        .and_then(|s| info.book(s))
        .unwrap_or(&sim.tables().default_spellbook)
}

/// The self-blast guard: `Some(why)` when the shot, previewed for [`LONG_PREVIEW_TICKS`] from
/// where the caster stands now, impacts within the spell's largest blast radius (plus an
/// artificer's height) of the caster. `None` when safe, or the spell has no blast.
pub fn self_blast(
    sim: &Sim,
    info: &MatchInfo,
    artificer: ArtificerId,
    slot: u8,
    aim: i32,
    power: u8,
) -> Option<String> {
    let me = sim.artificers().into_iter().find(|w| w.id == artificer)?;
    let t = sim.tables();
    let refs = &book_of(sim, info, &me).slot(slot)?.0.0;
    let radius = i32::from(sim::spell_blast_radius(t, refs)?);
    let mut p = sim::ShotPreview::default();
    sim.preview_shot(
        artificer,
        slot,
        crate::angle_from_decideg(aim),
        power,
        LONG_PREVIEW_TICKS,
        &mut p,
    )
    .ok()?;
    let at = crate::aim::landing(&p)?;
    let d = crate::world::dist(at.x - me.pos.x, at.y - me.pos.y);
    let reach = radius + crate::world::H;
    (d <= reach).then(|| {
        format!(
            "not cast: the shot would land at [{}, {}], {d} px from you, inside its blast reach \
             ({reach} px); set allow_self_blast: true to cast anyway",
            at.x, at.y
        )
    })
}

/// The swift utility's name for `artificer` (for step reports).
pub fn swift_name(sim: &Sim, info: &MatchInfo, artificer: ArtificerId) -> String {
    sim.artificers()
        .into_iter()
        .find(|w| w.id == artificer)
        .and_then(|w| {
            let i = usize::from(book_of(sim, info, &w).swift.0);
            sim.tables().utilities.get(i).map(|u| u.id.clone())
        })
        .unwrap_or_else(|| "swift".into())
}

/// Would the swift utility be worth sending? Checks what the observation knows (used this turn,
/// cooldown).
pub fn check_swift(sim: &Sim, _info: &MatchInfo, artificer: ArtificerId) -> Result<(), String> {
    let w = sim
        .artificers()
        .into_iter()
        .find(|w| w.id == artificer)
        .ok_or("no such artificer")?;
    if sim.turn().swift_used {
        return Err("the swift utility was already used this turn".into());
    }
    if w.swift_cooldown > 0 {
        return Err(format!(
            "the swift utility is on cooldown for {} more turn(s)",
            w.swift_cooldown
        ));
    }
    Ok(())
}

/// An agent-facing phrase for a sim rejection.
pub fn reject_text(r: RejectReason) -> String {
    match r {
        RejectReason::NotInteractive => "not your input phase".into(),
        RejectReason::BadSpell => "that spell cannot be cast".into(),
        RejectReason::BadPower => "power out of range".into(),
        RejectReason::OnCooldown { turns } => format!("on cooldown for {turns} more turn(s)"),
        RejectReason::SwiftAlreadyUsed => "swift already used this turn".into(),
        RejectReason::CannotCast => "cannot cast now".into(),
        RejectReason::NotSandbox => "sandbox tools only work in the Alchemy Lab".into(),
        RejectReason::BadTarget => "bad target".into(),
        RejectReason::BodyCap => "too many active projectiles for this seat".into(),
        RejectReason::BadRespawn => "invalid respawn position".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_the_spec_example_and_round_trips() {
        let p = TurnPlan::from_json(
            r#"{"steps": [
              {"move_to": {"x": 140, "y": 198, "max_ticks": 240}},
              {"swift": {"aim_deg": 15.0, "power": 0.8}},
              {"cast": {"slot": 2, "aim_deg": 38.04, "power": 0.755, "retreat": "flee"}}
            ]}"#,
        )
        .unwrap();
        assert_eq!(
            p.steps[2],
            Step::Cast {
                slot: 1,
                aim: 380,
                power: 76,
                retreat: Retreat::Flee,
                only_if_arrived: true,
                allow_self_blast: false,
            }
        );
        // Slot 7 (0-based 6) round-trips cleanly.
        let p_ult = TurnPlan::from_json(
            r#"[{"cast": {"slot": 7, "aim_deg": 45, "power": 0.9, "retreat": "flee"}}]"#,
        )
        .unwrap();
        assert!(matches!(p_ult.steps[0], Step::Cast { slot: 6, .. }));
        assert_eq!(TurnPlan::from_value(p_ult.to_json()).unwrap(), p_ult);
        let p2 = TurnPlan::from_json(
            r#"[{"cast": {"slot": 1, "aim_deg": 0, "power": 1, "only_if_arrived": false, "allow_self_blast": true}}]"#,
        )
        .unwrap();
        assert!(matches!(
            p2.steps[0],
            Step::Cast {
                only_if_arrived: false,
                allow_self_blast: true,
                ..
            }
        ));
        assert_eq!(TurnPlan::from_value(p2.to_json()).unwrap(), p2);
        let back = TurnPlan::from_value(p.to_json()).unwrap();
        assert_eq!(back, p);
        let p = TurnPlan::from_json(
            r#"[{"walk": {"dir": "left", "px": 12}}, {"cast": {"slot": 1, "aim_deg": 0, "power": 1, "retreat": {"to": [3, 4]}}}]"#,
        )
        .unwrap();
        assert!(matches!(
            p.steps[1],
            Step::Cast {
                retreat: Retreat::To([3, 4]),
                ..
            }
        ));
        assert_eq!(
            TurnPlan::from_json(r#"["end_turn"]"#).unwrap().steps,
            vec![Step::EndTurn]
        );
        assert!(
            TurnPlan::from_json(r#"[{"cast": {"slot": 1, "aim_deg": 0, "power": 1, "retreat": "flee_away_from_shot"}}]"#)
                .is_ok()
        );
        let ps = TurnPlan::from_json(
            r#"[{"cast_stroke": {"wand": 1, "points": [[120, 200], [150, 180], [180, 180]], "retreat": "left"}}]"#,
        )
        .unwrap();
        assert_eq!(TurnPlan::from_value(ps.to_json()).unwrap(), ps);
        assert!(matches!(
            ps.steps[0],
            Step::CastStroke {
                slot: 0,
                stroke: sim::Stroke { n: 3, .. },
                retreat: Retreat::Left,
                only_if_arrived: true,
            }
        ));
    }

    #[test]
    fn rejections_are_specific() {
        let e = |s: &str| TurnPlan::from_json(s).unwrap_err().to_string();
        assert!(e(r#"[{"cast_stroke": {"wand": 1, "points": []}}]"#).contains("1..=16"));
        assert!(e(r#"[{"cast_stroke": {"wand": 1, "points": [[-1, 5]]}}]"#).contains("0..=65535"));
        assert!(
            e(r#"[{"cast": {"slot": 8, "aim_deg": 0, "power": 1}}]"#)
                .contains("slot must be 1..=7")
        );
        assert!(
            e(r#"[{"cast": {"slot": 0, "aim_deg": 0, "power": 1}}]"#)
                .contains("slot must be 1..=7")
        );
        assert!(e(r#"[{"cast": {"wand": 1, "aim_deg": 0, "power": 1}}]"#).contains("bad plan"));
        assert!(
            e(r#"[{"cast": {"slot": 1, "aim_deg": 0, "power": 0}}]"#).contains("power must be")
        );
        assert!(e(r#"["end_turn", {"wait": {"ticks": 3}}]"#).contains("must be the last step"));
        assert!(e(r#"[{"wait": {"ticks": 0}}]"#).contains("1..=1800"));
        assert!(e(r#"[{"jump": {}}]"#).contains("bad plan"));
        assert!(e(r#"[]"#).contains("at least one step"));
        assert!(e("{").contains("not valid JSON"));
    }
}
