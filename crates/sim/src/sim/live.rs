//! Real-time multi-seat simulation (`Live-1`, `live-and-wego-spec.md` §1, §2.2, §2.3) and open
//! Sandbox dynamic seats / instant respawn (`Lab-1`, `hub-spec.md` §5.1–§5.4).
//!
//! Turn-Based `Sim::tick` never touches this module (`State::live == None`), keeping Turn-Based
//! bit-for-bit identical across `SIM_VERSION` bumps.

use serde::{Deserialize, Serialize};

use super::Sim;
use super::actors::{Artificer, HOVER_FULL, MAX_BODIES, NO_SEAT};
use super::spell::Origin;
use super::status;
use super::turn::{NONE, OPEN_SANDBOX_MAX_DUMMIES, SANDBOX_MAX_ARTIFICERS};
use super::{MAX_H, MAX_SEATS, MAX_W};
use crate::spellbook::validate_spellbook;
use crate::tables::{CalamityProps, DeliveryKind, StatusKind, UtilityKind, UtilityProps};
use crate::trig::{cos, sin};
use crate::{
    ARTIFICER_H, ARTIFICER_W, Act, Angle, ArtificerId, Calamity, MatchMode, Needs, RejectReason,
    SLOTS, STATUS_KINDS, STROKE_MAX_PTS, SandboxOp, SeatId, SeatStart, SimEvent, Stroke, TickInput,
    TurnPhase,
};

// ------------------------------------------------------------------------ constants (§2.2, §2.3)

/// Maximum awake cells scanned per tick in Live Trial / open Sandbox (`live-and-wego-spec.md` §2.3).
/// Calibrated from S/M/L native + `wasm32-wasip1` continuous-casting benchmarks.
pub const LIVE_CELL_BUDGET: u32 = 24_576;

/// Seat input application order rotates every 60 ticks (`live-and-wego-spec.md` §1).
pub(super) const ROTATION_PERIOD_TICKS: u32 = 60;
/// Global cast recovery in ticks after any primary cast (`live-and-wego-spec.md` §2.2).
pub(super) const GLOBAL_RECOVERY_TICKS: u16 = 36;
/// Opening cooldown in Live Trial for archived Ultimate recipes.
pub(super) const ULT_OPENING_CD_TICKS: u16 = 900;
/// Swift utility tick cooldowns for turn-CD 1 / 2 (`live-and-wego-spec.md` §2.2).
pub(super) const SWIFT_CD_TICKS: [u16; 2] = [300, 480];
/// Maximum tick cooldown any slot can hold (for restore validation): the curve's cap.
pub(super) const MAX_SLOT_CD_TICKS: u16 = crate::COOLDOWN_CAP_TICKS;
/// Maximum tick cooldown Swift can hold.
pub(super) const MAX_SWIFT_CD_TICKS: u16 = 480;
/// Hover recharge delay after releasing hover (`live-and-wego-spec.md` §2.2).
pub(super) const HOVER_DELAY_TICKS: u16 = 24;
/// Hover recharge rate grounded (65 units/s = 6 500 hundredths per 60 ticks).
const HOVER_RECHARGE_GROUNDED: u32 = 6_500;
/// Hover recharge rate airborne (20 units/s = 2 000 hundredths per 60 ticks).
const HOVER_RECHARGE_AIRBORNE: u32 = 2_000;
/// Status DoT & contact-cap window period (`live-and-wego-spec.md` §2.2).
pub(super) const STATUS_PERIOD_TICKS: u16 = 120;
/// Sudden death tide cadence and pre-rise warning (`live-and-wego-spec.md` §2.2).
pub(super) const SD_STEP_TICKS: u32 = 180;
pub(super) const SD_WARNING_TICKS: u16 = 30;
/// Minimum per-seat body share in Live / open Sandbox (`live-and-wego-spec.md` §2.3).
const MIN_SEAT_BODIES: usize = 16;
/// Maximum live-actor table slots (matches `SANDBOX_MAX_ARTIFICERS`).
pub(super) const MAX_LIVE_ACTORS: usize = SANDBOX_MAX_ARTIFICERS;
/// Maximum spawn invulnerability ticks (`live-and-wego-spec.md` §2.2).
pub(super) const MAX_INVULN_TICKS: u16 = 120;

const W_PX: i32 = ARTIFICER_W as i32;
const H_PX: i32 = ARTIFICER_H as i32;

// ------------------------------------------------------------------------ state

/// Distinguishes competitive Live Trial from drop-in open Sandbox (`Lab-1`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) enum LiveKind {
    LiveTrial,
    OpenSandbox,
}

/// Per-artificer real-time timers (indexed by `Artificer::id` in `0..16`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) struct LiveActor {
    pub global_recovery: u16,
    pub slot_cd_ticks: [u16; SLOTS],
    pub swift_cd_ticks: u16,
    /// Consecutive ticks off hover; recharges once `> HOVER_DELAY_TICKS`.
    pub hover_off_ticks: u16,
    /// Exact integer remainder (`0..60`) for hover recharge.
    pub hover_rem: u16,
    /// Remaining spawn invulnerability ticks (ends early on any cast).
    pub invuln: u16,
    /// Live Trial lives left, counting the current one (`lives.rs`); 0 outside Live Trial.
    pub lives: u8,
    /// Live Trial ticks until a down Artificer is placed again; 0 when not down.
    pub down: u16,
}

/// Real-time match / open-session state (hashed & snapshotted only when `Some`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct LiveState {
    pub kind: LiveKind,
    /// Only the walkable home room. Never inferred from a map's title or size.
    pub lab_walk: bool,
    /// Bitmask of currently occupied seats (`0..MAX_SEATS`).
    pub occupied_seats: u8,
    /// Per-seat NoCooldowns toggle (open Sandbox only; always false in Live Trial).
    pub seat_no_cooldowns: [bool; MAX_SEATS],
    /// Deterministic rotating chunk cursor for `ca_step_budgeted`.
    pub ca_cursor: u16,
    /// Per-tick awake cell budget (defaults to [`LIVE_CELL_BUDGET`]).
    pub ca_budget: u32,
    /// Ticks since the last 120-tick status DoT / contact-cap reset (`0..120`).
    pub status_ticks: u16,
    /// Number of sudden-death tide steps warned so far.
    pub sd_step: u16,
    /// Warning countdown before the next tide rise (`0..=30`).
    pub sd_warning_ticks: u16,
    /// Next tick at which a sudden-death warning starts.
    pub sd_next_tick: u32,
    /// Per-artificer timers indexed by `Artificer::id`.
    pub actors: [LiveActor; MAX_LIVE_ACTORS],
}

