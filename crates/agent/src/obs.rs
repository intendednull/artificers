//! The observation (tech §5.2): JSON at three detail levels, facts first, grids as context.
//!
//! | Level | Contents | Token target (chars/4) |
//! | :--- | :--- | :--- |
//! | `brief` | arena size, turn, artificers with relations, spells, swift, hazards, events | ≤ 800 |
//! | `standard` | + scaled skyline, coarse map (≤ 64×36 cells, scale 8/12/16), 2× local map (48×32) | ≤ 3 500 |
//! | `full` | + fine map at half the coarse scale (scale 4/6/8) | ≤ 8 000 |
//!
//! Coordinates are pixels, `x` right, `y` **down**; a artificer's `pos` is its hitbox centre (8×14).
//! `rel.up` is positive when the other artificer is higher. Maps show each block's highest
//! `obs_priority` material (ties: the most frequent, then the lower id), so a one-pixel fuse
//! survives downsampling; artificers are digits `1`–`9` (`W1` = `1`).

use std::collections::BTreeMap;

use serde::Serialize;
use sim::tables::{DeliveryKind, ModuleKind, StatusKind, TriggerKind};
use sim::{ArtificerView, MatId, Phase, Px, SeatId, Sim, TurnPhase, validate_spellbook};

use crate::world::{
    blocks, dangerous, dist, feet, line_of_sight, mat_at, mat_name, phase_of, walk_room,
};
use crate::{MatchInfo, artificer_label, team_label};

/// Observation format version.
///
/// - v4: `PaintObs` metadata on `DeliveryKind::Paint` spell slots.
/// - v5: `arena: [w, h]`, `skyline_step`, and dynamic scale selection (`map_scales`) for
///   arbitrary valid `W×H` maps (`Map-0`).
/// - v6: same JSON layout as v5. Any slot can earn `ult` at active weight 9 or above.
///   An active Apex rune raises weight to at least 9. Idle runes remain in `modules` but
///   contribute no weight. `cooldown` is the base wait, `cd` the actual remaining wait.
pub const OBS_VERSION: u32 = 6;

/// Coarse map cell budget (`64 × 36 = 2 304`, matching Small `512×288` at scale 8).
pub const COARSE_MAP_CELL_BUDGET: u32 = 64 * 36;

/// Chooses `(coarse_scale, fine_scale)` in pixels per glyph for an arena of size `w × h`.
///
/// Picks the smallest multiple of 4 (`>= 8`) whose grid `ceil(w / s) × ceil(h / s)` fits inside
/// [`COARSE_MAP_CELL_BUDGET`], with `fine_scale = coarse_scale / 2`:
/// - `XS 256×160`, `Tall 256×512`, `S 512×288` → `(8, 4)`
/// - `Wide 1024×256`, `M 768×432` → `(12, 6)`
/// - `L 1024×576` → `(16, 8)`
pub const fn map_scales(w: u16, h: u16) -> (u16, u16) {
    let mut coarse: u16 = 8;
    while (w.div_ceil(coarse) as u32) * (h.div_ceil(coarse) as u32) > COARSE_MAP_CELL_BUDGET {
        coarse += 4;
    }
    (coarse, coarse / 2)
}

/// How much to include.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Detail {
    Brief,
    Standard,
    Full,
}

impl Detail {
    pub fn parse(s: &str) -> Option<Detail> {
        match s {
            "brief" => Some(Detail::Brief),
            "standard" => Some(Detail::Standard),
            "full" => Some(Detail::Full),
            _ => None,
        }
    }

