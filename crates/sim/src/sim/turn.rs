//! The turn and retreat-window state machine (tech §3.5, CD §1.3): `TurnIntro → Action →
//! Retreat → Chaos → TurnResolve`, quiescence, the win check, the sudden-death trigger, and the
//! interactive input of tech §2.6 step 1. `Sandbox` mode replaces the machine with one
//! always-interactive phase.

use serde::{Deserialize, Serialize};

use super::Sim;
use super::actors::{Artificer, HOVER_FULL, MAX_BODIES, NO_SEAT, REST_SPEED};
use super::spell::Origin;
use super::status;
use crate::rng::rng;
use crate::spellbook::{spell_cooldown_turns, validate_spellbook};
use crate::tables::{CalamityProps, DeliveryKind};
use crate::{
    Act, ArtificerId, Calamity, MatId, MatchMode, Needs, Outcome, PAINT_MAX_LEN, RejectReason,
    STROKE_MAX_PTS, SandboxOp, SeatId, SimEvent, Stroke, TeamId, TickInput, TurnPhase, WindPreset,
};

/// Emergency hover burst on entering `Retreat` (CD §1.3: +30 units).
const RETREAT_HOVER: u16 = 3_000;
/// Artificers a sandbox may hold, dummies included.
pub(super) const SANDBOX_MAX_ARTIFICERS: usize = 16;
/// Maximum live dummies in an open Sandbox session so all 6 player seats always fit (`Lab-1`).
pub(super) const OPEN_SANDBOX_MAX_DUMMIES: usize = SANDBOX_MAX_ARTIFICERS - super::MAX_SEATS;
const PAINT_MAX_RADIUS: u8 = 16;
/// rng stream.
const STREAM_WIND: u8 = 0x57;
/// No active artificer.
pub(super) const NONE: u8 = u8::MAX;

/// Turn machine state (hashed, snapshotted).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct TurnState {
    pub phase: TurnPhase,
    pub ticks_in_phase: u32,
    pub turn: u32,
    pub round: u16,
    pub active_seat: u8,
    pub active_artificer: u8,
    /// Per seat, the next artificer index (within the seat's artificers) to act.
    pub rotation: [u8; 6],
    /// Seats taken out by `remove_seat` (bit per seat).
    pub removed: u8,
    /// Seats that have had their turn this round.
    pub done: u8,
    pub cast: bool,
    /// Index of the spell cast this turn (exempt from this turn's cooldown tick).
    pub cast_spell: u8,
    pub swift_used: bool,
    pub no_cooldowns: bool,
    pub walk_dummies: bool,
    pub sudden_death: bool,
    /// Rows of lava tide risen so far.
    pub tide: u16,
    /// Last round the tide rose in.
    pub tide_round: u16,
    /// Distinct teams at match start.
    pub teams_at_start: u8,
    pub outcome: Option<Outcome>,
    /// The first tick's `PhaseChanged`/`TurnBegan` are still to be emitted.
    pub announce: bool,
    /// Ticks the world has run since the cast or pass, and how many it will. Both 0 until then: while
    /// somebody aims, things only fall and flow ([`Sim::world_stands`]).
    pub world: u16,
    pub world_end: u16,
    /// Ticks for which the gas still runs after a Gust Wave while the world stands.
    pub gust: u8,
}

impl TurnState {
    pub(super) fn sandbox() -> TurnState {
        TurnState {
            phase: TurnPhase::Sandbox,
            ticks_in_phase: 0,
            turn: 0,
            round: 1,
            active_seat: 0,
            active_artificer: NONE,
            rotation: [0; 6],
            removed: 0,
            done: 0,
            cast: false,
            cast_spell: 0,
            swift_used: false,
            no_cooldowns: false,
            walk_dummies: false,
            sudden_death: false,
            tide: 0,
            tide_round: 0,
            teams_at_start: 0,
            outcome: None,
            announce: false,
            world: 0,
            world_end: 0,
            gust: 0,
        }
    }
}

impl Sim {
    // -------------------------------------------------------------------- setup

    /// Turn 0: the first seat from `first_seat(seed, seats)`; its intro runs at `new`.
    pub(super) fn start_turns(&mut self) {
        let mut teams: Vec<u8> = self.state.artificers.iter().map(|w| w.team).collect();
        teams.sort_unstable();
        teams.dedup();
        let mut t = TurnState::sandbox();
        t.teams_at_start = u8::try_from(teams.len()).unwrap_or(u8::MAX);
        if self.state.config.mode == MatchMode::Live {
            self.state.turn = t;
            self.start_live(super::live::LiveKind::LiveTrial);
            return;
        }
        if self.state.config.mode == MatchMode::Sandbox {
            t.active_artificer = self.state.artificers.first().map_or(NONE, |w| w.id);
            self.state.turn = t;
            if self.state.seats > 1 {
                self.start_live(super::live::LiveKind::OpenSandbox);
            }
            return;
        }
        // Only archived recipes have an opening lock. All workshop keys
        // start ready, with their ordinary recovery applied after casting.
        for w in &mut self.state.artificers {
            if let Some(book) = self.state.books.get(usize::from(w.seat))
                && let Ok(costs) = validate_spellbook(&self.tables, book)
            {
                for (cd, spell) in w
                    .cooldowns
                    .iter_mut()
                    .zip(book.spells.iter().chain(&book.ultimates))
                {
                    *cd = u8::from(crate::legacy_ultimate(&self.tables, &spell.0));
                }
                w.cooldowns[crate::spellbook::opener(&costs)] = 0;
            }
        }
        let first = crate::first_seat(self.state.seed, self.state.seats);
        t.active_seat = first.0;
        self.state.turn = t;
        self.begin_turn(first.0, &mut Vec::new());
        self.state.turn.announce = true;
    }