// ------------------------------------------------------------------------ helpers

/// The exact recast delay of a spell in Live Trial, in ticks: the shared cooldown curve on its
/// full shown price (`sim::cooldown`). Instant casts and painted strokes both use it, and the
/// HUD previews it before the first tick elapses.
pub fn live_spell_cd_ticks(tables: &crate::Tables, rail: &[crate::ModuleRef]) -> u16 {
    crate::spell_cooldown_ticks(tables, rail)
}

/// Preview the Swift delay in ticks from its utility definition.
pub const fn live_swift_cd(turn_cd: u8) -> u16 {
    match turn_cd {
        0 => 0,
        1 => SWIFT_CD_TICKS[0],
        _ => SWIFT_CD_TICKS[1],
    }
}

/// Sudden death `(start_ticks, rise_px)` for map width S / M / L (`live-and-wego-spec.md` §2.2).
pub(super) const fn live_sd_params(w: u16) -> (u32, u16) {
    if w <= 640 {
        (90 * 60, 8)
    } else if w <= 896 {
        (120 * 60, 12)
    } else {
        (150 * 60, 16)
    }
}

/// Maps exact tick cooldown to `Artificer::cooldowns` display byte (`0..=MAX_COOLDOWN`, INV-5).
#[inline]
fn cd_display(ticks: u16) -> u8 {
    if ticks == 0 {
        0
    } else {
        ticks.div_ceil(300).min(u16::from(crate::MAX_COOLDOWN)) as u8
    }
}

impl Sim {
    /// Whether this sim runs the multi-seat real-time engine (Live Trial or open Sandbox).
    pub fn is_live(&self) -> bool {
        self.state.live.is_some()
    }

    /// Whether this sim is an open Sandbox session (`Lab-1`).
    pub fn is_open_sandbox(&self) -> bool {
        self.state
            .live
            .as_ref()
            .is_some_and(|l| l.kind == LiveKind::OpenSandbox)
    }

    /// The home room has faster traversal than an ordinary Practice room.
    pub fn is_lab(&self) -> bool {
        self.state.live.as_ref().is_some_and(|live| live.lab_walk)
    }

    /// Current per-tick awake cell budget (Live / open Sandbox), or `u32::MAX` in Turn-Based.
    pub fn live_cell_budget(&self) -> u32 {
        self.state.live.as_ref().map_or(u32::MAX, |l| l.ca_budget)
    }

    /// Overrides the per-tick awake cell budget for Live / open Sandbox (clamped to `1024..=w*h`).
    ///
    /// **Determinism warning:** This is match/room-wide deterministic configuration and must be
    /// identical on every peer — **never** expose it as a per-client setting, or clients will
    /// desync. Has no effect in Turn-Based mode.
    pub fn set_live_cell_budget(&mut self, budget: u32) {
        let max_cells = u32::from(MAX_W) * u32::from(MAX_H);
        if let Some(live) = &mut self.state.live {
            live.ca_budget = budget.clamp(1024, max_cells);
        }
    }

    /// Resets per-actor live timers when an id slot is freshly allocated (e.g. `SpawnDummy`).
    pub(super) fn reset_live_actor(&mut self, id: u8) {
        if let Some(live) = &mut self.state.live
            && usize::from(id) < MAX_LIVE_ACTORS
        {
            live.actors[usize::from(id)] = LiveActor::default();
        }
    }

    /// Exact live cooldown timers `(slot_cd_ticks, swift_cd_ticks, global_recovery)` for
    /// `artificer`, or `None` outside Live / open Sandbox.
    pub fn live_cooldowns(&self, artificer: ArtificerId) -> Option<([u16; SLOTS], u16, u16)> {
        let live = self.state.live.as_ref()?;
        let _ = self.artificer_index(artificer.0)?;
        let a = live.actors.get(usize::from(artificer.0))?;
        Some((a.slot_cd_ticks, a.swift_cd_ticks, a.global_recovery))
    }

    /// Number of currently active (non-removed, occupied) seats.
    pub(super) fn active_seat_count(&self) -> usize {
        if let Some(live) = &self.state.live {
            let active_mask = live.occupied_seats & !self.state.turn.removed;
            (active_mask.count_ones() as usize).max(1)
        } else {
            usize::from(self.state.seats).max(1)
        }
    }

    /// Maximum live bodies one seat may own simultaneously (`live-and-wego-spec.md` §2.3).
    pub fn seat_body_cap(&self) -> usize {
        if self.state.live.is_none() {
            return MAX_BODIES;
        }
        (MAX_BODIES / self.active_seat_count()).max(MIN_SEAT_BODIES)
    }

    /// Current number of live bodies owned by `seat`.
    pub fn seat_live_bodies(&self, seat: u8) -> usize {
        self.state.bodies.iter().filter(|b| b.book == seat).count()
    }

    // ---------------------------------------------------------------- setup