    /// Token target (tech §5.2), measured as chars/4.
    pub fn token_target(self) -> usize {
        match self {
            Detail::Brief => 800,
            Detail::Standard => 3_500,
            Detail::Full => 8_000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Observation {
    pub v: u32,
    pub turn: u32,
    pub round: u16,
    pub phase: TurnPhase,
    /// Arena dimensions `[width, height]` in pixels (`OBS_VERSION >= 5`).
    pub arena: [u16; 2],
    /// Your artificer: the active one if it belongs to you, else your first living one.
    pub you: Option<String>,
    /// It is your turn and the sim is waiting for your plan.
    pub your_turn: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ticks_left: Option<u32>,
    /// `-1.0..=1.0`; positive blows right.
    pub wind: f64,
    /// Relative to normal (1.0).
    pub gravity: f64,
    /// Downward acceleration of a spell with `gravity_pct` 100 in this match, px/tick²
    /// (multiply by the spell's `gravity_pct` / 100). A shot leaves at the spell's `speed` ×
    /// `power` px/tick.
    pub g_px_per_tick2: f64,
    pub sudden_death: SuddenDeathObs,
    pub artificers: Vec<ArtificerObs>,
    pub spells: Vec<SpellObs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swift: Option<SwiftObs>,
    pub hazards: Vec<HazardObs>,
    /// Pixel width of each [`Self::skyline`] column (`OBS_VERSION >= 5`, matches `map.scale`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skyline_step: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skyline: Option<Vec<i32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map: Option<MapObs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub map_fine: Option<MapObs>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local: Option<MapObs>,
    pub events: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outcome: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SuddenDeathObs {
    pub mode: Option<String>,
    pub starts_round: u16,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ArtificerObs {
    pub id: String,
    pub team: String,
    pub you: bool,
    pub ally: bool,
    pub pos: [i32; 2],
    pub hp: u16,
    pub hover: u8,
    pub knocked_out: bool,
    pub grounded: bool,
    pub stains: BTreeMap<String, u8>,
    /// Active statuses (A3: a stain at or above its status threshold), e.g. `Burning`.
    pub status: Vec<String>,
    pub standing_on: Option<String>,
    pub walk_room: Option<WalkRoom>,
    pub below: Option<String>,
    /// Relative to you (others only).
    pub rel: Option<Rel>,
    pub los: Option<Los>,
    pub near: Vec<String>,
    /// In danger (the HUD's red pip): hot terrain within 8 px (`"burning Wood 0 px"`,
    /// `"Fire 5 px"`) or `"low hp"` (≤ 25 %). Absent when safe or knocked out.
    pub danger: Option<String>,
    /// At `Detail::Brief` budget cascade levels 1/4, distant non-`you` artificers serialise as
    /// `{id, team, pos, hp}` only (`artificer-spec.md` §6).
    brief_compact: bool,
}

impl Serialize for ArtificerObs {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        if self.brief_compact {
            let mut st = serializer.serialize_struct("ArtificerObs", 4)?;
            st.serialize_field("id", &self.id)?;
            st.serialize_field("team", &self.team)?;
            st.serialize_field("pos", &self.pos)?;
            st.serialize_field("hp", &self.hp)?;
            return st.end();
        }
        let fields = 6
            + usize::from(self.you)
            + usize::from(self.ally)
            + usize::from(self.knocked_out)
            + usize::from(!self.stains.is_empty())
            + usize::from(!self.status.is_empty())
            + usize::from(self.standing_on.is_some())
            + usize::from(self.walk_room.is_some())
            + usize::from(self.below.is_some())
            + usize::from(self.rel.is_some())
            + usize::from(self.los.is_some())
            + usize::from(!self.near.is_empty())
            + usize::from(self.danger.is_some());
        let mut st = serializer.serialize_struct("ArtificerObs", fields)?;
        st.serialize_field("id", &self.id)?;
        st.serialize_field("team", &self.team)?;
        if self.you {
            st.serialize_field("you", &self.you)?;
        }
        if self.ally {
            st.serialize_field("ally", &self.ally)?;
        }
        st.serialize_field("pos", &self.pos)?;
        st.serialize_field("hp", &self.hp)?;
        st.serialize_field("hover", &self.hover)?;
        if self.knocked_out {
            st.serialize_field("knocked_out", &self.knocked_out)?;
        }
        st.serialize_field("grounded", &self.grounded)?;
        if !self.stains.is_empty() {
            st.serialize_field("stains", &self.stains)?;
        }
        if !self.status.is_empty() {
            st.serialize_field("status", &self.status)?;
        }
        if let Some(standing_on) = &self.standing_on {
            st.serialize_field("standing_on", standing_on)?;
        }
        if let Some(walk_room) = &self.walk_room {
            st.serialize_field("walk_room", walk_room)?;
        }
        if let Some(below) = &self.below {
            st.serialize_field("below", below)?;
        }
        if let Some(rel) = &self.rel {
            st.serialize_field("rel", rel)?;
        }
        if let Some(los) = &self.los {
            st.serialize_field("los", los)?;
        }
        if !self.near.is_empty() {
            st.serialize_field("near", &self.near)?;
        }
        if let Some(danger) = &self.danger {
            st.serialize_field("danger", danger)?;
        }
        st.end()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct WalkRoom {
    pub left: i32,
    pub right: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Rel {
    pub dx: i32,
    pub up: i32,
    pub dist: i32,
    /// Direct angle from you, degrees (0 = right, 90 = up).
    pub bearing_deg: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Los {
    pub clear: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub blocked_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<[i32; 2]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpellObs {
    pub slot: u8,
    /// True for spells with effective weight ≥ 9, regardless of slot.
    pub ult: bool,
    pub modules: Vec<String>,
    pub delivery: String,
    /// Turns this spell rests after a cast (derived from active weight).
    pub cooldown: u8,
    /// Turns of cooldown left now (`0` = ready).
    pub cd: u8,
    pub ready: bool,
    /// What an instant delivery (brush, ray, drill) does instead of flying; it then has no
    /// ballistics (QA2 N12: a brush listed projectile stats it never uses).
    pub instant: Option<String>,
    /// Full-power launch speed, px/tick, and gravity percent: enough to reason about arcs.
    /// `None` for instant deliveries.
    pub speed: Option<f64>,
    pub gravity_pct: Option<u16>,
    pub wind_pct: Option<u16>,
    pub damage: u16,
    pub blast_radius: Option<u16>,
    /// Paint stroke metadata when this slot's root delivery is `Paint` (`cast_stroke` or `cast`).
    pub paint: Option<PaintObs>,
    /// At `Detail::Brief`, a spell that is not ready this turn serialises as `{slot, delivery, cd}`
    /// only (`artificer-spec.md` §6), while keeping the full Rust fields for CLI options formatting.
    brief_elided: bool,
}

/// Parameters for a `DeliveryKind::Paint` spell slot (`OBS_VERSION >= 4`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PaintObs {
    pub material: String,
    pub reach_px: u16,
    pub ink_px: u16,
    pub brush_radius: u16,
    pub max_points: u8,
}

impl Serialize for SpellObs {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        if self.brief_elided {
            let mut st = serializer.serialize_struct("SpellObs", 3)?;
            st.serialize_field("slot", &self.slot)?;
            st.serialize_field("delivery", &self.delivery)?;
            st.serialize_field("cd", &self.cd)?;
            return st.end();
        }
        let fields = 7
            + usize::from(self.ult)
            + usize::from(self.instant.is_some())
            + usize::from(self.speed.is_some())
            + usize::from(self.gravity_pct.is_some())
            + usize::from(self.wind_pct.is_some())
            + usize::from(self.blast_radius.is_some())
            + usize::from(self.paint.is_some());
        let mut st = serializer.serialize_struct("SpellObs", fields)?;
        st.serialize_field("slot", &self.slot)?;
        if self.ult {
            st.serialize_field("ult", &self.ult)?;
        }
        st.serialize_field("modules", &self.modules)?;
        st.serialize_field("delivery", &self.delivery)?;
        st.serialize_field("cooldown", &self.cooldown)?;
        st.serialize_field("cd", &self.cd)?;
        st.serialize_field("ready", &self.ready)?;
        if let Some(instant) = &self.instant {
            st.serialize_field("instant", instant)?;
        }
        if let Some(speed) = &self.speed {
            st.serialize_field("speed", speed)?;
        }
        if let Some(gravity_pct) = &self.gravity_pct {
            st.serialize_field("gravity_pct", gravity_pct)?;
        }
        if let Some(wind_pct) = &self.wind_pct {
            st.serialize_field("wind_pct", wind_pct)?;
        }
        st.serialize_field("damage", &self.damage)?;
        if let Some(blast_radius) = &self.blast_radius {
            st.serialize_field("blast_radius", blast_radius)?;
        }
        if let Some(paint) = &self.paint {
            st.serialize_field("paint", paint)?;
        }
        st.end()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SwiftObs {
    pub name: String,
    /// Turns this utility rests after use.
    pub cooldown: u8,
    /// Turns of cooldown left now (`0` = ready).
    pub cd: u8,
    pub ready: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct HazardObs {
    pub mat: String,
    /// `[x0, y0, x1, y1]`, inclusive pixels.
    pub bbox: [i32; 4],
    pub cells: u32,
    pub near: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MapObs {
    pub scale: u16,
    /// Top-left pixel of the map (non-zero only for `local`).
    #[serde(skip_serializing_if = "is_origin")]
    pub origin: [i32; 2],
    pub legend: BTreeMap<String, String>,
    pub rows: Vec<String>,
}

fn is_origin(o: &[i32; 2]) -> bool {
    *o == [0, 0]
}

/// Builds the observation for `seat`. `events` are the lines since this seat's last
/// observation ([`crate::EventLog::since`]); the last 30 are kept (12 at `brief`).
pub fn observe(
    sim: &Sim,
    info: &MatchInfo,
    seat: SeatId,
    detail: Detail,
    events: &[String],
) -> Observation {
    let t = sim.turn();
    let artificers = sim.artificers();
    let mine = |w: &ArtificerView| w.seat == Some(seat);
    let me = t
        .active_artificer
        .and_then(|id| artificers.iter().find(|w| w.id == id && mine(w)))
        .or_else(|| artificers.iter().find(|w| mine(w) && w.alive))
        .or_else(|| artificers.iter().find(|w| mine(w)))
        .copied();
    let my_team = info.seats.get(usize::from(seat.0)).map(|s| s.team);
    let your_turn = matches!(t.phase, TurnPhase::Action) && t.active_seat == Some(seat);

    let wiz_obs: Vec<ArtificerObs> = artificers
        .iter()
        .filter(|w| w.alive || detail != Detail::Brief)
        .map(|w| artificer_obs(sim, w, me.as_ref(), my_team, detail))
        .collect();

    let (spells, swift) = match me {
        Some(me) => loadout(sim, info, &me, detail),
        None => (Vec::new(), None),
    };
    let max_hazards = if detail == Detail::Brief { 5 } else { 10 };
    let keep = if detail == Detail::Brief { 12 } else { 30 };
    let events = events[events.len().saturating_sub(keep)..].to_vec();
    let sd = info.config.sudden_death;
    let (gw, gh) = sim.size();
    let (map, map_fine, local, skyline_step, skyline) = if detail >= Detail::Standard {
        let (coarse, fine) = map_scales(gw, gh);
        let coarse_cols = i32::from(gw.div_ceil(coarse));
        let coarse_rows = i32::from(gh.div_ceil(coarse));
        let fine_cols = i32::from(gw.div_ceil(fine));
        let fine_rows = i32::from(gh.div_ceil(fine));
        let local = me.map(|me| {
            let s = 2i32;
            let lw = 48i32.min(i32::from(gw.div_ceil(s as u16)).max(1));
            let lh = 32i32.min(i32::from(gh.div_ceil(s as u16)).max(1));
            // Clamped to the grid, so the reported top-left is the first rendered pixel.
            let origin = Px {
                x: (me.pos.x - lw * s / 2).clamp(0, (i32::from(gw) - lw * s).max(0)),
                y: (me.pos.y - lh * s / 2).clamp(0, (i32::from(gh) - lh * s).max(0)),
            };
            glyph_map(sim, &artificers, origin, s, lw, lh)
        });
        (
            Some(glyph_map(
                sim,
                &artificers,
                Px { x: 0, y: 0 },
                i32::from(coarse),
                coarse_cols,
                coarse_rows,
            )),
            (detail == Detail::Full).then(|| {
                glyph_map(
                    sim,
                    &artificers,
                    Px { x: 0, y: 0 },
                    i32::from(fine),
                    fine_cols,
                    fine_rows,
                )
            }),
            local,
            Some(coarse),
            Some(skyline(sim, i32::from(coarse))),
        )
    } else {
        (None, None, None, None, None)
    };
    let mut obs = Observation {
        v: OBS_VERSION,
        turn: t.turn + 1,
        round: t.round,
        phase: t.phase,
        arena: [gw, gh],
        you: me.map(|w| artificer_label(w.id)),
        your_turn,
        ticks_left: t.ticks_left,
        wind: f64::from(t.wind) / 100.0,
        gravity: f64::from(info.config.gravity.pct()) / 100.0,
        g_px_per_tick2: f64::from(BASE_GRAVITY_FX * i32::from(info.config.gravity.pct()) / 100)
            / 256.0,
        sudden_death: SuddenDeathObs {
            mode: sd.calamity.map(|c| format!("{c:?}")),
            starts_round: sd.start_round,
            active: t.sudden_death,
        },
        artificers: wiz_obs,
        spells,
        swift,
        hazards: hazards(sim, &artificers, max_hazards),
        skyline_step,
        skyline,
        map,
        map_fine,
        local,
        events,
        outcome: t.outcome.map(|o| match o {
            sim::Outcome::Win(team) => format!("team {} wins", team_label(team)),
            sim::Outcome::Draw => "draw".into(),
        }),
    };
    if detail == Detail::Brief {
        compact_brief(&mut obs, me.map(|w| w.pos));
    }
    obs
}

/// Applies the `Detail::Brief` budget cascade (levels 1..=5, `artificer-spec.md` §6) only while
/// the serialised observation exceeds 800 tokens (chars/4). Duels stay at level 0 untouched.
fn compact_brief(obs: &mut Observation, me_pos: Option<Px>) {
    let cap = Detail::Brief.token_target();
    if obs.approx_tokens() <= cap {
        return;
    }
    let compact_others = |artificers: &mut [ArtificerObs], keep_full_others: usize| {
        let mut others: Vec<(i32, usize)> = artificers
            .iter()
            .enumerate()
            .filter(|(_, w)| !w.you && !w.knocked_out)
            .map(|(idx, w)| (w.rel.map_or(i32::MAX, |r| r.dist), idx))
            .collect();
        others.sort_by(|&(da, ia), &(db, ib)| {
            da.cmp(&db)
                .then_with(|| artificers[ia].id.cmp(&artificers[ib].id))
        });
        for (rank, &(_, idx)) in others.iter().enumerate() {
            artificers[idx].brief_compact = rank >= keep_full_others;
        }
    };
    // Level 1: `you` and the 2 nearest living others keep full rows; others -> `{id, team, pos, hp}`.
    compact_others(&mut obs.artificers, 2);
    if obs.approx_tokens() <= cap {
        return;
    }
    // Level 2: events -> last 6.
    if obs.events.len() > 6 {
        let cut = obs.events.len() - 6;
        obs.events.drain(..cut);
    }
    if obs.approx_tokens() <= cap {
        return;
    }
    // Level 3: hazards -> nearest 3.
    if obs.hazards.len() > 3 {
        if let Some(p) = me_pos {
            let hdist = |b: [i32; 4]| {
                let dx = if p.x < b[0] {
                    b[0] - p.x
                } else if p.x > b[2] {
                    p.x - b[2]
                } else {
                    0
                };
                let dy = if p.y < b[1] {
                    b[1] - p.y
                } else if p.y > b[3] {
                    p.y - b[3]
                } else {
                    0
                };
                dist(dx, dy)
            };
            obs.hazards.sort_by(|a, b| {
                hdist(a.bbox)
                    .cmp(&hdist(b.bbox))
                    .then(b.cells.cmp(&a.cells))
                    .then(a.bbox.cmp(&b.bbox))
            });
        }
        obs.hazards.truncate(3);
    }
    if obs.approx_tokens() <= cap {
        return;
    }
    // Level 4: only the 1 nearest living other keeps a full row.
    compact_others(&mut obs.artificers, 1);
    if obs.approx_tokens() <= cap {
        return;
    }
    // Level 5: events -> last 3.
    if obs.events.len() > 3 {
        let cut = obs.events.len() - 3;
        obs.events.drain(..cut);
    }
}

pub fn stain_name(i: usize) -> &'static str {
    const NAMES: [&str; sim::STATUS_KINDS] = [
        "Wet",
        "Oiled",
        "Burning",
        "Corroding",
        "Slimed",
        "Choking",
        "Chilled",
        "Shocked",
        "Polymorphed",
    ];
    // Keep in step with StatusKind's order.
    const _: () = assert!(StatusKind::Polymorphed as usize == 8);
    NAMES.get(i).copied().unwrap_or("?")
}

fn artificer_obs(
    sim: &Sim,
    w: &ArtificerView,
    me: Option<&ArtificerView>,
    my_team: Option<sim::TeamId>,
    detail: Detail,
) -> ArtificerObs {
    let you = me.is_some_and(|m| m.id == w.id);
    let stains = w
        .stains
        .iter()
        .enumerate()
        .filter(|(_, g)| **g > 0)
        .map(|(i, g)| (stain_name(i).to_string(), *g))
        .collect();
    let (rel, los) = match me {
        Some(m) if !you && w.alive => {
            let (dx, dy) = (w.pos.x - m.pos.x, w.pos.y - m.pos.y);
            let bearing = crate::decideg_from_angle(bearing(dx, -dy));
            let los = match line_of_sight(sim, m.pos, w.pos) {
                None => Los {
                    clear: true,
                    blocked_by: None,
                    at: None,
                },
                Some((at, mat)) => Los {
                    clear: false,
                    blocked_by: Some(mat_name(sim, mat)),
                    at: Some([at.x, at.y]),
                },
            };
            (
                Some(Rel {
                    dx,
                    up: -dy,
                    dist: dist(dx, dy),
                    bearing_deg: (bearing + 5) / 10 % 360,
                }),
                Some(los),
            )
        }
        _ => (None, None),
    };
    let alive = w.alive && w.hp > 0;
    ArtificerObs {
        id: artificer_label(w.id),
        team: team_label(w.team),
        you,
        ally: !you && my_team == Some(w.team),
        pos: [w.pos.x, w.pos.y],
        hp: w.hp,
        hover: w.hover,
        knocked_out: !alive,
        grounded: w.grounded,
        stains,
        status: sim
            .tables()
            .statuses
            .iter()
            .filter(|p| {
                p.threshold > 0
                    && w.stains
                        .get(p.kind as usize)
                        .is_some_and(|&g| g >= p.threshold)
            })
            .map(|p| format!("{:?}", p.kind))
            .collect(),
        standing_on: w.standing_on.map(|m| mat_name(sim, m)),
        walk_room: (you && alive && w.grounded).then(|| WalkRoom {
            left: walk_room(sim, w, -1, 64),
            right: walk_room(sim, w, 1, 64),
        }),
        below: if alive { below(sim, w) } else { None },
        rel,
        los,
        near: if alive && detail != Detail::Brief || you {
            near(sim, w, 24, 4)
        } else {
            Vec::new()
        },
        danger: crate::world::danger(sim, w).map(|d| match d {
            crate::world::Danger::Hot { mat, burning, px } => format!(
                "{}{} {px} px",
                if burning { "burning " } else { "" },
                mat_name(sim, mat)
            ),
            crate::world::Danger::LowHp => "low hp".into(),
        }),
        brief_compact: false,
    }
}

/// Binary angle of the vector `(dx, up)` by integer search over the sim's own sine table.
pub fn bearing(dx: i32, up: i32) -> sim::Angle {
    if dx == 0 && up == 0 {
        return 0;
    }
    // Coarse-to-fine search on the cross product sign: deterministic and float-free.
    let score = |a: sim::Angle| {
        let (c, s) = (i64::from(sim::trig::cos(a)), i64::from(sim::trig::sin(a)));
        // Dot product: larger is closer.
        i64::from(dx) * c + i64::from(up) * s
    };
    let mut best: sim::Angle = 0;
    let mut best_s = i64::MIN;
    for k in 0..64u32 {
        let a = (k * 1024) as sim::Angle; // < 65 536
        let s = score(a);
        if s > best_s {
            best_s = s;
            best = a;
        }
    }
    let mut step: i32 = 512;
    while step >= 1 {
        for d in [-step, step] {
            let a = (i32::from(best) + d).rem_euclid(65_536) as sim::Angle;
            let s = score(a);
            if s > best_s {
                best_s = s;
                best = a;
            }
        }
        step /= 2;
    }
    best
}

/// The first dangerous or liquid thing straight below the artificer, or the abyss.
fn below(sim: &Sim, w: &ArtificerView) -> Option<String> {
    let f = feet(w);
    let (_, h) = sim.size();
    let mut solid_seen = false;
    for y in f.y + 1..i32::from(h) {
        let Some(m) = mat_at(sim, f.x, y) else {
            break;
        };
        if dangerous(sim, m) || (phase_of(sim, m) == Phase::Liquid) {
            return Some(format!("{}, {} px down", mat_name(sim, m), y - f.y));
        }
        if blocks(sim, f.x, y) {
            solid_seen = true;
            if y - f.y > 160 {
                break;
            }
        }
    }
    (!solid_seen).then(|| "abyss (no ground below)".into())
}

/// Notable materials (not Air, not plain terrain) within `r` px, nearest first, one per kind.
fn near(sim: &Sim, w: &ArtificerView, r: i32, max: usize) -> Vec<String> {
    let mut found: Vec<(i32, MatId, i32, i32)> = Vec::new();
    for dy in (-r..=r).step_by(2) {
        for dx in (-r..=r).step_by(2) {
            let (x, y) = (w.pos.x + dx, w.pos.y + dy);
            let Some(m) = mat_at(sim, x, y) else { continue };
            if m == MatId::AIR {
                continue;
            }
            let notable = dangerous(sim, m)
                || matches!(phase_of(sim, m), Phase::Liquid | Phase::Gas)
                || sim
                    .tables()
                    .mat(m)
                    .is_some_and(|p| p.tags.contains(sim::tables::MatTags::FLAMMABLE));
            if !notable {
                continue;
            }
            let d = dist(dx, dy);
            match found.iter_mut().find(|f| f.1 == m) {
                Some(f) if d < f.0 => *f = (d, m, dx, dy),
                Some(_) => {}
                None => found.push((d, m, dx, dy)),
            }
        }
    }
    found.sort_by_key(|f| (f.0, f.1));
    found
        .into_iter()
        .take(max)
        .map(|(d, m, dx, dy)| format!("{} {d} px {}", mat_name(sim, m), direction(dx, dy)))
        .collect()
}

fn direction(dx: i32, dy: i32) -> &'static str {
    let (ax, ay) = (dx.abs(), dy.abs());
    if ax <= 2 && ay <= 2 {
        "here"
    } else if ax >= 2 * ay {
        if dx < 0 { "left" } else { "right" }
    } else if ay >= 2 * ax {
        if dy < 0 { "above" } else { "below" }
    } else {
        match (dx < 0, dy < 0) {
            (true, true) => "up-left",
            (false, true) => "up-right",
            (true, false) => "down-left",
            (false, false) => "down-right",
        }
    }
}

/// What an instant delivery does, and the trigger payload after it, if any. `None` for flying
/// deliveries.
fn instant_note(
    sim: &Sim,
    spell: &[sim::ModuleRef],
    shot: &crate::aim::ShotParams,
) -> Option<String> {
    let t = sim.tables();
    let props = |r: &sim::ModuleRef| t.modules.get(usize::from(r.module));
    let root = spell
        .iter()
        .find(|r| props(r).is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_))))?;
    let m = props(root)?;
    let what = match shot.kind {
        DeliveryKind::Brush if m.id == "gas" => format!("gas plume {} px along aim", shot.range),
        DeliveryKind::Brush if m.id == "liquid" => format!(
            "{} jet {} px along aim",
            shot.material.map_or("Liquid".into(), |x| mat_name(sim, x)),
            shot.range
        ),
        DeliveryKind::Drill if m.id == "line" => format!("line up to {} px along aim", shot.range),
        DeliveryKind::Brush => format!(
            "{1} stream ~{0} px along aim, 0.7 s",
            shot.cells / 2,
            root.material
                .map_or("material".into(), |x| mat_name(sim, x))
        ),
        DeliveryKind::Arc => format!("ray up to {} px along aim", m.stats.range),
        DeliveryKind::Drill => format!("tunnel up to {} px along aim", m.stats.range),
        DeliveryKind::Construct(sim::tables::ConstructShape::Bridge) => format!(
            "{} bridge {}×{} px along aim",
            root.material
                .map_or("material".into(), |x| mat_name(sim, x)),
            m.stats.range,
            m.stats.width.max(1)
        ),
        DeliveryKind::Paint => format!(
            "paints {} stroke (reach {} px, ink {} px, r {} px); use cast_stroke with 1..=16 points or plain cast",
            root.material
                .map_or("material".into(), |x| mat_name(sim, x)),
            shot.range,
            shot.cells,
            shot.width
        ),
        _ => return None,
    };
    // A link on a companion delivery does not fire at the end of this ray.
    if !shot.has_trigger {
        return Some(what);
    }
    let mut after = spell.iter().skip_while(|r| !std::ptr::eq(*r, root)).skip(1);
    let trig = after.find_map(|r| match props(r)?.kind {
        ModuleKind::Trigger(k) => Some(k),
        _ => None,
    });
    let payload = after
        .find(|r| props(r).is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_))))
        .and_then(props);
    Some(match (trig, payload) {
        (Some(k), Some(p)) => format!(
            "{what}; {} {} from its end",
            match k {
                TriggerKind::Timer { ticks } => format!("{:.1} s later", f64::from(ticks) / 60.0),
                TriggerKind::OnImpact => "on impact".into(),
                TriggerKind::Apex => "at its apex".into(),
                TriggerKind::OnBounce => "on bounce".into(),
            },
            p.id
        ),
        _ => what,
    })
}

fn loadout(
    sim: &Sim,
    info: &MatchInfo,
    me: &ArtificerView,
    detail: Detail,
) -> (Vec<SpellObs>, Option<SwiftObs>) {
    let t = sim.tables();
    let book = me
        .seat
        .and_then(|s| info.book(s))
        .unwrap_or(&t.default_spellbook);
    let costs = validate_spellbook(t, book).ok();
    let mut spells = Vec::new();
    for i in 0..sim::SLOTS {
        let Some((w, _)) = book.slot(i as u8) else {
            continue;
        };
        let modules: Vec<String> =
            w.0.iter()
                .filter(|r| {
                    t.modules
                        .get(usize::from(r.module))
                        .is_none_or(|m| m.id != "stamp_row")
                })
                .map(|r| {
                    let id = t
                        .modules
                        .get(usize::from(r.module))
                        .map_or("?", |m| m.id.as_str());
                    match r.material {
                        Some(m) => format!("{id}[{}]", mat_name(sim, m)),
                        None => id.to_string(),
                    }
                })
                .collect();
        let shot = crate::aim::ShotParams::of_spell(t, &w.0);
        let instant = shot.and_then(|s| instant_note(sim, &w.0, &s));
        let paint = shot.and_then(|s| {
            (s.kind == DeliveryKind::Paint).then(|| PaintObs {
                material: s.material.map_or("material".into(), |x| mat_name(sim, x)),
                reach_px: s.range,
                ink_px: s.cells,
                brush_radius: s.width,
                max_points: sim::STROKE_MAX_PTS as u8,
            })
        });
        let flies = shot.filter(|_| instant.is_none());
        let weight = costs.as_ref().map_or(0, |c| c[i].pts);
        let cd = me.cooldowns[i];
        let castable = costs.is_some() && shot.is_some() && cd == 0;
        spells.push(SpellObs {
            slot: (i + 1) as u8, // 1..=7
            ult: sim::legacy_ultimate(t, &w.0),
            delivery: shot
                .and_then(|s| t.modules.get(usize::from(s.module)))
                .map_or("none".into(), |m| m.id.clone()),
            modules,
            instant,
            cooldown: sim::spell_cooldown(weight),
            cd,
            ready: castable,
            speed: flies.map(|s| f64::from(s.speed) / 256.0),
            gravity_pct: flies.map(|s| s.gravity_pct),
            wind_pct: flies.map(|s| s.wind_pct),
            damage: shot.map_or(0, |s| s.damage),
            blast_radius: shot.and_then(|s| s.blast_radius),
            paint,
            brief_elided: detail == Detail::Brief && !castable,
        });
    }
    let swift = t
        .utilities
        .get(usize::from(book.swift.0))
        .map(|u| SwiftObs {
            name: u.id.clone(),
            cooldown: u.cooldown_turns,
            cd: me.swift_cooldown,
            ready: me.swift_cooldown == 0 && !sim.turn().swift_used,
        });
    (spells, swift)
}

/// Dangerous regions: per material, 4-px blocks joined 8-way, largest first.
fn hazards(sim: &Sim, artificers: &[ArtificerView], max: usize) -> Vec<HazardObs> {
    const B: i32 = 4;
    let (w, h) = sim.size();
    let (bw, bh) = ((i32::from(w) + B - 1) / B, (i32::from(h) + B - 1) / B);
    // Per block: the dangerous material with most cells and its count.
    let mut grid: Vec<Option<(MatId, u32)>> = vec![None; (bw * bh) as usize]; // ≥ 0
    for by in 0..bh {
        for bx in 0..bw {
            let mut counts: Vec<(MatId, u32)> = Vec::new();
            for y in by * B..(by * B + B).min(i32::from(h)) {
                for x in bx * B..(bx * B + B).min(i32::from(w)) {
                    if let Some(m) = mat_at(sim, x, y)
                        && dangerous(sim, m)
                    {
                        match counts.iter_mut().find(|c| c.0 == m) {
                            Some(c) => c.1 += 1,
                            None => counts.push((m, 1)),
                        }
                    }
                }
            }
            grid[(by * bw + bx) as usize] = counts.into_iter().max_by_key(|c| (c.1, !c.0.0));
        }
    }
    let mut seen = vec![false; grid.len()];
    let mut out: Vec<(u32, HazardObs)> = Vec::new();
    let mut stack = Vec::new();
    for start in 0..grid.len() {
        let Some((m, _)) = grid[start] else { continue };
        if seen[start] {
            continue;
        }
        seen[start] = true;
        stack.push(start);
        let (mut x0, mut y0, mut x1, mut y1, mut cells) = (i32::MAX, i32::MAX, 0, 0, 0u32);
        while let Some(i) = stack.pop() {
            let (bx, by) = (i as i32 % bw, i as i32 / bw); // < grid size
            cells += grid[i].map_or(0, |g| g.1);
            x0 = x0.min(bx * B);
            y0 = y0.min(by * B);
            x1 = x1.max(bx * B + B - 1);
            y1 = y1.max(by * B + B - 1);
            for (dx, dy) in [
                (-1, -1),
                (0, -1),
                (1, -1),
                (-1, 0),
                (1, 0),
                (-1, 1),
                (0, 1),
                (1, 1),
            ] {
                let (nx, ny) = (bx + dx, by + dy);
                if nx < 0 || ny < 0 || nx >= bw || ny >= bh {
                    continue;
                }
                let j = (ny * bw + nx) as usize; // in range
                if !seen[j] && grid[j].is_some_and(|g| g.0 == m) {
                    seen[j] = true;
                    stack.push(j);
                }
            }
        }
        let near = artificers
            .iter()
            .filter(|w| w.alive)
            .map(|w| {
                let dx = if w.pos.x < x0 {
                    x0 - w.pos.x
                } else if w.pos.x > x1 {
                    w.pos.x - x1
                } else {
                    0
                };
                let dy = if w.pos.y < y0 {
                    y0 - w.pos.y
                } else if w.pos.y > y1 {
                    w.pos.y - y1
                } else {
                    0
                };
                (dist(dx, dy), w)
            })
            .min_by_key(|(d, w)| (*d, w.id))
            .map_or(String::new(), |(d, w)| {
                if d == 0 {
                    format!("{} is in it", artificer_label(w.id))
                } else {
                    format!("{}, {d} px", artificer_label(w.id))
                }
            });
        out.push((
            cells,
            HazardObs {
                mat: mat_name(sim, m),
                bbox: [x0, y0, x1.min(i32::from(w) - 1), y1.min(i32::from(h) - 1)],
                cells,
                near,
            },
        ));
    }
    out.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.bbox.cmp(&b.1.bbox)));
    out.into_iter().take(max).map(|(_, h)| h).collect()
}

/// The sim's base gravity, Fx/tick² (`sim::actors::GRAVITY`, 0.19 px/tick²; not exported).
const BASE_GRAVITY_FX: i32 = 48;

/// Per `step`-px column, the `y` of the highest standable surface: a blocking cell with a
/// artificer's height of open grid above it (so a roof at the top edge does not count). `h` when
/// the column has none.
pub fn skyline(sim: &Sim, step: i32) -> Vec<i32> {
    let step = step.max(1);
    let (w, h) = sim.size();
    let hh = crate::world::H;
    (0..(i32::from(w) + step - 1) / step)
        .map(|c| {
            (c * step..((c + 1) * step).min(i32::from(w)))
                .map(|x| {
                    let mut open = 0;
                    (0..i32::from(h))
                        .find(|&y| {
                            if blocks(sim, x, y) {
                                let stand = open >= hh;
                                open = 0;
                                stand
                            } else {
                                open += 1;
                                false
                            }
                        })
                        .unwrap_or(i32::from(h))
                })
                .min()
                .unwrap_or(i32::from(h))
        })
        .collect()
}

/// A glyph map: `cols × rows` characters, each covering `scale × scale` pixels from `origin`.
/// Off-grid blocks are blank (` `).
pub fn glyph_map(
    sim: &Sim,
    artificers: &[ArtificerView],
    origin: Px,
    scale: i32,
    cols: i32,
    rows: i32,
) -> MapObs {
    let scale = scale.max(1);
    let cols = cols.max(0);
    let rows = rows.max(0);
    let (gw, gh) = sim.size();
    let t = sim.tables();
    let mut used: Vec<MatId> = Vec::new();
    let mut lines = Vec::with_capacity(rows as usize); // small
    let mut counts: Vec<(MatId, u16)> = Vec::new();
    let mut wiz_used = Vec::new();
    for r in 0..rows {
        let mut line = String::with_capacity(cols as usize); // small
        for c in 0..cols {
            let (x0, y0) = (origin.x + c * scale, origin.y + r * scale);
            if let Some(w) = artificers.iter().find(|w| {
                w.alive
                    && w.pos.x >= x0
                    && w.pos.x < x0 + scale
                    && w.pos.y >= y0
                    && w.pos.y < y0 + scale
            }) {
                // A artificer beside a wall must not erase the wall: keep the terrain glyph when
                // half the on-grid block or more blocks, and say where the artificer is in the legend.
                let (gx0, gy0) = (x0.max(0), y0.max(0));
                let (gx1, gy1) = (
                    (x0 + scale).min(i32::from(gw)),
                    (y0 + scale).min(i32::from(gh)),
                );
                let area = ((gx1 - gx0).max(0) * (gy1 - gy0).max(0)).max(1) as usize;
                let solid = (gy0..gy1)
                    .flat_map(|y| (gx0..gx1).map(move |x| (x, y)))
                    .filter(|&(x, y)| blocks(sim, x, y))
                    .count();
                let hidden = solid * 2 >= area;
                wiz_used.push((w.id, hidden.then_some([w.pos.x, w.pos.y])));
                if !hidden {
                    let d = (u32::from(w.id.0) + 1).min(9);
                    line.push(char::from_digit(d, 10).unwrap_or('?'));
                    continue;
                }
            }
            counts.clear();
            for y in y0..y0 + scale {
                for x in x0..x0 + scale {
                    if let Some(m) = mat_at(sim, x, y) {
                        match counts.iter_mut().find(|e| e.0 == m) {
                            Some(e) => e.1 += 1,
                            None => counts.push((m, 1)),
                        }
                    }
                }
            }
            let best = counts
                .iter()
                .max_by_key(|(m, n)| (t.mat(*m).map_or(0, |p| p.obs_priority), *n, !m.0));
            match best {
                Some(&(m, _)) => {
                    let g = t.mat(m).map_or(b'?', |p| p.glyph);
                    line.push(char::from(g));
                    if !used.contains(&m) {
                        used.push(m);
                    }
                }
                None => line.push(' '),
            }
        }
        lines.push(line);
    }
    used.sort();
    let mut legend: BTreeMap<String, String> = used
        .into_iter()
        .map(|m| {
            let p = t.mat(m);
            (
                char::from(p.map_or(b'?', |p| p.glyph)).to_string(),
                mat_name(sim, m),
            )
        })
        .collect();
    wiz_used.sort();
    wiz_used.dedup();
    for (id, hidden) in wiz_used {
        let d = (u32::from(id.0) + 1).min(9);
        legend.insert(
            char::from_digit(d, 10).unwrap_or('?').to_string(),
            match hidden {
                Some([x, y]) => format!(
                    "{} (not drawn: its block is mostly terrain; at [{x}, {y}])",
                    artificer_label(id)
                ),
                None => artificer_label(id),
            },
        );
    }
    MapObs {
        scale: scale as u16, // ≤ 8
        origin: [origin.x, origin.y],
        legend,
        rows: lines,
    }
}

impl Observation {
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// The chars/4 token proxy used for the §5.2 targets.
    pub fn approx_tokens(&self) -> usize {
        self.to_json().len().div_ceil(4)
    }
}
