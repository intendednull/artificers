//! The turn and retreat-window state machine (tech §3.5, CD §1.3): `TurnIntro → Action →
//! Retreat → Chaos → TurnResolve`, quiescence, the win check, the sudden-death trigger, and the
//! interactive input of tech §2.6 step 1. `Sandbox` mode replaces the machine with one
//! always-interactive phase.

use serde::{Deserialize, Serialize};

use super::Sim;
use super::actors::{HOVER_FULL, MAX_BODIES, NO_SEAT, REST_SPEED, Wizard};
use super::spell::Origin;
use super::status;
use crate::rng::rng;
use crate::spellbook::{validate_spellbook, wand_cooldown};
use crate::tables::{CalamityProps, StatusKind};
use crate::{
    Act, Calamity, DamageCause, DamageKind, MatchMode, Needs, Outcome, RejectReason, SandboxOp,
    SeatId, SimEvent, TeamId, TickInput, TurnPhase, WindPreset, WizardId,
};

/// Start-of-turn mana (CD §1.3).
const MANA_REGEN: u8 = 25;
/// Consolation mana for a turn that ends without a cast (CD §1.3).
const MANA_CONSOLATION: u8 = 10;
const MANA_MAX: u8 = 100;
/// Emergency hover burst on entering `Retreat` (CD §1.3: +30 units).
const RETREAT_HOVER: u16 = 3_000;
/// Overcast: how far short of mana a cast may be (CD §3.2).
const OVERCAST_MAX_SHORT: u16 = 20;
const OVERCAST_DAMAGE: u16 = 10;
/// ±15° (CD §3.2) in binary angle units.
const OVERCAST_WOBBLE: u32 = 2_731;
/// Wizards a sandbox may hold, dummies included.
const SANDBOX_MAX_WIZARDS: usize = 16;
const PAINT_MAX_RADIUS: u8 = 16;
/// rng streams.
const STREAM_WIND: u8 = 0x57;
const STREAM_WOBBLE: u8 = 0x4F;
/// No active wizard.
pub(super) const NONE: u8 = u8::MAX;

/// Turn machine state (hashed, snapshotted).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct TurnState {
    pub phase: TurnPhase,
    pub ticks_in_phase: u32,
    pub turn: u32,
    pub round: u16,
    pub active_seat: u8,
    pub active_wizard: u8,
    /// Per seat, the next wizard index (within the seat's wizards) to act.
    pub rotation: [u8; 6],
    /// Seats taken out by `remove_seat` (bit per seat).
    pub removed: u8,
    /// Seats that have had their turn this round.
    pub done: u8,
    pub cast: bool,
    /// Index of the wand cast this turn (exempt from this turn's cooldown tick).
    pub cast_wand: u8,
    pub swift_used: bool,
    pub infinite_mana: bool,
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
}

impl TurnState {
    pub(super) fn sandbox() -> TurnState {
        TurnState {
            phase: TurnPhase::Sandbox,
            ticks_in_phase: 0,
            turn: 0,
            round: 1,
            active_seat: 0,
            active_wizard: NONE,
            rotation: [0; 6],
            removed: 0,
            done: 0,
            cast: false,
            cast_wand: 0,
            swift_used: false,
            infinite_mana: false,
            sudden_death: false,
            tide: 0,
            tide_round: 0,
            teams_at_start: 0,
            outcome: None,
            announce: false,
        }
    }
}

impl Sim {
    // -------------------------------------------------------------------- setup

    /// Turn 0: the first seat from `first_seat(seed, seats)`; its intro runs at `new`.
    pub(super) fn start_turns(&mut self) {
        let mut teams: Vec<u8> = self.state.wizards.iter().map(|w| w.team).collect();
        teams.sort_unstable();
        teams.dedup();
        let mut t = TurnState::sandbox();
        t.teams_at_start = u8::try_from(teams.len()).unwrap_or(u8::MAX);
        if self.state.config.mode == MatchMode::Sandbox {
            t.active_wizard = self.state.wizards.first().map_or(NONE, |w| w.id);
            self.state.turn = t;
            return;
        }
        let first = crate::first_seat(self.state.seed, self.state.seats);
        t.active_seat = first.0;
        self.state.turn = t;
        // Nobody carries a status at match start, so the first turn always begins.
        let _ = self.begin_turn(first.0, &mut Vec::new());
        self.state.turn.announce = true;
    }

    // -------------------------------------------------------------------- queries