    pub(super) fn start_live(&mut self, kind: LiveKind) {
        let mut occupied = 0u8;
        for w in &self.state.artificers {
            if w.seat != NO_SEAT && usize::from(w.seat) < MAX_SEATS {
                occupied |= 1u8 << w.seat;
            }
        }
        if occupied == 0 && self.state.seats > 0 {
            for s in 0..self.state.seats.min(MAX_SEATS as u8) {
                occupied |= 1u8 << s;
            }
        }
        let (sd_start, _) = live_sd_params(self.state.w);
        let mut live = LiveState {
            kind,
            lab_walk: false,
            occupied_seats: occupied,
            seat_no_cooldowns: [false; MAX_SEATS],
            ca_cursor: 0,
            ca_budget: LIVE_CELL_BUDGET,
            status_ticks: 0,
            sd_step: 0,
            sd_warning_ticks: 0,
            sd_next_tick: sd_start,
            actors: [LiveActor::default(); MAX_LIVE_ACTORS],
        };

        if kind == LiveKind::LiveTrial {
            // Workshop recipes always open ready, just as in a duel.
            for w in &mut self.state.artificers {
                if usize::from(w.id) >= MAX_LIVE_ACTORS {
                    continue;
                }
                let actor = &mut live.actors[usize::from(w.id)];
                if let Some(book) = self.state.books.get(usize::from(w.seat))
                    && let Ok(costs) = validate_spellbook(&self.tables, book)
                {
                    for (slot, spell) in book.spells.iter().chain(&book.ultimates).enumerate() {
                        let open = if crate::legacy_ultimate(&self.tables, &spell.0) {
                            ULT_OPENING_CD_TICKS
                        } else {
                            0
                        };
                        actor.slot_cd_ticks[slot] = open;
                        w.cooldowns[slot] = cd_display(open);
                    }
                    let first = crate::spellbook::opener(&costs);
                    actor.slot_cd_ticks[first] = 0;
                    w.cooldowns[first] = 0;
                }
            }
            self.state.turn.phase = TurnPhase::Sandbox;
            self.state.turn.active_seat = 0;
            self.state.turn.active_artificer = self.state.artificers.first().map_or(NONE, |w| w.id);
            self.draw_wind(&mut Vec::new());
            self.state.turn.announce = true;
        } else {
            // Promoting a solo Sandbox into an open session trims dead dummies first, then any
            // excess highest-id dummies down to `OPEN_SANDBOX_MAX_DUMMIES` (10) so all 6 player
            // seats always fit cleanly.
            self.state
                .artificers
                .retain(|w| !(w.seat == NO_SEAT && (!w.alive || w.hp == 0)));
            let mut dummy_count = self
                .state
                .artificers
                .iter()
                .filter(|w| w.seat == NO_SEAT)
                .count();
            while dummy_count > OPEN_SANDBOX_MAX_DUMMIES {
                if let Some(pos) = self
                    .state
                    .artificers
                    .iter()
                    .rposition(|w| w.seat == NO_SEAT)
                {
                    self.state.artificers.remove(pos);
                    dummy_count -= 1;
                } else {
                    break;
                }
            }
            self.state.turn.phase = TurnPhase::Sandbox;
            self.state.turn.active_seat = 0;
            self.state.turn.active_artificer = self.state.artificers.first().map_or(NONE, |w| w.id);
            self.state.turn.announce = false;
        }
        self.state.live = Some(live);
        if kind == LiveKind::LiveTrial {
            self.grant_live_lives();
        }
    }

    /// Promotes a `MatchMode::Sandbox` sim to an open multi-seat Sandbox session (`Lab-1`).
    /// No-op if already open; returns `Err(NotSandbox)` for non-Sandbox modes.
    pub fn enable_open_sandbox(&mut self) -> Result<(), RejectReason> {
        if self.state.config.mode != MatchMode::Sandbox {
            return Err(RejectReason::NotSandbox);
        }
        if self.state.live.is_none() {
            self.start_live(LiveKind::OpenSandbox);
        }
        Ok(())
    }

    // ---------------------------------------------------------------- dynamic seats (Lab-1)

    /// Dynamically adds `seat` to an open Sandbox session (`hub-spec.md` §5.3–§5.4).
    /// Promotes a solo `MatchMode::Sandbox` sim to open Sandbox automatically.
    /// `at` is validated through `respawn_snap`; if `None` or invalid, falls back deterministically.
    pub(super) fn add_seat_impl(
        &mut self,
        seat: SeatId,
        start: SeatStart,
        at: Option<(u16, u16)>,
        out: &mut Vec<SimEvent>,
    ) -> Result<ArtificerId, RejectReason> {
        if self.state.config.mode != MatchMode::Sandbox {
            return Err(RejectReason::NotSandbox);
        }
        let s_idx = usize::from(seat.0);
        if s_idx >= MAX_SEATS {
            return Err(RejectReason::BadTarget);
        }
        if self.state.live.is_none() {
            self.start_live(LiveKind::OpenSandbox);
        }
        let occupied = self.state.live.as_ref().map_or(0, |l| l.occupied_seats);
        if occupied & (1u8 << seat.0) != 0 {
            return Err(RejectReason::BadTarget);
        }
        if validate_spellbook(&self.tables, &start.spellbook).is_err() {
            return Err(RejectReason::BadSpell);
        }
        if self.state.artificers.len() >= SANDBOX_MAX_ARTIFICERS {
            return Err(RejectReason::BadTarget);
        }

        // Allocate smallest free artificer id in 0..16.
        let id = (0..MAX_LIVE_ACTORS as u8)
            .find(|&cand| self.state.artificers.iter().all(|w| w.id != cand))
            .ok_or(RejectReason::BadTarget)?;

        // Validate placement `at` with snap + fallback (`lives-spec.md` §3).
        let (spawn, fallback) = match at {
            Some((ax, ay)) => match self.respawn_snap_for(start.team.0, None, ax, ay) {
                Some(snapped) => (snapped, false),
                None => (self.respawn_fallback_for(start.team.0, None), true),
            },
            None => (self.respawn_fallback_for(start.team.0, None), true),
        };

        // Ensure books table covers this seat index.
        while self.state.books.len() <= s_idx {
            self.state
                .books
                .push(self.tables.default_spellbook.for_sim());
        }
        self.state.books[s_idx] = start.spellbook.for_sim();
        self.state.seats = self.state.seats.max(seat.0 + 1);
        self.state.turn.removed &= !(1u8 << seat.0);

        let hp = self.state.config.hp.max(1);
        let art = Artificer::new(id, seat.0, start.team.0, spawn, hp);
        let pos = self.state.artificers.partition_point(|w| w.id < id);
        let centre = art.centre();
        self.state.artificers.insert(pos, art);

        if let Some(live) = &mut self.state.live {
            live.occupied_seats |= 1u8 << seat.0;
            live.seat_no_cooldowns[s_idx] = false;
            live.actors[usize::from(id)] = LiveActor::default();
        }
        if self.state.turn.active_artificer == NONE {
            self.state.turn.active_artificer = id;
        }

        out.push(SimEvent::Respawned {
            artificer: ArtificerId(id),
            at: centre,
            fallback,
        });
        Ok(ArtificerId(id))
    }

