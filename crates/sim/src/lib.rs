//! Deterministic, integer-only simulation core (tech §2).
//!
//! This crate is layer 0: it depends only on `serde`, `postcard`, `xxhash-rust` and `bitflags`,
//! and every line of it is bound by the determinism rules of tech §2.2 (no floats, no hash maps,
//! no clocks, no threads, no `usize` reaching state, hashes or serialisation, bounded per-tick
//! work, never panic on input). `clippy.toml` next to this crate's manifest enforces the bans
//! that lints can see.
//!
//! # Status (A3)
//!
//! The public types here are the **shared contract** the parallel tracks build against (tech §7).
//! A1 landed the grid, the cellular automaton, reaction effects (`Explode`, `Conduct`), the
//! incremental hash and snapshots, and the scenario-fixture runner ([`fixture`]). A2 landed
//! artificers and projectile bodies, the five-phase turn machine and the read views in [`view`].
//! A3 landed the spell compiler and runtime (every delivery, trigger and behaviour modifier),
//! [`Sim::preview_shot`], status effects, and the swift utilities. Tombstones and the other
//! calamities are backlog (`docs/handoff/a3-spells.md`).
//!
//! Contract changes go through the PM (tech §7, AGENTS.md).

pub mod cell;
pub mod config;
mod cooldown;
pub mod enhancement;
pub mod event;
pub mod fixed;
pub mod init;
pub mod input;
pub mod phase1;
pub mod pieces;
pub mod rng;
mod sim;
mod spellbook;
mod start;
pub mod tables;
pub mod trig;
pub mod view;

pub use cell::{Cell, CellFlags, MatId, Phase};
pub use config::{
    Calamity, GravityPreset, LiveRules, MatchConfig, MatchMode, PhaseTicks, SuddenDeath,
    WindPreset, spawns_hold,
};
pub use cooldown::{
    COOLDOWN_CAP_TICKS, COOLDOWN_FLOOR_TICKS, COOLDOWN_LEVEL_TICKS, LAVA_FLOOR_TICKS,
    TICKS_PER_TURN, cooldown_ticks_for, cooldown_turns, spell_base_cooldown_ticks,
    spell_cooldown_ticks, useful_cooldown_levels,
};
pub use event::{
    ContactStat, DamageCause, DamageKind, InitError, LiquidStat, Needs, Outcome, RejectReason,
    RestoreError, SfxClass, SfxStat, SimEvent, StampKind, StormCue, TickStats, TurnPhase,
};
pub use fixed::{Angle, FX_ONE, Fx, Px};
pub use init::{
    Level, MatchInit, ModuleRef, SLOTS, STANDARD_SLOTS, SeatInit, SpellRef, Spellbook,
    TombstoneMask, ULTIMATE_SLOTS, UtilityId,
};
pub use input::{
    Act, MAX_LIVE_STROKES, PAINT_MAX_LEN, STROKE_MAX_INK, STROKE_MAX_PTS, STROKE_MAX_RADIUS,
    SandboxOp, Stroke, TickInput, buttons,
};
pub use sim::{
    CHARGED_MIST, CLOUD_DAMAGE, CastExtent, CastStats, CellViolation, DOWN_TICKS, DOWN_TOTAL_TICKS,
    DirtyRect, FOG_LIGHTNING, GAS_DENS_MAX, GAS_H, GAS_W, GasSnapshot, KNOCKOUT_CREDIT_TICKS,
    LEADER_SEATS, LIVE_CELL_BUDGET, LIVE_TRIAL_LIVES, LiveLife, MAX_PREDICT_TICKS, PLAIN_THROW,
    PlannedStroke, PowerShare, PredictedWalk, RESPAWN_PICK_TICKS, RespawnSpot, SPAWN_SHIELD_TICKS,
    Sim, Throw, WALK_SPEED, blast_share, brush_spec, cast_stats, emitter_kind, emitter_stats,
    fixture, fuse_ticks, keep_different_casts, lasting_turns, live_spell_cd_ticks,
    live_swift_cd_ticks, near_radius, opening_shot, plan_stroke, power_shares, power_values,
    spell_blast_radius, spell_share, spell_shot_counts, throw,
};
#[cfg(feature = "profile")]
pub use sim::{PROFILE_PHASES, SpellProfile};
pub use spellbook::{
    BOOK_MAX_PTS, BOOK_WIRE_MAX_MODULES, MAX_COOLDOWN, MAX_RAYS, MAX_TRIGGERS, SPELL_MAX_MODULES,
    SPELL_MAX_PTS, STAMP_PRESETS, SpellCost, SpellbookError, ULTIMATE_MAX_PTS, book_points,
    is_ultimate, legacy_ultimate, match_book, places_lava, rune_activity, rune_targets,
    set_terrain_stamp, spell_cooldown, spell_cooldown_turns, spell_points,
    spell_points_and_cooldown_fee, spell_weight, split_info, terrain_stamp, uses_emitters,
    validate_spellbook, workshop_book, workshop_rune,
};
pub use start::{BlobHash, MatchStart, SeatStart, first_seat};
pub use tables::{Burn, FlagRules, GasSpecies, Tables};
pub use view::{
    ARTIFICER_H, ARTIFICER_W, ArtificerView, BodyKind, BodyView, Facing, Pose, PreviewHit,
    PreviewImpact, STATUS_KINDS, ShotPreview, TurnView,
};