    // -------------------------------------------------------------------- queries

    pub(super) fn needs_now(&self) -> Needs {
        let t = &self.state.turn;
        if let Some(o) = t.outcome {
            return Needs::Finished(o);
        }
        if self.state.live.is_some() {
            return Needs::All;
        }
        match t.phase {
            TurnPhase::Sandbox => Needs::Input(SeatId(0)),
            TurnPhase::Action | TurnPhase::Retreat if self.match_decided() => Needs::Nothing,
            TurnPhase::Action | TurnPhase::Retreat if t.removed & (1 << t.active_seat) == 0 => {
                Needs::Input(SeatId(t.active_seat))
            }
            _ => Needs::Nothing,
        }
    }

    /// At most one team has a standing artificer in play (counting non-removed seats): the match is
    /// decided (Q4-6, tech §4.3).
    pub(super) fn match_decided(&self) -> bool {
        let mut teams: Vec<u8> = self
            .state
            .artificers
            .iter()
            .filter(|w| self.in_play(w))
            .map(|w| w.team)
            .collect();
        teams.sort_unstable();
        teams.dedup();
        teams.is_empty() || (teams.len() == 1 && self.state.turn.teams_at_start > 1)
    }

    pub(super) fn artificer_index(&self, id: u8) -> Option<usize> {
        self.state.artificers.iter().position(|w| w.id == id)
    }

    fn active_index(&self) -> Option<usize> {
        self.artificer_index(self.state.turn.active_artificer)
    }

    /// A artificer counts for the win check and turn order: standing, its seat still in the match.
    fn in_play(&self, w: &Artificer) -> bool {
        (w.standing() || self.live_down(w))
            && w.seat != NO_SEAT
            && self.state.turn.removed & (1 << (w.seat & 7)) == 0
    }

    /// Quiescence (tech §3.5): no live projectiles, empty effect queue, every living artificer
    /// grounded (or floating in a liquid) and below rest speed. Ambient CA activity does not
    /// count.
    fn quiescent(&self) -> bool {
        self.falling_pieces().next().is_none()
            && !self.state.bodies.iter().any(|b| b.holds_turn())
            && self.state.effects.is_empty()
            && self.state.artificers.iter().filter(|w| w.alive).all(|w| {
                w.grounded && w.vx.abs() < REST_SPEED && w.vy.abs() < REST_SPEED
                    || (!w.grounded
                        && w.vx.abs() < REST_SPEED
                        && w.vy.abs() < REST_SPEED
                        && self.submerged_at_rest(w))
            })
    }

    fn submerged_at_rest(&self, w: &Artificer) -> bool {
        // Sinking slowly through liquid counts as at rest; free fall does not reach here
        // because its speed exceeds REST_SPEED within a tick or two.
        let (px, py) = w.px();
        (py..py + crate::ARTIFICER_H as i32).any(|y| {
            (px..px + crate::ARTIFICER_W as i32).any(|x| {
                let (gw, gh) = (i32::from(self.state.w), i32::from(self.state.h));
                x >= 0
                    && y >= 0
                    && x < gw
                    && y < gh
                    && self
                        .info(self.state.cells[self.idx(x as u16, y as u16)].mat)
                        .phase
                        == crate::Phase::Liquid
            })
        })
    }

    // -------------------------------------------------------------------- transitions

    fn enter(&mut self, phase: TurnPhase, out: &mut Vec<SimEvent>) {
        let decided = self.match_decided();
        let t = &mut self.state.turn;
        if phase == TurnPhase::TurnIntro {
            (t.world, t.world_end) = (0, 0);
        } else if t.phase == TurnPhase::Action && !decided {
            (t.world, t.world_end) = (0, crate::WORLD_TICKS_PER_TURN);
        }
        t.gust = 0;
        t.phase = phase;
        t.ticks_in_phase = 0;
        out.push(SimEvent::PhaseChanged {
            phase,
            turn: t.turn,
            round: t.round,
        });
    }

    /// Entry of `TurnIntro` for `seat`: artificer rotation, wind (first turn of a round), hover
    /// refill, stain decay.
    fn begin_turn(&mut self, seat: u8, out: &mut Vec<SimEvent>) {
        let seat_artificers: Vec<u8> = self
            .state
            .artificers
            .iter()
            .filter(|w| w.seat == seat && w.standing())
            .map(|w| w.id)
            .collect();
        let t = &mut self.state.turn;
        let new_round = t.done & (1 << (seat & 7)) != 0;
        if new_round {
            t.done = 0;
            t.round = t.round.saturating_add(1);
        }
        let first_turn = t.done == 0;
        t.done |= 1 << (seat & 7);
        t.active_seat = seat;
        let slot = usize::from(seat).min(5);
        let n = seat_artificers.len().max(1);
        let start = usize::from(t.rotation[slot]) % n;
        t.cast = false;
        t.swift_used = false;
        if first_turn {
            self.draw_wind(out);
        }
        // The rotation's artificer.
        let t = &mut self.state.turn;
        t.active_artificer = seat_artificers.get(start).copied().unwrap_or(NONE);
        t.rotation[slot] = u8::try_from((start + 1) % n).unwrap_or(0);
        if let Some(i) = self.active_index() {
            let w = &mut self.state.artificers[i];
            w.hover = HOVER_FULL;
        }
        self.enter(TurnPhase::TurnIntro, out);
        let t = &self.state.turn;
        out.push(SimEvent::TurnBegan {
            seat: SeatId(t.active_seat),
            artificer: ArtificerId(t.active_artificer),
        });
    }