    pub(super) fn needs_now(&self) -> Needs {
        let t = &self.state.turn;
        if let Some(o) = t.outcome {
            return Needs::Finished(o);
        }
        match t.phase {
            TurnPhase::Sandbox => Needs::Input(SeatId(0)),
            TurnPhase::Action if self.removal_decides() => Needs::Nothing,
            TurnPhase::Action | TurnPhase::Retreat if t.removed & (1 << t.active_seat) == 0 => {
                Needs::Input(SeatId(t.active_seat))
            }
            _ => Needs::Nothing,
        }
    }

    /// A seat was removed and at most one team is left in play: the match is decided, so an
    /// `Action` phase ends at once instead of waiting for the active seat (Fable, tech §4.3).
    fn removal_decides(&self) -> bool {
        if self.state.turn.removed == 0 {
            return false;
        }
        let mut teams: Vec<u8> = self
            .state
            .wizards
            .iter()
            .filter(|w| self.in_play(w))
            .map(|w| w.team)
            .collect();
        teams.sort_unstable();
        teams.dedup();
        teams.is_empty() || (teams.len() == 1 && self.state.turn.teams_at_start > 1)
    }

    pub(super) fn wizard_index(&self, id: u8) -> Option<usize> {
        self.state.wizards.iter().position(|w| w.id == id)
    }

    fn active_index(&self) -> Option<usize> {
        self.wizard_index(self.state.turn.active_wizard)
    }

    /// A wizard counts for the win check and turn order: standing, its seat still in the match.
    fn in_play(&self, w: &Wizard) -> bool {
        w.standing() && w.seat != NO_SEAT && self.state.turn.removed & (1 << (w.seat & 7)) == 0
    }

    /// Quiescence (tech §3.5): no live projectiles, empty effect queue, every living wizard
    /// grounded (or floating in a liquid) and below rest speed. Ambient CA activity does not
    /// count.
    fn quiescent(&self) -> bool {
        !self.state.bodies.iter().any(|b| b.live())
            && self.state.effects.is_empty()
            && self.state.wizards.iter().filter(|w| w.alive).all(|w| {
                w.grounded && w.vx.abs() < REST_SPEED && w.vy.abs() < REST_SPEED
                    || (!w.grounded
                        && w.vx.abs() < REST_SPEED
                        && w.vy.abs() < REST_SPEED
                        && self.submerged_at_rest(w))
            })
    }