use serde::{Deserialize, Serialize};

/// Bumped on **any** change to simulation behaviour (tech §2.2 rule 9).
///
/// Peers and replays with a different `sim_id` cannot play together.
pub const SIM_VERSION: u32 = 46;

/// The one tick on which the world hurts, for every kind of damage and in every mode. Within a tick each
/// [`DamageKind`] takes only its strongest hit; different kinds add up. Hits land at once: a stronger one
/// later in the tick adds the difference. Direct hits, falls and a shot's own blast are not part of it.
pub const DAMAGE_TICK: u32 = TICKS_PER_SECOND / 2;

/// How long reactions, fire, gas and the damage of the world run after a cast or a pass, however long the
/// player thought. While a shot is still in flight they go on, and for [`WORLD_AFTER_LANDING`] more.
pub const WORLD_TICKS_PER_TURN: u16 = LIVE_FIELD_TICKS_PER_TURN;
pub const WORLD_AFTER_LANDING: u16 = 60;

/// Pixels a grounded artificer walks per [`SimEvent::Footstep`].
pub const FOOTSTEP_PX: u16 = 6;

/// The simulation rate. Every duration in the sim is a tick count (tech D6).
pub const TICKS_PER_SECOND: u32 = 60;

/// A fully risen Lava Tide burns through a life in at most eight half-second pulses.
pub const FINAL_TIDE_PERIOD: u32 = TICKS_PER_SECOND / 2;
pub const FINAL_TIDE_PULSES: u16 = 8;

/// Duration of one field turn in continuous play, independent of spell cooldowns.
pub const LIVE_FIELD_TICKS_PER_TURN: u16 = 300;

/// Identifies one seat in a match (0-based; at most 6 per room, tech §4.3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SeatId(pub u8);

/// Identifies one team. Seats with the same team are allies.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TeamId(pub u8);

/// Identifies one artificer. Artificers are iterated in ascending id (tech §2.2 rule 4).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct ArtificerId(pub u8);

/// Identifies one body (projectile, flask, mine, prop). Stable and ascending for the body's life.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct BodyId(pub u32);

/// `sim_id = hash(SIM_VERSION, content_hash)`: gates rooms and replays (tech §2.2 rule 9, §4.4).
pub fn sim_id(content_hash: u64) -> u64 {
    let mut bytes = [0u8; 12];
    bytes[..4].copy_from_slice(&SIM_VERSION.to_le_bytes());
    bytes[4..].copy_from_slice(&content_hash.to_le_bytes());
    xxhash_rust::xxh3::xxh3_64(&bytes)
}