    /// Immediate seat removal in open Sandbox (`hub-spec.md` §5.3–§5.4): removes the seat's
    /// artificer(s), live bodies, and live strokes, freeing the slot for reuse.
    pub(super) fn remove_seat_open_sandbox(&mut self, seat: SeatId) {
        let s_idx = usize::from(seat.0);
        if s_idx >= MAX_SEATS {
            return;
        }
        let mut removed_ids = 0u16;
        self.cancel_seat_triggers(seat.0);
        self.state.artificers.retain(|w| {
            if w.seat == seat.0 {
                if usize::from(w.id) < MAX_LIVE_ACTORS {
                    removed_ids |= 1u16 << w.id;
                }
                false
            } else {
                true
            }
        });
        let mut removed_body_ids: Vec<u32> = Vec::new();
        self.detach_lost_hosts();
        self.state.bodies.retain(|b| {
            let owned_by_seat = b.book == seat.0
                || (usize::from(b.owner) < MAX_LIVE_ACTORS
                    && (removed_ids & (1u16 << b.owner)) != 0);
            if owned_by_seat {
                removed_body_ids.push(b.id);
                false
            } else {
                true
            }
        });
        if !removed_body_ids.is_empty() {
            self.state
                .strokes
                .retain(|st| !removed_body_ids.contains(&st.id));
        }
        self.state.turn.removed &= !(1u8 << seat.0);
        if let Some(live) = &mut self.state.live {
            live.occupied_seats &= !(1u8 << seat.0);
            live.seat_no_cooldowns[s_idx] = false;
            for id in 0..MAX_LIVE_ACTORS {
                if (removed_ids & (1u16 << id)) != 0 {
                    live.actors[id] = LiveActor::default();
                }
            }
        }
        if self.state.turn.active_artificer != NONE
            && self
                .artificer_index(self.state.turn.active_artificer)
                .is_none()
        {
            self.state.turn.active_artificer = self.state.artificers.first().map_or(NONE, |w| w.id);
        }
    }

    // ---------------------------------------------------------------- multi-seat tick

    /// Advances one multi-seat real-time tick (`live-and-wego-spec.md` §1, §2.2, §2.3).
    pub(super) fn tick_multi_impl(&mut self, inputs: &[TickInput], out: &mut Vec<SimEvent>) {
        if let Needs::Finished(_) = self.needs() {
            return;
        }
        if self.state.live.is_none() {
            // Turn-Based or solo Sandbox fallback: pass the active seat's input to `tick`.
            let input = match self.needs() {
                Needs::Input(seat) => inputs.get(usize::from(seat.0)).copied().unwrap_or_default(),
                _ => TickInput::default(),
            };
            self.tick(input, out);
            return;
        }

        self.stats = crate::TickStats::default();
        self.emissions_left = 256;
        #[cfg(feature = "profile")]
        self.prof_start();
        self.announce_live(out);

        let kind = self
            .state
            .live
            .as_ref()
            .map_or(LiveKind::LiveTrial, |l| l.kind);
        let n_slots = match kind {
            LiveKind::LiveTrial => usize::from(self.state.seats).clamp(1, MAX_SEATS),
            LiveKind::OpenSandbox => MAX_SEATS,
        };
        let rot = ((self.state.tick / ROTATION_PERIOD_TICKS) as usize) % n_slots;

        // Spawn shields are captured before any input: an instant delivery (Line, Brush) deals
        // its damage inside `apply_live_act`.
        let mut shield = self.shield_capture(out);

        // 1. Apply each seat's input in rotating seat order. Respawn picks are placed after
        // deaths resolve (`step_live_lives`), never mid-tick without a shield.
        let mut intents = [0u8; MAX_SEATS];
        let mut picks = [None; MAX_SEATS];
        let mut n_picks = 0;
        for k in 0..n_slots {
            let seat = ((rot + k) % n_slots) as u8;
            if !self.live_seat_active(seat) {
                continue;
            }
            let input = inputs.get(usize::from(seat)).copied().unwrap_or_default();
            intents[usize::from(seat)] = input.buttons;
            if let Some(Act::Respawn { x, y }) = input.act {
                if kind == LiveKind::LiveTrial {
                    // At most one input per seat, so `n_picks < MAX_SEATS`.
                    picks[n_picks] = Some((seat, x, y));
                    n_picks += 1;
                } else {
                    out.push(SimEvent::InputRejected {
                        seat: SeatId(seat),
                        reason: RejectReason::BadRespawn,
                    });
                }
            } else if let Some(wi) = self
                .state
                .artificers
                .iter()
                .position(|w| w.seat == seat && w.standing())
            {
                self.apply_live_act(seat, wi, &input, out);
            } else if kind == LiveKind::OpenSandbox
                && let Some(Act::Sandbox(op)) = input.act
                && let Err(reason) = self.live_sandbox_op(seat, op)
            {
                out.push(SimEvent::InputRejected {
                    seat: SeatId(seat),
                    reason,
                });
            }
        }

        // A cast this tick ended its caster's shield for the whole tick, while instant
        // deliveries that already struck a shielded Artificer above are still undone.
        self.shield_release_casters(&mut shield);
        #[cfg(feature = "profile")]
        self.prof_mark(0);
        // 2. Step artificers simultaneously + live hover recharge.
        self.step_artificers_multi(&intents, out);
        #[cfg(feature = "profile")]
        self.prof_mark(1);
        self.step_live_hover();
        #[cfg(feature = "profile")]
        self.prof_mark(7);

        // 3. Step bodies; 4. Run effects; 5. Budgeted CA; 6. Contact.
        self.step_bodies(out);
        #[cfg(feature = "profile")]
        self.prof_mark(2);
        self.run_effects(out);
        #[cfg(feature = "profile")]
        self.prof_mark(3);
        let (cursor, budget) = self
            .state
            .live
            .as_ref()
            .map_or((0, LIVE_CELL_BUDGET), |l| (l.ca_cursor, l.ca_budget));
        let next_cursor = self.ca_step_budgeted(cursor, budget);
        if let Some(live) = &mut self.state.live {
            live.ca_cursor = next_cursor;
        }
        #[cfg(feature = "profile")]
        self.prof_mark(4);
        self.contact_artificers(out);
        #[cfg(feature = "profile")]
        self.prof_mark(5);

        // 7. Timers, 120-tick status DoT / contact cap reset, immediate deaths / respawns, SD, win.
        self.step_live_timers(out);
        self.shield_restore(&shield, out);
        match kind {
            LiveKind::LiveTrial => {
                self.resolve_deaths(out);
                self.clear_removed_seats();
                self.step_live_lives(&picks, out);
                self.step_live_sudden_death(out);
                self.win_check(out);
            }
            LiveKind::OpenSandbox => {
                self.step_open_sandbox_respawns(out);
            }
        }
        spell_profile!(self, gas_ns, self.step_gas(out));
        self.detach_lost_hosts();
        #[cfg(feature = "profile")]
        self.prof_mark(6);

        self.state.turn.ticks_in_phase = self.state.turn.ticks_in_phase.saturating_add(1);
        self.state.tick = self.state.tick.wrapping_add(1);
        #[cfg(feature = "profile")]
        self.prof_end();
    }

    fn announce_live(&mut self, out: &mut Vec<SimEvent>) {
        if !core::mem::take(&mut self.state.turn.announce) {
            return;
        }
        out.push(SimEvent::WindChanged {
            wind: self.state.wind,
        });
        out.push(SimEvent::PhaseChanged {
            phase: self.state.turn.phase,
            turn: self.state.turn.turn,
            round: self.state.turn.round,
        });
    }