    fn submerged_at_rest(&self, w: &Wizard) -> bool {
        // Sinking slowly through liquid counts as at rest; free fall does not reach here
        // because its speed exceeds REST_SPEED within a tick or two.
        let (px, py) = w.px();
        (py..py + crate::WIZARD_H as i32).any(|y| {
            (px..px + crate::WIZARD_W as i32).any(|x| {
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
        let t = &mut self.state.turn;
        t.phase = phase;
        t.ticks_in_phase = 0;
        out.push(SimEvent::PhaseChanged {
            phase,
            turn: t.turn,
            round: t.round,
        });
    }

    /// Entry of `TurnIntro` for `seat`: wizard rotation, wind (first turn of a round), mana,
    /// cooldowns, hover refill, stain decay.
    ///
    /// When the wizard's own turn-start status damage knocks it out (QA2 N2), the KO is resolved
    /// here and the seat's next living wizard takes the turn instead (P3c), with its own
    /// turn-start damage. Returns `false` when every wizard on the seat was knocked out: the
    /// turn is never handed over (no `TurnIntro`, no `TurnBegan`); the caller runs the win check
    /// and moves on to the next seat.
    fn begin_turn(&mut self, seat: u8, out: &mut Vec<SimEvent>) -> bool {
        let seat_wizards: Vec<u8> = self
            .state
            .wizards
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
        let n = seat_wizards.len().max(1);
        let start = usize::from(t.rotation[slot]) % n;
        t.cast = false;
        t.swift_used = false;
        for w in &mut self.state.wizards {
            w.capped_contact = 0;
        }
        if first_turn {
            self.draw_wind(out);
        }
        let infinite = self.state.turn.infinite_mana;
        let tables = self.tables.clone();
        // The rotation's wizard, or (P3c) the seat's next one when turn-start status damage
        // knocks it out; the seat is skipped only when none of its wizards survive.
        for k in 0..n {
            let pick = (start + k) % n;
            let t = &mut self.state.turn;
            t.active_wizard = seat_wizards.get(pick).copied().unwrap_or(NONE);
            t.rotation[slot] = u8::try_from((pick + 1) % n).unwrap_or(0);
            if let Some(i) = self.active_index() {
                let w = &mut self.state.wizards[i];
                w.mana = if infinite {
                    MANA_MAX
                } else {
                    w.mana.saturating_add(MANA_REGEN).min(MANA_MAX)
                };
                w.hover = HOVER_FULL;
                status::turn_start(&tables, w, out);
                if !w.standing() {
                    self.resolve_deaths(out);
                    continue;
                }
            }
            self.enter(TurnPhase::TurnIntro, out);
            let t = &self.state.turn;
            out.push(SimEvent::TurnBegan {
                seat: SeatId(t.active_seat),
                wizard: WizardId(t.active_wizard),
            });
            return true;
        }
        false
    }

    /// Wind shift for a new round (CD §1.3: smooth steps, bounded by the preset).
    fn draw_wind(&mut self, out: &mut Vec<SimEvent>) {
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

    /// Ends the turn without a cast: consolation mana, then `TurnResolve`.
    fn pass(&mut self, out: &mut Vec<SimEvent>) {
        if let Some(i) = self.active_index() {
            let w = &mut self.state.wizards[i];
            w.mana = w.mana.saturating_add(MANA_CONSOLATION).min(MANA_MAX);
        }
        self.enter(TurnPhase::TurnResolve, out);
    }

    fn enter_retreat(&mut self, out: &mut Vec<SimEvent>) {
        if let Some(i) = self.active_index() {
            let w = &mut self.state.wizards[i];
            w.hover = w.hover.saturating_add(RETREAT_HOVER).min(HOVER_FULL);
        }
        self.enter(TurnPhase::Retreat, out);
    }

    /// Tech §2.6 step 7.
    pub(super) fn step_turn(&mut self, out: &mut Vec<SimEvent>) {
        let pt = self.state.config.phase_ticks;
        let t = &mut self.state.turn;
        t.ticks_in_phase = t.ticks_in_phase.saturating_add(1);
        let n = t.ticks_in_phase;
        let active_gone = t.removed & (1 << (t.active_seat & 7)) != 0;
        let active_down = self
            .active_index()
            .is_none_or(|i| !self.state.wizards[i].standing());
        match self.state.turn.phase {
            TurnPhase::Sandbox => self.resolve_deaths(out),
            TurnPhase::TurnIntro => {
                if n >= pt.intro {
                    self.enter(TurnPhase::Action, out);
                }
            }
            TurnPhase::Action => {
                if active_gone || active_down || self.removal_decides() {
                    self.enter(TurnPhase::TurnResolve, out);
                } else if pt.action.is_some_and(|a| n >= a) {
                    self.pass(out);
                }
            }
            TurnPhase::Retreat => {
                if active_gone || n >= pt.retreat {
                    self.enter(TurnPhase::Chaos, out);
                }
            }
            TurnPhase::Chaos => {
                if (n >= pt.chaos_min && self.quiescent()) || n >= pt.chaos_cap {
                    self.enter(TurnPhase::TurnResolve, out);
                }
            }
            TurnPhase::TurnResolve => {
                if n >= pt.resolve {
                    self.end_turn(out);
                }
            }
        }
    }

    /// Wizards at 0 HP are knocked out (the death spectacle; the tombstone prop is A3).
    fn resolve_deaths(&mut self, out: &mut Vec<SimEvent>) {
        for w in &mut self.state.wizards {
            if w.alive && w.hp == 0 {
                w.alive = false;
                out.push(SimEvent::Knockout {
                    wizard: WizardId(w.id),
                    at: w.centre(),
                });
            }
        }
    }

    /// Exit of `TurnResolve`: cooldowns, deaths, removed seats, sudden death, win check, next
    /// seat.
    fn end_turn(&mut self, out: &mut Vec<SimEvent>) {
        // The active wizard's cooldowns tick at the end of its own turn, except the wand it
        // just cast (so a 1-turn cooldown skips exactly one turn).
        let (cast, cast_wand) = (self.state.turn.cast, self.state.turn.cast_wand);
        let swift_used = self.state.turn.swift_used;
        if let Some(i) = self.active_index() {
            let w = &mut self.state.wizards[i];
            for (k, cd) in w.cooldowns.iter_mut().enumerate() {
                if !(cast && usize::from(cast_wand) == k) {
                    *cd = cd.saturating_sub(1);
                }
            }
            if !swift_used {
                w.swift_cd = w.swift_cd.saturating_sub(1);
            }
        }
        self.resolve_deaths(out);
        let removed = self.state.turn.removed;
        for w in &mut self.state.wizards {
            if w.alive && w.seat != NO_SEAT && removed & (1 << (w.seat & 7)) != 0 {
                w.alive = false;
                w.hp = 0;
            }
        }
        self.sudden_death(out);
        // Each skipped turn knocked a wizard out, so this ends within one pass per wizard.
        for _ in 0..=self.state.wizards.len() {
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
            if self.begin_turn(next, out) {
                return;
            }
            // Skipped: the turn never began, so it does not count.
            self.state.turn.turn = self.state.turn.turn.wrapping_sub(1);
        }
        // Unreachable: every wizard was knocked out, and the win check above saw it.
        self.finish(Outcome::Draw, out);
    }

    fn next_seat(&self) -> Option<u8> {
        let seats = self.state.seats.min(6);
        let cur = self.state.turn.active_seat;
        (1..=seats).map(|k| (cur + k) % seats).find(|&s| {
            self.state
                .wizards
                .iter()
                .any(|w| w.seat == s && self.in_play(w))
        })
    }

    fn win_check(&mut self, out: &mut Vec<SimEvent>) -> bool {
        let mut teams: Vec<u8> = self
            .state
            .wizards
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

    /// The sudden-death trigger and the Rising Lava Tide (CD §1.4). Other calamities are A3.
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

    /// Applies one interactive tick's input; returns the movement intent for the active wizard.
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
            Act::Cast {
                wand,
                power,
                overcast,
            } => match phase {
                TurnPhase::Action | TurnPhase::Sandbox => {
                    match self.cast(wand, power, overcast, input.aim, out) {
                        Ok(()) if phase == TurnPhase::Action => {
                            self.state.turn.cast = true;
                            self.state.turn.cast_wand = wand;
                            self.enter_retreat(out);
                        }
                        Ok(()) => {}
                        Err(r) => reject(out, r),
                    }
                }
                _ => reject(out, RejectReason::CannotCast),
            },
        }
        input.buttons
    }

    fn cast(
        &mut self,
        wand: u8,
        power: u8,
        overcast: bool,
        aim: crate::Angle,
        out: &mut Vec<SimEvent>,
    ) -> Result<(), RejectReason> {
        if wand > 3 {
            return Err(RejectReason::BadWand);
        }
        if !(1..=100).contains(&power) {
            return Err(RejectReason::BadPower);
        }
        let wi = self.active_index().ok_or(RejectReason::CannotCast)?;
        let w = self.state.wizards[wi];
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
        let costs = validate_spellbook(&self.tables, book).map_err(|_| RejectReason::BadWand)?;
        let cost = costs[usize::from(wand)];
        let node = self.root_node(&w, wand).ok_or(RejectReason::BadWand)?;
        let infinite = self.state.turn.infinite_mana;
        let cd = w.cooldowns[usize::from(wand)];
        if cd > 0 && !infinite {
            return Err(RejectReason::OnCooldown { turns: cd });
        }
        let short = cost.mana.saturating_sub(u16::from(w.mana));
        let backfire = !infinite && short > 0;
        if backfire && (!overcast || short > OVERCAST_MAX_SHORT) {
            return Err(RejectReason::NotEnoughMana {
                short_by: u8::try_from(short).unwrap_or(u8::MAX),
            });
        }
        if self.state.bodies.len() >= MAX_BODIES {
            return Err(RejectReason::CannotCast);
        }
        let mut aim = aim;
        {
            let w = &mut self.state.wizards[wi];
            w.facing_left = crate::trig::cos(aim) < 0;
            if !infinite {
                w.mana = u8::try_from(u16::from(w.mana).saturating_sub(cost.mana)).unwrap_or(0);
                w.cooldowns[usize::from(wand)] = wand_cooldown(cost.pts);
            }
            if backfire {
                w.mana = 0;
                let by = super::actors::seat(w.seat);
                status::hurt(
                    &self.tables,
                    w,
                    OVERCAST_DAMAGE,
                    DamageKind::Backfire,
                    DamageCause::Backfire,
                    by,
                    out,
                );
                w.stains[StatusKind::Burning as usize] = 100;
                let r = rng(self.state.seed, self.state.tick, 0, 0, STREAM_WOBBLE);
                let off = (r % (2 * OVERCAST_WOBBLE + 1)) as i32 - OVERCAST_WOBBLE as i32;
                aim = aim.wrapping_add(off as u16); // wrapping angle arithmetic
            }
        }
        out.push(SimEvent::Cast {
            wizard: WizardId(w.id),
            wand,
            aim,
            power,
            overcast: backfire,
        });
        let c = w.centre();
        let origin = Origin {
            owner: w.id,
            book: w.seat,
            wand,
            x: c.x,
            y: c.y,
        };
        let dir = (crate::trig::cos(aim), -crate::trig::sin(aim));
        self.launch(origin, 0, &node, dir, power, out);
        Ok(())
    }

    fn sandbox_op(&mut self, op: SandboxOp) -> Result<(), RejectReason> {
        let (w, h) = (self.state.w, self.state.h);
        match op {
            SandboxOp::Paint { x, y, mat, radius } => {
                if x >= w || y >= h || radius > PAINT_MAX_RADIUS || self.tables.mat(mat).is_none() {
                    return Err(RejectReason::BadTarget);
                }
                let r = i32::from(radius);
                let key = super::ca::tick_key(self.state.seed, self.state.tick, 0x0050_4149_4E54);
                for dy in -r..=r {
                    for dx in -r..=r {
                        let (xx, yy) = (i32::from(x) + dx, i32::from(y) + dy);
                        if dx * dx + dy * dy > r * r
                            || xx < 0
                            || yy < 0
                            || xx >= i32::from(w)
                            || yy >= i32::from(h)
                        {
                            continue;
                        }
                        let (xx, yy) = (xx as u16, yy as u16); // on the grid
                        let c = self.state.cells[self.idx(xx, yy)];
                        if self.info(c.mat).hardness == u8::MAX && mat != c.mat {
                            continue;
                        }
                        let fresh = self.new_cell(mat, super::ca::cell_rng(key, xx, yy));
                        self.put(xx, yy, fresh);
                    }
                }
                Ok(())
            }
            SandboxOp::SpawnDummy { x, y } => {
                if x >= w || y >= h || self.state.wizards.len() >= SANDBOX_MAX_WIZARDS {
                    return Err(RejectReason::BadTarget);
                }
                let id = self
                    .state
                    .wizards
                    .iter()
                    .map(|w| w.id)
                    .max()
                    .map_or(0, |m| m.saturating_add(1));
                let hp = self.state.config.hp;
                self.state
                    .wizards
                    .push(Wizard::new(id, NO_SEAT, NO_SEAT, (x, y), hp));
                if self.state.turn.active_wizard == NONE {
                    self.state.turn.active_wizard = id;
                }
                Ok(())
            }
            SandboxOp::InfiniteMana(on) => {
                self.state.turn.infinite_mana = on;
                Ok(())
            }
            SandboxOp::Control { wizard } => match self.wizard_index(wizard.0) {
                Some(i) if self.state.wizards[i].alive => {
                    self.state.turn.active_wizard = wizard.0;
                    Ok(())
                }
                _ => Err(RejectReason::BadTarget),
            },
        }
    }

    /// `Sim::remove_seat` (tech §4.3): legal at any tick.
    pub(super) fn remove_seat_now(&mut self, seat: SeatId) {
        if seat.0 >= self.state.seats {
            return;
        }
        self.state.turn.removed |= 1 << (seat.0 & 7);
    }

    /// First-tick announcement of the opening turn (built at `new`, where no event sink exists).
    pub(super) fn announce(&mut self, out: &mut Vec<SimEvent>) {
        let t = &mut self.state.turn;
        if !core::mem::take(&mut t.announce) {
            return;
        }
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
            wizard: WizardId(t.active_wizard),
        });
    }

    pub(super) fn ticks_left(&self) -> Option<u32> {
        let pt = self.state.config.phase_ticks;
        let t = &self.state.turn;
        let total = match t.phase {
            TurnPhase::TurnIntro => Some(pt.intro),
            TurnPhase::Action => pt.action,
            TurnPhase::Retreat => Some(pt.retreat),
            TurnPhase::Chaos => Some(pt.chaos_cap),
            TurnPhase::TurnResolve => Some(pt.resolve),
            TurnPhase::Sandbox => None,
        };
        total.map(|n| n.saturating_sub(t.ticks_in_phase))
    }
}