    /// Wind shift for a new round (CD §1.3: smooth steps, bounded by the preset).
    pub(super) fn draw_wind(&mut self, out: &mut Vec<SimEvent>) {
        let (step, cap) = match self.state.config.wind {
            WindPreset::Calm => (10, 30),
            WindPreset::Gusty => (25, 100),
            WindPreset::Gale => (40, 100),
        };
        let r = rng(
            self.state.seed,
            u32::from(self.state.turn.round),
            0,
            0,
            STREAM_WIND,
        );
        let delta = (r % (2 * step + 1)) as i32 - step as i32; // |delta| ≤ 40
        let wind = (i32::from(self.state.wind) + delta).clamp(-cap, cap);
        self.state.wind = wind as i8; // within ±100
        out.push(SimEvent::WindChanged {
            wind: self.state.wind,
        });
    }

    /// Ends the turn without a cast, entering `TurnResolve`.
    fn pass(&mut self, out: &mut Vec<SimEvent>) {
        self.enter(TurnPhase::TurnResolve, out);
    }

    fn enter_retreat(&mut self, out: &mut Vec<SimEvent>) {
        if let Some(i) = self.active_index() {
            let w = &mut self.state.artificers[i];
            w.hover = w.hover.saturating_add(RETREAT_HOVER).min(HOVER_FULL);
        }
        self.enter(TurnPhase::Retreat, out);
    }

    /// Whether the world stands: from the start of a turn until its cast or pass, and once its time is up.
    /// Then powders and liquids still fall, but nothing reacts, burns, decays or drifts, and only the player
    /// who moves can be hurt by what they touch.
    pub fn world_stands(&self) -> bool {
        let t = &self.state.turn;
        t.phase != TurnPhase::Sandbox && t.world >= t.world_end
    }

    /// Whether a new [`crate::DAMAGE_TICK`] begins: counted from the cast, so that every turn has the same
    /// number of them, and while the world stands from the start of the phase.
    pub(super) fn damage_tick_begins(&self) -> bool {
        let t = &self.state.turn;
        let n = if t.phase == TurnPhase::Sandbox {
            self.state.tick
        } else if self.stands {
            t.ticks_in_phase
        } else {
            t.world.into()
        };
        n.is_multiple_of(crate::DAMAGE_TICK)
    }

    /// The world's own time in a turn. A shot in flight keeps it running until shortly after it landed, but not
    /// past the end of `Chaos`.
    fn step_world_clock(&mut self) {
        if self.stands {
            return;
        }
        let flying = matches!(self.state.turn.phase, TurnPhase::Retreat | TurnPhase::Chaos)
            && self.state.bodies.iter().any(|b| b.holds_turn());
        let t = &mut self.state.turn;
        t.world = t.world.saturating_add(1);
        if flying {
            t.world_end = t
                .world_end
                .max(t.world.saturating_add(crate::WORLD_AFTER_LANDING));
        }
    }

    fn action_limit(&self) -> Option<u32> {
        let cfg = &self.state.config;
        cfg.phase_ticks.action.or_else(|| {
            (cfg.sudden_death.calamity == Some(Calamity::AlchemicalStorm))
                .then_some(30 * crate::TICKS_PER_SECOND)
        })
    }

    /// Tech §2.6 step 7.
    pub(super) fn step_turn(&mut self, out: &mut Vec<SimEvent>) {
        let pt = self.state.config.phase_ticks;
        if self.state.turn.phase != TurnPhase::Sandbox {
            self.step_world_clock();
        }
        let t = &mut self.state.turn;
        t.ticks_in_phase = t.ticks_in_phase.saturating_add(1);
        let n = t.ticks_in_phase;
        let active_gone = t.removed & (1 << (t.active_seat & 7)) != 0;
        let active_down = self
            .active_index()
            .is_none_or(|i| !self.state.artificers[i].standing());
        match self.state.turn.phase {
            TurnPhase::Sandbox => self.resolve_deaths(out),
            TurnPhase::TurnIntro => {
                if self.match_decided() {
                    if self.state.turn.turn == 0 {
                        // Turn 0 has no prior TurnResolve hash; enter TurnResolve so Lockstep
                        // emits TurnHash { turn: 0, next_seat: None } for the sequencer.
                        self.enter(TurnPhase::TurnResolve, out);
                    } else {
                        // Turn > 0 still holds Turn (t - 1)'s pending hash in Lockstep; roll back
                        // the aborted turn counter and finish directly so that hash settles with
                        // next_seat: None and no dead Action phase begins (Q4-6).
                        self.state.turn.turn = self.state.turn.turn.wrapping_sub(1);
                        self.resolve_deaths(out);
                        self.clear_removed_seats();
                        self.win_check(out);
                    }
                } else if n >= pt.intro {
                    self.enter(TurnPhase::Action, out);
                }
            }
            TurnPhase::Action => {
                if active_gone || active_down || self.match_decided() {
                    self.enter(TurnPhase::TurnResolve, out);
                } else if self.action_limit().is_some_and(|a| n >= a) {
                    self.pass(out);
                }
            }
            TurnPhase::Retreat => {
                if self.match_decided() {
                    self.enter(TurnPhase::TurnResolve, out);
                } else if active_gone || n >= pt.retreat {
                    self.enter(TurnPhase::Chaos, out);
                }
            }
            TurnPhase::Chaos => {
                if (n >= pt.chaos_min && self.quiescent()) || n >= pt.chaos_cap {
                    self.enter(TurnPhase::TurnResolve, out);
                }
            }
            TurnPhase::TurnResolve => {
                if n >= pt.resolve && (self.world_stands() || self.match_decided()) {
                    self.end_turn(out);
                }
            }
        }
    }