    fn live_seat_active(&self, seat: u8) -> bool {
        let Some(live) = &self.state.live else {
            return false;
        };
        usize::from(seat) < MAX_SEATS
            && (live.occupied_seats & (1u8 << seat)) != 0
            && (self.state.turn.removed & (1u8 << seat)) == 0
    }

    fn seat_no_cooldowns(&self, seat: u8) -> bool {
        self.state.live.as_ref().is_some_and(|l| {
            l.kind == LiveKind::OpenSandbox
                && usize::from(seat) < MAX_SEATS
                && l.seat_no_cooldowns[usize::from(seat)]
        })
    }

    fn apply_live_act(&mut self, seat: u8, wi: usize, input: &TickInput, out: &mut Vec<SimEvent>) {
        let Some(act) = input.act else {
            return;
        };
        let kind = self
            .state
            .live
            .as_ref()
            .map_or(LiveKind::LiveTrial, |l| l.kind);
        let res = match act {
            Act::Cast { slot, power } => self.live_cast(seat, wi, slot, power, input.aim, out),
            Act::CastStroke { slot, stroke } => {
                self.live_cast_stroke(seat, wi, slot, stroke, input.aim, out)
            }
            Act::Swift { power } => self.live_swift(seat, wi, power, input.aim, out),
            Act::EndTurn => Ok(()),
            // Taken before the standing check in `tick_multi_impl`.
            Act::Respawn { .. } => Err(RejectReason::BadRespawn),
            Act::Sandbox(op) => {
                if kind == LiveKind::OpenSandbox {
                    self.live_sandbox_op(seat, op)
                } else {
                    Err(RejectReason::NotSandbox)
                }
            }
        };
        if let Err(reason) = res {
            out.push(SimEvent::InputRejected {
                seat: SeatId(seat),
                reason,
            });
        }
    }

    fn live_cast(
        &mut self,
        seat: u8,
        wi: usize,
        slot: u8,
        power: u8,
        aim: Angle,
        out: &mut Vec<SimEvent>,
    ) -> Result<(), RejectReason> {
        if usize::from(slot) >= SLOTS {
            return Err(RejectReason::BadSpell);
        }
        if !(1..=100).contains(&power) {
            return Err(RejectReason::BadPower);
        }
        let w = self.state.artificers[wi];
        if !w.standing() {
            return Err(RejectReason::CannotCast);
        }
        if status::active(&self.tables, &w, StatusKind::Polymorphed) {
            return Err(RejectReason::CannotCast);
        }
        let no_cd = self.seat_no_cooldowns(seat);
        if let Some(live) = &self.state.live
            && usize::from(w.id) < MAX_LIVE_ACTORS
        {
            let a = &live.actors[usize::from(w.id)];
            if a.global_recovery > 0 && !no_cd {
                return Err(RejectReason::CannotCast);
            }
            let cd_ticks = a.slot_cd_ticks[usize::from(slot)];
            if cd_ticks > 0 && !no_cd {
                return Err(RejectReason::OnCooldown {
                    turns: cd_ticks.div_ceil(60).min(255) as u8,
                });
            }
        }
        let book = self
            .state
            .books
            .get(usize::from(seat))
            .ok_or(RejectReason::CannotCast)?;
        validate_spellbook(&self.tables, book).map_err(|_| RejectReason::BadSpell)?;
        let rail = book
            .slot(slot)
            .map_or(&[][..], |(spell, _)| spell.0.as_slice());
        let shots = self.root_group(&w, slot).ok_or(RejectReason::BadSpell)?;
        if self.state.bodies.len() >= MAX_BODIES
            || self.seat_live_bodies(seat) >= self.seat_body_cap()
        {
            return Err(RejectReason::BodyCap);
        }

        let cd_ticks = if no_cd {
            0
        } else {
            live_spell_cd_ticks(&self.tables, rail)
        };
        let recovery = if no_cd { 0 } else { GLOBAL_RECOVERY_TICKS };
        // All blank keys invoke the same free Ball. Keep their exact timers
        // and HUD readouts together. Paid recipes keep independent timers.
        let fallback = book.slot(slot).is_some_and(|(spell, _)| spell.0.is_empty());
        let w_mut = &mut self.state.artificers[wi];
        w_mut.facing_left = cos(aim) < 0;
        if let Some(live) = &mut self.state.live
            && usize::from(w.id) < MAX_LIVE_ACTORS
        {
            let a = &mut live.actors[usize::from(w.id)];
            a.global_recovery = recovery;
            for (i, (spell, cd)) in book
                .spells
                .iter()
                .chain(&book.ultimates)
                .zip(&mut a.slot_cd_ticks)
                .enumerate()
            {
                if i == usize::from(slot) || (fallback && spell.0.is_empty()) {
                    *cd = cd_ticks;
                    w_mut.cooldowns[i] = cd_display(cd_ticks);
                }
            }
            a.invuln = 0;
        }
        out.push(SimEvent::Cast {
            artificer: ArtificerId(w.id),
            slot,
            aim,
            power,
        });
        let c = w.centre();
        let origin = Origin {
            journey: self.begin_journey(wi, slot),
            owner: w.id,
            book: seat,
            slot,
            x: c.x,
            y: c.y,
        };
        let dir = (cos(aim), -sin(aim));
        self.launch_group(origin, 0, &shots, dir, power, out);
        Ok(())
    }