    /// Artificers at 0 HP are knocked out (the death spectacle; the tombstone prop is A3).
    pub(super) fn resolve_deaths(&mut self, out: &mut Vec<SimEvent>) {
        for w in &mut self.state.artificers {
            if w.alive && w.hp == 0 {
                w.leave_journey();
                w.alive = false;
                out.push(SimEvent::Knockout {
                    artificer: ArtificerId(w.id),
                    at: w.centre(),
                });
            }
        }
    }

    pub(super) fn clear_removed_seats(&mut self) {
        let removed = self.state.turn.removed;
        for w in &mut self.state.artificers {
            if w.alive && w.seat != NO_SEAT && removed & (1 << (w.seat & 7)) != 0 {
                w.leave_journey();
                w.alive = false;
                w.hp = 0;
            }
        }
    }

    /// Exit of `TurnResolve`: cooldowns, deaths, removed seats, sudden death, win check, next
    /// seat.
    fn end_turn(&mut self, out: &mut Vec<SimEvent>) {
        // The active artificer's cooldowns tick at the end of its own turn, except the spell it
        // just cast (so a 1-turn cooldown skips exactly one turn).
        let (cast, cast_spell) = (self.state.turn.cast, self.state.turn.cast_spell);
        let swift_used = self.state.turn.swift_used;
        if let Some(i) = self.active_index() {
            let w = &mut self.state.artificers[i];
            if w.standing() {
                status::fade(&self.tables, w, out);
            }
            for (k, cd) in w.cooldowns.iter_mut().enumerate() {
                if !(cast && usize::from(cast_spell) == k) {
                    *cd = cd.saturating_sub(1);
                }
            }
            // The only refresh rule. Resolve equal timers left to right.
            if !w.cooldowns.contains(&0)
                && let Some(cd) = w.cooldowns.iter_mut().min_by_key(|cd| **cd)
            {
                *cd = 0;
            }
            if !swift_used {
                w.swift_cd = w.swift_cd.saturating_sub(1);
            }
        }
        self.resolve_deaths(out);
        self.clear_removed_seats();
        if self.state.config.sudden_death.calamity != Some(Calamity::AlchemicalStorm) {
            self.sudden_death(out);
        }
        if self.win_check(out) {
            return;
        }
        let Some(next) = self.next_seat() else {
            self.finish(Outcome::Draw, out);
            return;
        };
        let new_round = self.state.turn.done & (1 << (next & 7)) != 0;
        if new_round && self.state.turn.round >= self.state.config.round_limit {
            self.finish(Outcome::Draw, out);
            return;
        }
        self.state.turn.turn = self.state.turn.turn.wrapping_add(1);
        self.begin_turn(next, out);
        if new_round {
            self.warn_turn_storm(out);
        }
    }

    fn next_seat(&self) -> Option<u8> {
        let seats = self.state.seats.min(6);
        let cur = self.state.turn.active_seat;
        (1..=seats).map(|k| (cur + k) % seats).find(|&s| {
            self.state
                .artificers
                .iter()
                .any(|w| w.seat == s && self.in_play(w))
        })
    }

    /// The last rise covers the whole arena. The height is part of the
    /// snapshot, so a drain, a new wall or a changed material cannot
    /// turn off the heat. Remains true for the terminal frame and replay.
    pub fn full_lava_tide(&self) -> bool {
        self.state.config.mode != MatchMode::Sandbox
            && self.state.config.sudden_death.calamity == Some(Calamity::LavaTide)
            && self.state.turn.sudden_death
            && self.state.turn.tide == self.state.h
    }

    /// How high the Rising Lava Tide stands, in pixels from the bottom of the map. For bots and
    /// displays: nothing in the sim reads it from here.
    pub fn lava_tide_px(&self) -> u16 {
        self.state.turn.tide
    }

    /// Resolve the whole pulse before checking the surviving teams. The
    /// last lives can be lost together, which is the ordinary draw case.
    /// This is ambient heat in addition to physical contact with lava. It is what ends a match without a turn timer,
    /// so it goes on while somebody aims.
    pub(super) fn burn_final_tide(&mut self, out: &mut Vec<SimEvent>) {
        if !self.full_lava_tide()
            || !self.state.tick.is_multiple_of(crate::FINAL_TIDE_PERIOD)
            || (self.state.config.mode != MatchMode::Live && self.match_decided())
        {
            return;
        }
        let removed = self.state.turn.removed;
        for w in &mut self.state.artificers {
            if !w.standing() || w.seat == NO_SEAT || removed & (1 << (w.seat & 7)) != 0 {
                continue;
            }
            // The actual loss is reported even on the last, partial hit.
            // Wet, Cleanse and contact caps cannot reduce this burn.
            let loss = w.max_hp.div_ceil(crate::FINAL_TIDE_PULSES).min(w.hp);
            status::deal(
                w,
                loss,
                crate::DamageKind::Burn,
                crate::DamageCause::Tide,
                None,
                out,
            );
        }
    }

    pub(super) fn win_check(&mut self, out: &mut Vec<SimEvent>) -> bool {
        let mut teams: Vec<u8> = self
            .state
            .artificers
            .iter()
            .filter(|w| self.in_play(w))
            .map(|w| w.team)
            .collect();
        teams.sort_unstable();
        teams.dedup();
        let outcome = match teams.as_slice() {
            [] => Some(Outcome::Draw),
            [team] if self.state.turn.teams_at_start > 1 => Some(Outcome::Win(TeamId(*team))),
            _ => None,
        };
        if let Some(o) = outcome {
            self.finish(o, out);
            return true;
        }
        false
    }

    fn finish(&mut self, outcome: Outcome, out: &mut Vec<SimEvent>) {
        self.state.turn.outcome = Some(outcome);
        out.push(SimEvent::MatchEnded { outcome });
    }

    /// The Rising Lava Tide retains its original end-of-turn trigger.
    fn sudden_death(&mut self, out: &mut Vec<SimEvent>) {
        let sd = self.state.config.sudden_death;
        let round = self.state.turn.round;
        let Some(calamity) = sd.calamity else {
            return;
        };
        if round < sd.start_round {
            return;
        }
        if !self.state.turn.sudden_death {
            self.state.turn.sudden_death = true;
            out.push(SimEvent::SuddenDeath { round });
        }
        if calamity != Calamity::LavaTide {
            return;
        }
        let Some(&CalamityProps::LavaTide {
            rise_px,
            mat,
            warning_rounds,
            ..
        }) = self.tables.calamity(Calamity::LavaTide)
        else {
            return;
        };
        if round < sd.start_round.saturating_add(u16::from(warning_rounds))
            || self.state.turn.tide_round == round
            || self.tables.mat(mat).is_none()
        {
            return;
        }
        self.state.turn.tide_round = round;
        let (w, h) = (self.state.w, self.state.h);
        let from = self.state.turn.tide;
        let to = from.saturating_add(rise_px).min(h);
        self.state.turn.tide = to;
        let key = super::ca::tick_key(self.state.seed, self.state.tick, 0x5449_4445);
        for row in from..to {
            let y = h - 1 - row;
            for x in 0..w {
                let c = self.state.cells[self.idx(x, y)];
                if self.info(c.mat).phase != crate::Phase::Solid {
                    let fresh = self.new_cell(mat, super::ca::cell_rng(key, x, y));
                    self.put(x, y, fresh);
                }
            }
        }
    }

    // -------------------------------------------------------------------- input (step 1)

    /// Applies one interactive tick's input; returns the movement intent for the active artificer.
    pub(super) fn apply_input(&mut self, input: &TickInput, out: &mut Vec<SimEvent>) -> u8 {
        let seat = SeatId(self.state.turn.active_seat);
        let Some(act) = input.act else {
            return input.buttons;
        };
        let reject = |out: &mut Vec<SimEvent>, reason| {
            out.push(SimEvent::InputRejected { seat, reason });
        };
        let phase = self.state.turn.phase;
        match act {
            Act::Sandbox(op) => {
                if phase == TurnPhase::Sandbox {
                    if let Err(r) = self.sandbox_op(op) {
                        reject(out, r);
                    }
                } else {
                    reject(out, RejectReason::NotSandbox);
                }
            }
            Act::EndTurn => match phase {
                TurnPhase::Action => self.pass(out),
                TurnPhase::Retreat => self.enter(TurnPhase::Chaos, out),
                _ => {}
            },
            Act::Swift { power } => match phase {
                TurnPhase::Action | TurnPhase::Sandbox => {
                    if let Err(r) = self.swift(power, input.aim, out) {
                        reject(out, r);
                    }
                }
                _ => reject(out, RejectReason::CannotCast),
            },
            Act::Cast { slot, power } => match phase {
                TurnPhase::Action | TurnPhase::Sandbox => {
                    match self.cast(slot, power, input.aim, out) {
                        Ok(()) if phase == TurnPhase::Action => {
                            self.state.turn.cast = true;
                            self.state.turn.cast_spell = slot;
                            self.enter_retreat(out);
                        }
                        Ok(()) => {}
                        Err(r) => reject(out, r),
                    }
                }
                _ => reject(out, RejectReason::CannotCast),
            },
            Act::CastStroke { slot, stroke } => match phase {
                TurnPhase::Action | TurnPhase::Sandbox => {
                    match self.cast_stroke(slot, stroke, input.aim, out) {
                        Ok(()) if phase == TurnPhase::Action => {
                            self.state.turn.cast = true;
                            self.state.turn.cast_spell = slot;
                            self.enter_retreat(out);
                        }
                        Ok(()) => {}
                        Err(r) => reject(out, r),
                    }
                }
                _ => reject(out, RejectReason::CannotCast),
            },
            // Turn-Based places by fallback; only Live Trial takes a pick (`lives.rs`).
            Act::Respawn { .. } => reject(out, RejectReason::BadRespawn),
        }
        input.buttons
    }