    fn live_cast_stroke(
        &mut self,
        seat: u8,
        wi: usize,
        slot: u8,
        stroke: Stroke,
        aim: Angle,
        out: &mut Vec<SimEvent>,
    ) -> Result<(), RejectReason> {
        if usize::from(slot) >= SLOTS {
            return Err(RejectReason::BadSpell);
        }
        if stroke.n == 0 || usize::from(stroke.n) > STROKE_MAX_PTS {
            return Err(RejectReason::BadTarget);
        }
        let w = self.state.artificers[wi];
        if !w.standing() {
            return Err(RejectReason::CannotCast);
        }
        if status::active(&self.tables, &w, StatusKind::Polymorphed) {
            return Err(RejectReason::CannotCast);
        }
        let no_cd = self.seat_no_cooldowns(seat);
        if let Some(live) = &self.state.live
            && usize::from(w.id) < MAX_LIVE_ACTORS
        {
            let a = &live.actors[usize::from(w.id)];
            if a.global_recovery > 0 && !no_cd {
                return Err(RejectReason::CannotCast);
            }
            let cd_ticks = a.slot_cd_ticks[usize::from(slot)];
            if cd_ticks > 0 && !no_cd {
                return Err(RejectReason::OnCooldown {
                    turns: cd_ticks.div_ceil(60).min(255) as u8,
                });
            }
        }
        let book = self
            .state
            .books
            .get(usize::from(seat))
            .ok_or(RejectReason::CannotCast)?;
        validate_spellbook(&self.tables, book).map_err(|_| RejectReason::BadSpell)?;
        let rail = book
            .slot(slot)
            .map_or(&[][..], |(spell, _)| spell.0.as_slice());
        let shots = self.root_group(&w, slot).ok_or(RejectReason::BadSpell)?;
        if shots
            .first()
            .is_none_or(|(node, _)| node.kind != DeliveryKind::Paint)
        {
            return Err(RejectReason::BadSpell);
        }
        if self.state.bodies.len() >= MAX_BODIES
            || self.seat_live_bodies(seat) >= self.seat_body_cap()
            || self.state.strokes.len() >= crate::MAX_LIVE_STROKES
        {
            return Err(RejectReason::BodyCap);
        }

        let cd_ticks = if no_cd {
            0
        } else {
            live_spell_cd_ticks(&self.tables, rail)
        };
        let recovery = if no_cd { 0 } else { GLOBAL_RECOVERY_TICKS };
        let c = w.centre();
        let p0x = i32::from(stroke.pts[0].0).clamp(0, i32::from(self.state.w.saturating_sub(1)));
        let facing_left = if p0x != c.x { p0x < c.x } else { cos(aim) < 0 };
        {
            let w_mut = &mut self.state.artificers[wi];
            w_mut.facing_left = facing_left;
            w_mut.cooldowns[usize::from(slot)] = cd_display(cd_ticks);
        }
        if let Some(live) = &mut self.state.live
            && usize::from(w.id) < MAX_LIVE_ACTORS
        {
            let a = &mut live.actors[usize::from(w.id)];
            a.global_recovery = recovery;
            a.slot_cd_ticks[usize::from(slot)] = cd_ticks;
            a.invuln = 0;
        }
        out.push(SimEvent::Cast {
            artificer: ArtificerId(w.id),
            slot,
            aim,
            power: 100,
        });
        let origin = Origin {
            journey: self.begin_journey(wi, slot),
            owner: w.id,
            book: seat,
            slot,
            x: c.x,
            y: c.y,
        };
        self.launch_stroke_group(origin, &shots, &stroke, aim, out);
        Ok(())
    }

    fn live_swift(
        &mut self,
        seat: u8,
        wi: usize,
        power: u8,
        aim: Angle,
        out: &mut Vec<SimEvent>,
    ) -> Result<(), RejectReason> {
        if !(1..=100).contains(&power) {
            return Err(RejectReason::BadPower);
        }
        let w = self.state.artificers[wi];
        if !w.standing() {
            return Err(RejectReason::CannotCast);
        }
        let id = self
            .state
            .books
            .get(usize::from(seat))
            .ok_or(RejectReason::CannotCast)?
            .swift;
        let u: UtilityProps = self
            .tables
            .utilities
            .get(usize::from(id.0))
            .cloned()
            .ok_or(RejectReason::CannotCast)?;
        let no_cd = self.seat_no_cooldowns(seat);
        if let Some(live) = &self.state.live
            && usize::from(w.id) < MAX_LIVE_ACTORS
        {
            let cd_ticks = live.actors[usize::from(w.id)].swift_cd_ticks;
            if cd_ticks > 0 && !no_cd {
                return Err(RejectReason::OnCooldown {
                    turns: cd_ticks.div_ceil(60).min(255) as u8,
                });
            }
        }
        let cd_ticks = if no_cd {
            0
        } else {
            live_swift_cd(u.cooldown_turns)
        };
        {
            let w_mut = &mut self.state.artificers[wi];
            w_mut.leave_journey();
            w_mut.swift_cd = cd_display(cd_ticks);
            w_mut.facing_left = cos(aim) < 0;
        }
        if let Some(live) = &mut self.state.live
            && usize::from(w.id) < MAX_LIVE_ACTORS
        {
            let a = &mut live.actors[usize::from(w.id)];
            a.swift_cd_ticks = cd_ticks;
            a.invuln = 0;
        }
        out.push(SimEvent::SwiftCast {
            artificer: ArtificerId(w.id),
            utility: id.0,
        });
        let dir = (cos(aim), -sin(aim));
        match u.kind {
            UtilityKind::Blink => self.blink(wi, dir, u.range, power),
            UtilityKind::Bridge => self.bridge(wi, dir, &u, out),
            UtilityKind::Grapple => self.grapple(wi, dir, u.range),
            UtilityKind::Gust => self.gust(wi, dir, u.range),
            UtilityKind::Cleanse => self.cleanse(wi, u.range, out),
        }
        Ok(())
    }

    fn live_sandbox_op(&mut self, seat: u8, op: SandboxOp) -> Result<(), RejectReason> {
        match op {
            SandboxOp::Paint { .. } | SandboxOp::SpawnDummy { .. } => self.sandbox_op(op),
            SandboxOp::NoCooldowns(on) => {
                let s_idx = usize::from(seat);
                if s_idx >= MAX_SEATS {
                    return Err(RejectReason::BadTarget);
                }
                if let Some(live) = &mut self.state.live {
                    live.seat_no_cooldowns[s_idx] = on;
                    if on {
                        for w in &mut self.state.artificers {
                            if w.seat == seat {
                                w.cooldowns = [0; SLOTS];
                                w.swift_cd = 0;
                                if usize::from(w.id) < MAX_LIVE_ACTORS {
                                    let a = &mut live.actors[usize::from(w.id)];
                                    a.global_recovery = 0;
                                    a.slot_cd_ticks = [0; SLOTS];
                                    a.swift_cd_ticks = 0;
                                }
                            }
                        }
                    }
                }
                Ok(())
            }
            // Refused in open sessions (`hub-spec.md` §5.3).
            SandboxOp::Control { .. } => Err(RejectReason::BadTarget),
        }
    }

    // ---------------------------------------------------------------- per-tick updates