    fn cast(
        &mut self,
        slot: u8,
        power: u8,
        aim: crate::Angle,
        out: &mut Vec<SimEvent>,
    ) -> Result<(), RejectReason> {
        if usize::from(slot) >= crate::SLOTS {
            return Err(RejectReason::BadSpell);
        }
        if !(1..=100).contains(&power) {
            return Err(RejectReason::BadPower);
        }
        let wi = self.active_index().ok_or(RejectReason::CannotCast)?;
        let w = self.state.artificers[wi];
        if !w.standing() {
            return Err(RejectReason::CannotCast);
        }
        let book = if w.seat == NO_SEAT {
            &self.tables.default_spellbook
        } else {
            self.state
                .books
                .get(usize::from(w.seat))
                .ok_or(RejectReason::CannotCast)?
        };
        validate_spellbook(&self.tables, book).map_err(|_| RejectReason::BadSpell)?;
        let (spell, _) = book.slot(slot).ok_or(RejectReason::BadSpell)?;
        let shots = self.root_group(&w, slot).ok_or(RejectReason::BadSpell)?;
        let no_cd = self.state.turn.no_cooldowns;
        let cd = w.cooldowns[usize::from(slot)];
        if cd > 0 && !no_cd {
            return Err(RejectReason::OnCooldown { turns: cd });
        }
        if self.state.bodies.len() >= MAX_BODIES {
            return Err(RejectReason::CannotCast);
        }
        {
            let w = &mut self.state.artificers[wi];
            w.facing_left = crate::trig::cos(aim) < 0;
            if !no_cd {
                w.cooldowns[usize::from(slot)] = spell_cooldown_turns(&self.tables, &spell.0);
            }
        }
        out.push(SimEvent::Cast {
            artificer: ArtificerId(w.id),
            slot,
            aim,
            power,
        });
        let c = w.centre();
        let origin = Origin {
            ray: 0,
            journey: self.begin_journey(wi, slot),
            owner: w.id,
            book: w.seat,
            slot,
            x: c.x,
            y: c.y,
            motion: (w.vx, w.vy),
        };
        let dir = (crate::trig::cos(aim), -crate::trig::sin(aim));
        self.launch_group(origin, 0, &shots, dir, power, out);
        Ok(())
    }

    fn cast_stroke(
        &mut self,
        slot: u8,
        stroke: Stroke,
        aim: crate::Angle,
        out: &mut Vec<SimEvent>,
    ) -> Result<(), RejectReason> {
        if usize::from(slot) >= crate::SLOTS {
            return Err(RejectReason::BadSpell);
        }
        if stroke.n == 0 || usize::from(stroke.n) > STROKE_MAX_PTS {
            return Err(RejectReason::BadTarget);
        }
        let wi = self.active_index().ok_or(RejectReason::CannotCast)?;
        let w = self.state.artificers[wi];
        if !w.standing() {
            return Err(RejectReason::CannotCast);
        }
        let book = if w.seat == NO_SEAT {
            &self.tables.default_spellbook
        } else {
            self.state
                .books
                .get(usize::from(w.seat))
                .ok_or(RejectReason::CannotCast)?
        };
        validate_spellbook(&self.tables, book).map_err(|_| RejectReason::BadSpell)?;
        let (spell, _) = book.slot(slot).ok_or(RejectReason::BadSpell)?;
        let shots = self.root_group(&w, slot).ok_or(RejectReason::BadSpell)?;
        if shots
            .first()
            .is_none_or(|(node, _)| node.kind != DeliveryKind::Paint)
        {
            return Err(RejectReason::BadSpell);
        }
        let no_cd = self.state.turn.no_cooldowns;
        let cd = w.cooldowns[usize::from(slot)];
        if cd > 0 && !no_cd {
            return Err(RejectReason::OnCooldown { turns: cd });
        }
        if self.state.bodies.len() >= MAX_BODIES {
            return Err(RejectReason::CannotCast);
        }
        let c = w.centre();
        let p0x = i32::from(stroke.pts[0].0).clamp(0, i32::from(self.state.w.saturating_sub(1)));
        let facing_left = if p0x != c.x {
            p0x < c.x
        } else {
            crate::trig::cos(aim) < 0
        };
        {
            let w = &mut self.state.artificers[wi];
            w.facing_left = facing_left;
            if !no_cd {
                w.cooldowns[usize::from(slot)] = spell_cooldown_turns(&self.tables, &spell.0);
            }
        }
        out.push(SimEvent::Cast {
            artificer: ArtificerId(w.id),
            slot,
            aim,
            power: 100,
        });
        let origin = Origin {
            ray: 0,
            journey: self.begin_journey(wi, slot),
            owner: w.id,
            book: w.seat,
            slot,
            x: c.x,
            y: c.y,
            motion: (w.vx, w.vy),
        };
        self.launch_stroke_group(origin, &shots, &stroke, aim, out);
        Ok(())
    }