    /// Stateless hover recovery for Solo Sandbox (`MatchMode::Sandbox` with `live == None`),
    /// reusing the same grounded (65 u/s) and airborne (20 u/s) rates as [`Self::step_live_hover`]
    /// without adding fields to `State` or touching Turn-Based / Live / open-Sandbox hashes.
    pub(super) fn step_solo_sandbox_hover(&mut self, active: Option<u8>, intent: u8) {
        if self.state.config.mode != MatchMode::Sandbox || self.state.live.is_some() {
            return;
        }
        let hover_held = intent & crate::buttons::HOVER != 0;
        let slot = self.state.tick % 60;
        for w in &mut self.state.artificers {
            if !w.standing() || w.hovering || w.hover >= HOVER_FULL {
                continue;
            }
            if hover_held && active == Some(w.id) {
                continue;
            }
            let rate = if w.grounded {
                HOVER_RECHARGE_GROUNDED
            } else {
                HOVER_RECHARGE_AIRBORNE
            };
            let gain = ((slot + 1) * rate / 60 - slot * rate / 60) as u16;
            w.hover = w.hover.saturating_add(gain).min(HOVER_FULL);
        }
    }

    fn step_live_hover(&mut self) {
        let Some(live) = &mut self.state.live else {
            return;
        };
        for w in &mut self.state.artificers {
            if !w.standing() || usize::from(w.id) >= MAX_LIVE_ACTORS {
                continue;
            }
            let a = &mut live.actors[usize::from(w.id)];
            if w.hovering {
                a.hover_off_ticks = 0;
                a.hover_rem = 0;
            } else {
                a.hover_off_ticks = a.hover_off_ticks.saturating_add(1);
                if a.hover_off_ticks > HOVER_DELAY_TICKS {
                    if w.hover >= HOVER_FULL {
                        a.hover_rem = 0;
                    } else {
                        let rate = if w.grounded {
                            HOVER_RECHARGE_GROUNDED
                        } else {
                            HOVER_RECHARGE_AIRBORNE
                        };
                        let total = u32::from(a.hover_rem) + rate;
                        let gain = (total / 60) as u16;
                        a.hover_rem = (total % 60) as u16;
                        w.hover = w.hover.saturating_add(gain).min(HOVER_FULL);
                        if w.hover >= HOVER_FULL {
                            a.hover_rem = 0;
                        }
                    }
                }
            }
        }
    }

    fn step_live_timers(&mut self, out: &mut Vec<SimEvent>) {
        let mut run_status = false;
        if let Some(live) = &mut self.state.live {
            for w in &mut self.state.artificers {
                if usize::from(w.id) >= MAX_LIVE_ACTORS {
                    continue;
                }
                let a = &mut live.actors[usize::from(w.id)];
                a.global_recovery = a.global_recovery.saturating_sub(1);
                a.invuln = a.invuln.saturating_sub(1);
                for (slot, cd) in a.slot_cd_ticks.iter_mut().enumerate() {
                    *cd = cd.saturating_sub(1);
                    w.cooldowns[slot] = cd_display(*cd);
                }
                a.swift_cd_ticks = a.swift_cd_ticks.saturating_sub(1);
                w.swift_cd = cd_display(a.swift_cd_ticks);
            }
            live.status_ticks = live.status_ticks.saturating_add(1);
            if live.status_ticks >= STATUS_PERIOD_TICKS {
                live.status_ticks = 0;
                run_status = true;
            }
        }
        if run_status {
            let tables = self.tables.clone();
            for i in 0..self.state.artificers.len() {
                let mut w = self.state.artificers[i];
                w.capped_contact = 0;
                if w.standing() {
                    status::turn_start(&tables, &mut w, out);
                }
                self.state.artificers[i] = w;
            }
        }
    }

    /// Remaining play after the tide fills its last row. Map edges can
    /// drain, so counting actual lava cells would not bound a match. The
    /// warning schedule is deterministic and needs no new snapshot state.
    pub fn live_final_ticks(&self) -> Option<u32> {
        let state = &self.state;
        if state.config.mode != MatchMode::Live
            || state.config.sudden_death.calamity != Some(Calamity::LavaTide)
            || !state.turn.sudden_death
            || state.turn.tide < state.h
            || state.turn.outcome.is_some()
        {
            return None;
        }
        let (start, rise) = live_sd_params(state.w);
        let last_warning =
            start + u32::from(state.h.div_ceil(rise).saturating_sub(1)) * SD_STEP_TICKS;
        // The final row appears at the end of the warning tick. Leave an
        // entire fallback window plus a shield even for a KO on that tick.
        let full = last_warning + u32::from(SD_WARNING_TICKS) + 1;
        let finish =
            full + u32::from(crate::DOWN_TOTAL_TICKS) + u32::from(crate::SPAWN_SHIELD_TICKS);
        Some(finish.saturating_sub(state.tick))
    }