    pub(super) fn sandbox_op(&mut self, op: SandboxOp) -> Result<(), RejectReason> {
        let (w, h) = (self.state.w, self.state.h);
        match op {
            SandboxOp::Paint { x, y, mat, radius } => {
                if x >= w || y >= h || radius > PAINT_MAX_RADIUS || self.tables.mat(mat).is_none() {
                    return Err(RejectReason::BadTarget);
                }
                self.paint_along((x, y), (x, y), mat, radius);
                Ok(())
            }
            SandboxOp::SpawnDummy { x, y } => {
                // Full 8×14 hitbox must fit inside `[0..w, 0..h]` (matches `Sim::restore`).
                let px = i32::from(x) - i32::from(crate::ARTIFICER_W) / 2;
                let py = i32::from(y) - (i32::from(crate::ARTIFICER_H) - 1);
                if px < 0
                    || px + i32::from(crate::ARTIFICER_W) > i32::from(w)
                    || py < 0
                    || py + i32::from(crate::ARTIFICER_H) > i32::from(h)
                    || self.state.artificers.len() >= SANDBOX_MAX_ARTIFICERS
                {
                    return Err(RejectReason::BadTarget);
                }
                if self.is_open_sandbox() {
                    let dummies = self
                        .state
                        .artificers
                        .iter()
                        .filter(|w| w.seat == NO_SEAT)
                        .count();
                    if dummies >= OPEN_SANDBOX_MAX_DUMMIES {
                        return Err(RejectReason::BadTarget);
                    }
                }
                // Allocate the lowest free id in `0..16` and keep `artificers` sorted ascending.
                let Some(id) = (0..SANDBOX_MAX_ARTIFICERS as u8)
                    .find(|&cand| self.state.artificers.iter().all(|w| w.id != cand))
                else {
                    return Err(RejectReason::BadTarget);
                };
                let hp = self.state.config.hp.max(1);
                let pos = self.state.artificers.partition_point(|w| w.id < id);
                self.state
                    .artificers
                    .insert(pos, Artificer::new(id, NO_SEAT, NO_SEAT, (x, y), hp));
                self.reset_live_actor(id);
                if self.state.turn.active_artificer == NONE {
                    self.state.turn.active_artificer = id;
                }
                Ok(())
            }
            SandboxOp::WalkDummies(on) => {
                if self.state.config.mode != MatchMode::Sandbox || self.is_lab() {
                    return Err(RejectReason::NotSandbox);
                }
                self.state.turn.walk_dummies = on;
                Ok(())
            }
            SandboxOp::NoCooldowns(on) => {
                self.state.turn.no_cooldowns = on;
                if on {
                    for w in &mut self.state.artificers {
                        w.cooldowns = [0; crate::SLOTS];
                        w.swift_cd = 0;
                    }
                }
                Ok(())
            }
            SandboxOp::Control { artificer } => match self.artificer_index(artificer.0) {
                Some(i) if self.state.artificers[i].alive => {
                    self.state.turn.active_artificer = artificer.0;
                    Ok(())
                }
                _ => Err(RejectReason::BadTarget),
            },
            SandboxOp::PaintStroke {
                stroke,
                mat,
                radius,
            } => {
                let pts = stroke.pts.get(..usize::from(stroke.n)).unwrap_or(&[]);
                let long: u32 = pts
                    .windows(2)
                    .map(|s| u32::from(s[0].0.abs_diff(s[1].0).max(s[0].1.abs_diff(s[1].1))))
                    .sum();
                if pts.is_empty()
                    || pts.iter().any(|&(x, y)| x >= w || y >= h)
                    || long > PAINT_MAX_LEN
                    || radius > PAINT_MAX_RADIUS
                    || self.tables.mat(mat).is_none()
                {
                    return Err(RejectReason::BadTarget);
                }
                for k in 0..pts.len().saturating_sub(1).max(1) {
                    self.paint_along(pts[k], pts[(k + 1).min(pts.len() - 1)], mat, radius);
                }
                Ok(())
            }
        }
    }

    /// Paints every cell within `radius` of the segment from `a` to `b`; a disc when they are the
    /// same. It walks the segment's longer axis and looks at a band across it, so the work is
    /// bounded by its length times about three radii.
    fn paint_along(&mut self, a: (u16, u16), b: (u16, u16), mat: MatId, radius: u8) {
        let r = i32::from(radius);
        let key = super::ca::tick_key(self.state.seed, self.state.tick, 0x0050_4149_4E54);
        let (a, b) = [a, b].map(|(x, y)| (i32::from(x), i32::from(y))).into();
        // Along the longer axis `u`, across it `v`.
        let steep = (b.1 - a.1).abs() >= (b.0 - a.0).abs();
        let uv = |(x, y): (i32, i32)| if steep { (y, x) } else { (x, y) };
        let ((au, av), (bu, bv)) = (uv(a), uv(b));
        let (du, dv) = (bu - au, bv - av);
        let len2 = i64::from(du * du + dv * dv).max(1);
        let band = r * 3 / 2 + 1;
        for u in au.min(bu) - r..=au.max(bu) + r {
            let near = u.clamp(au.min(bu), au.max(bu));
            let mid = if du == 0 {
                av
            } else {
                av + dv * (near - au) / du
            };
            for v in mid - band..=mid + band {
                // Squared distance to the segment, times its squared length.
                let (pu, pv) = (i64::from(u - au), i64::from(v - av));
                let t = (pu * i64::from(du) + pv * i64::from(dv)).clamp(0, len2);
                let t = if du == 0 { 0 } else { t };
                let (qu, qv) = (pu * len2 - t * i64::from(du), pv * len2 - t * i64::from(dv));
                if qu * qu + qv * qv > i64::from(r * r) * len2 * len2 {
                    continue;
                }
                let (x, y) = if steep { (v, u) } else { (u, v) };
                if !self.on_grid(x, y) {
                    continue;
                }
                let (x, y) = (x as u16, y as u16); // on the grid
                let c = self.state.cells[self.idx(x, y)];
                if self.info(c.mat).hardness == u8::MAX && mat != c.mat {
                    continue;
                }
                let fresh = self.new_cell(mat, super::ca::cell_rng(key, x, y));
                self.put(x, y, fresh);
            }
        }
    }