    fn step_live_sudden_death(&mut self, out: &mut Vec<SimEvent>) {
        if self.live_final_ticks().is_some() {
            // No further rise can occur. Stop emitting misleading warnings.
            return;
        }
        let Some(calamity) = self.state.config.sudden_death.calamity else {
            return;
        };
        let (_, rise_px) = live_sd_params(self.state.w);
        let mut do_rise = false;
        if let Some(live) = &mut self.state.live {
            if live.sd_warning_ticks > 0 {
                live.sd_warning_ticks -= 1;
                if live.sd_warning_ticks == 0 {
                    do_rise = true;
                }
            }
            if self.state.tick >= live.sd_next_tick {
                live.sd_step = live.sd_step.saturating_add(1);
                live.sd_warning_ticks = SD_WARNING_TICKS;
                live.sd_next_tick = self.state.tick.saturating_add(SD_STEP_TICKS);
                self.state.turn.sudden_death = true;
                out.push(SimEvent::SuddenDeath {
                    round: live.sd_step,
                });
            }
        }
        if do_rise && calamity == Calamity::LavaTide {
            let Some(&CalamityProps::LavaTide { mat, .. }) =
                self.tables.calamity(Calamity::LavaTide)
            else {
                return;
            };
            if self.tables.mat(mat).is_none() {
                return;
            }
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
    }

    fn step_open_sandbox_respawns(&mut self, out: &mut Vec<SimEvent>) {
        // Dummies (NO_SEAT) are removed when knocked out so they never fill the 16-Artificer cap;
        // seated Artificers respawn immediately (`hub-spec.md` §5.1).
        let mut dead_dummy_ids = 0u16;
        let mut to_respawn: Vec<(u8, u8)> = Vec::new();
        for w in &mut self.state.artificers {
            if w.seat == NO_SEAT {
                if !w.alive || w.hp == 0 {
                    if w.alive && w.hp == 0 {
                        w.leave_journey();
                        w.alive = false;
                        out.push(SimEvent::Knockout {
                            artificer: ArtificerId(w.id),
                            at: w.centre(),
                        });
                    }
                    if usize::from(w.id) < MAX_LIVE_ACTORS {
                        dead_dummy_ids |= 1u16 << w.id;
                    }
                }
                continue;
            }
            if !w.alive || w.hp == 0 {
                if w.alive && w.hp == 0 {
                    w.leave_journey();
                    w.alive = false;
                    out.push(SimEvent::Knockout {
                        artificer: ArtificerId(w.id),
                        at: w.centre(),
                    });
                }
                to_respawn.push((w.id, w.team));
            }
        }
        if dead_dummy_ids != 0 {
            self.state.artificers.retain(|w| {
                !(w.seat == NO_SEAT
                    && usize::from(w.id) < MAX_LIVE_ACTORS
                    && (dead_dummy_ids & (1u16 << w.id)) != 0)
            });
            if let Some(live) = &mut self.state.live {
                for id in 0..MAX_LIVE_ACTORS {
                    if (dead_dummy_ids & (1u16 << id)) != 0 {
                        live.actors[id] = LiveActor::default();
                    }
                }
            }
            if self.state.turn.active_artificer != NONE
                && self
                    .artificer_index(self.state.turn.active_artificer)
                    .is_none()
            {
                self.state.turn.active_artificer =
                    self.state.artificers.first().map_or(NONE, |w| w.id);
            }
        }
        if !to_respawn.is_empty() || dead_dummy_ids != 0 {
            self.detach_lost_hosts();
        }
        for (id, team) in to_respawn {
            let Some(i) = self.artificer_index(id) else {
                continue;
            };
            let feet = self.respawn_fallback_for(team, Some(id));
            let px = i32::from(feet.0) - W_PX / 2;
            let py = i32::from(feet.1) - (H_PX - 1);
            let seat = self.state.artificers[i].seat;
            let no_cd = self.seat_no_cooldowns(seat);
            let w = &mut self.state.artificers[i];
            w.x = px << 8;
            w.y = py << 8;
            w.vx = 0;
            w.vy = 0;
            w.hp = w.max_hp;
            w.hover = HOVER_FULL;
            w.stains = [0; STATUS_KINDS];
            w.grounded = false;
            w.hovering = false;
            w.alive = true;
            w.fall_top = py;
            w.stride = 0;
            w.contact_acc = 0;
            w.capped_contact = 0;
            w.stuck = 0;
            w.reel = 0;
            w.reel_x = 0;
            w.reel_y = 0;
            let book = self.state.books.get(usize::from(seat));
            let reset: [bool; SLOTS] = std::array::from_fn(|s| {
                no_cd
                    || book
                        .and_then(|book| book.slot(s as u8))
                        .is_none_or(|(spell, _)| !crate::legacy_ultimate(&self.tables, &spell.0))
            });
            for (cd, clear) in w.cooldowns.iter_mut().zip(reset) {
                if clear {
                    *cd = 0;
                }
            }
            w.swift_cd = 0;
            let centre = w.centre();
            if let Some(live) = &mut self.state.live
                && usize::from(id) < MAX_LIVE_ACTORS
            {
                let a = &mut live.actors[usize::from(id)];
                a.global_recovery = 0;
                for (cd, clear) in a.slot_cd_ticks.iter_mut().zip(reset) {
                    if clear {
                        *cd = 0;
                    }
                }
                a.swift_cd_ticks = 0;
                a.hover_off_ticks = 0;
                a.hover_rem = 0;
                a.invuln = 0;
            }
            out.push(SimEvent::Respawned {
                artificer: ArtificerId(id),
                at: centre,
                fallback: true,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::{MatchConfig, MatchInit, MatchMode, Sim, Tables, TickInput, TurnPhase, buttons};

    #[test]
    fn solo_sandbox_hover_regenerates_after_landing_and_turn_based_does_not() {
        let tables = Arc::new(Tables::minimal());
        let duel = MatchInit::duel(42, &tables);
        let solo_init = MatchInit {
            seed: 42,
            level: duel.level.clone(),
            seats: vec![duel.seats[0].clone()],
            config: MatchConfig {
                mode: MatchMode::Sandbox,
                ..MatchConfig::duel()
            },
        };
        let mut sim = Sim::new(tables.clone(), &solo_init).unwrap();
        assert!(!sim.is_live(), "single-seat Sandbox stays in solo mode");
        assert_eq!(sim.turn().phase, TurnPhase::Sandbox);

        let mut ev = Vec::new();
        let hover = TickInput {
            buttons: buttons::HOVER,
            ..TickInput::default()
        };
        // Burn the entire hover tank in solo Sandbox.
        for _ in 0..140 {
            sim.tick(hover, &mut ev);
        }
        assert_eq!(sim.artificers()[0].hover, 0);

        // Continuing to hold HOVER while empty does not flicker fuel back up.
        for _ in 0..10 {
            sim.tick(hover, &mut ev);
        }
        assert_eq!(sim.artificers()[0].hover, 0);

        // Release HOVER and let the artificer land: hover regenerates back to 100.
        for _ in 0..200 {
            sim.tick(TickInput::default(), &mut ev);
        }
        let landed = sim.artificers()[0];
        assert!(landed.grounded, "expected artificer to land on floor");
        assert_eq!(
            landed.hover, 100,
            "solo Sandbox hover must refill after landing"
        );

        // Sanity check: Turn-Based Duel must NOT recharge hover within the same turn.
        let mut tb_init = duel;
        tb_init.config.phase_ticks.intro = 1;
        let mut tb = Sim::new(tables, &tb_init).unwrap();
        for _ in 0..5 {
            tb.tick(TickInput::default(), &mut ev);
            if tb.turn().phase == TurnPhase::Action {
                break;
            }
        }
        assert_eq!(tb.turn().phase, TurnPhase::Action);
        let active = tb.turn().active_artificer.unwrap();
        for _ in 0..40 {
            tb.tick(hover, &mut ev);
        }
        let after_burn = tb
            .artificers()
            .into_iter()
            .find(|w| w.id == active)
            .unwrap()
            .hover;
        assert!(after_burn < 100, "hover should drain during Action");
        for _ in 0..60 {
            tb.tick(TickInput::default(), &mut ev);
        }
        let after_wait = tb
            .artificers()
            .into_iter()
            .find(|w| w.id == active)
            .unwrap()
            .hover;
        assert_eq!(
            after_wait, after_burn,
            "Turn-Based Duel must not regenerate hover mid-turn"
        );
    }
}