    /// `Sim::remove_seat` (tech §4.3, `hub-spec.md` §5.3): legal at any tick.
    pub(super) fn remove_seat_now(&mut self, seat: SeatId) {
        if self.is_open_sandbox() {
            self.remove_seat_open_sandbox(seat);
            return;
        }
        if seat.0 >= self.state.seats {
            return;
        }
        self.state.turn.removed |= 1 << (seat.0 & 7);
        for actor in self
            .state
            .artificers
            .iter_mut()
            .filter(|w| w.seat == seat.0)
        {
            actor.leave_journey();
        }
        self.cancel_seat_triggers(seat.0);
    }

    /// First-tick announcement of the opening turn (built at `new`, where no event sink exists).
    pub(super) fn announce(&mut self, out: &mut Vec<SimEvent>) {
        let t = &mut self.state.turn;
        if !core::mem::take(&mut t.announce) {
            return;
        }
        self.warn_turn_storm(out);
        let t = &self.state.turn;
        out.push(SimEvent::WindChanged {
            wind: self.state.wind,
        });
        out.push(SimEvent::PhaseChanged {
            phase: t.phase,
            turn: t.turn,
            round: t.round,
        });
        out.push(SimEvent::TurnBegan {
            seat: SeatId(t.active_seat),
            artificer: ArtificerId(t.active_artificer),
        });
    }

    pub(super) fn ticks_left(&self) -> Option<u32> {
        let pt = self.state.config.phase_ticks;
        let t = &self.state.turn;
        let total = match t.phase {
            TurnPhase::TurnIntro => Some(pt.intro),
            TurnPhase::Action => self.action_limit(),
            TurnPhase::Retreat => Some(pt.retreat),
            TurnPhase::Chaos => Some(pt.chaos_cap),
            TurnPhase::TurnResolve => {
                let world = u32::from(t.world_end - t.world.min(t.world_end));
                Some(pt.resolve.max(t.ticks_in_phase.saturating_add(world)))
            }
            TurnPhase::Sandbox => None,
        };
        total.map(|n| n.saturating_sub(t.ticks_in_phase))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::{
        Act, MatchInit, Needs, Outcome, SeatId, Sim, SimEvent, Tables, TeamId, TickInput, TurnPhase,
    };

    #[test]
    fn forfeit_during_retreat_ends_match_immediately() {
        let tables = Arc::new(Tables::minimal());
        let init = MatchInit::duel(7, &tables);
        for forfeiter in [SeatId(0), SeatId(1)] {
            let mut sim = Sim::new(tables.clone(), &init).expect("valid duel");
            let mut ev = Vec::new();
            for _ in 0..300 {
                if sim.turn().phase == TurnPhase::Action {
                    break;
                }
                sim.tick(TickInput::default(), &mut ev);
            }
            assert_eq!(sim.turn().phase, TurnPhase::Action);

            // Cast slot 0 to enter Retreat (with a long retreat window so waiting would be obvious).
            sim.tick(
                TickInput {
                    aim: 0,
                    act: Some(Act::Cast {
                        slot: 0,
                        power: 100,
                    }),
                    ..TickInput::default()
                },
                &mut ev,
            );
            assert_eq!(sim.turn().phase, TurnPhase::Retreat);
            let ticks_left = sim.turn().ticks_left.unwrap_or(0);
            assert!(
                ticks_left > 10,
                "expected active retreat window, got {ticks_left}"
            );

            ev.clear();
            sim.remove_seat(forfeiter);
            assert_eq!(sim.needs(), Needs::Nothing);

            // Next tick jumps straight to TurnResolve (skipping Retreat and Chaos).
            sim.tick(TickInput::default(), &mut ev);
            assert_eq!(sim.turn().phase, TurnPhase::TurnResolve);
            let phases: Vec<TurnPhase> = ev
                .iter()
                .filter_map(|e| match e {
                    SimEvent::PhaseChanged { phase, .. } => Some(*phase),
                    _ => None,
                })
                .collect();
            assert_eq!(phases, [TurnPhase::TurnResolve]);

            let winner = if forfeiter == SeatId(0) {
                TeamId(1)
            } else {
                TeamId(0)
            };
            let mut ended = false;
            for _ in 0..200 {
                ev.clear();
                sim.tick(TickInput::default(), &mut ev);
                if ev.contains(&SimEvent::MatchEnded {
                    outcome: Outcome::Win(winner),
                }) {
                    ended = true;
                    break;
                }
            }
            assert!(
                ended,
                "forfeiting seat {forfeiter:?} during Retreat should end match immediately for {winner:?}"
            );
            assert_eq!(sim.needs(), Needs::Finished(Outcome::Win(winner)));
        }
    }
}
