# Replay-1-core Handoff: `.artreplay` (`ARRP`) Container, Untrusted Validation & Keyframe/Moment-Index Engine

**Branch:** `replay1-core`  
**Spec:** `docs/handoff/replays-and-inspect-spec.md` (§4, §5, §6, §7, §9, §10)  
**Scope:** Core binary container, untrusted validation, deterministic mutation fuzzing, RAM-budgeted keyframe cache, derived moment index, hash verification, and incompatible-version fallback. Zero `Cargo.toml` / `Cargo.lock` edits.

## What landed

1. **`crates/proto/src/replay_file.rs` (`pub mod replay_file;` in `crates/proto/src/lib.rs`)**
   - Exact §4 `ARRP` binary container:
     - `magic = *b"ARRP"` (4 B), `format: u16 = 1` LE, `flags: u16 = 0` LE (non-zero rejected), `body_len: u32` LE, `postcard(ReplayFile)` with zero trailing bytes, trailing `xxh3_64` LE over `bytes[..12 + body_len]`.
     - Safe pure-Rust `xxh3_64` (`unsafe_code = "forbid"`), cross-checked against `sim::sim_id` and official XXH3_64 vectors across all length branches (PM may unify on workspace `xxhash-rust` at merge time).
   - Data types:
     - `ReplayFile { sim_version: u32, content_hash: u64, summary: ReplaySummary, replay: Replay }`.
     - `ReplaySummary` (advisory display data: `map_title`, `seats`, `outcome`, `total_ticks`, `rounds`, `cast_highlights`, `moments`; zero seat tokens or network addresses; capped at `<= 64 KiB` serialized, `<= 512` moments, `<= 512` cast highlights, bounded strings without control chars).
     - `ReplayMoment { tick: u32, kind: MomentKind, seat: Option<u8>, detail: String }` (`Knockout`, `UltimateCast`, `Chain3Plus`, `MatchEnd`) with `ReplayMoment::jump_tick() -> tick.saturating_sub(120)`.
   - Strict §5 untrusted validator:
     - `encode_replay_file(&ReplayFile)`
     - `decode_replay_file(bytes, &mut blob_validator)` and `decode_replay_file_with_roles(bytes, &mut blob_validator)` (`BlobRole::Level | BlobRole::Skin`)
     - `validate_match_config(&MatchConfig)` (lobby range bounds; rejects `action: None` unlimited timer and oversized phase lengths / round limits / HP)
     - `validate_replay_summary(&ReplaySummary, seat_count)`
     - `validate_replay_spellbooks(&ReplayFile, &Tables)` (via `sim::validate_spellbook`)
     - Enforces `<= 4 MiB` total file size, `<= 432_000` ticks, `<= 200_000` log entries, `<= 10_000` turn hashes, seats within room ceiling (`MAX_SEATS`), blob hash/size/dedup/reference integrity, and calls the injected blob validator for every embedded blob.
   - Deterministic 20,000-iteration byte-mutation fuzz test (`fuzz_decode_replay_file_20k_never_panics`) over valid containers, re-checksummed mutated bodies, varint bombs, truncated slices, and random garbage: 0 panics.

2. **`crates/proto/src/replay_player.rs` (`pub mod replay_player;` in `crates/proto/src/lib.rs`)**
   - `KeyframeBudget` (`Desktop = 48 MiB`, `Phone = 16 MiB`, `CustomBytes(usize)`), `MIN_KEYFRAME_INTERVAL_TICKS = 300`, `estimated_keyframe_bytes(w, h)` matching the §7 S/M/L desktop/phone table, plus 2× adaptive keyframe thinning if a match exceeds its estimated duration (guaranteeing `keyframes.len() <= max_keyframes` and always keeping tick 0).
   - `ReplaySim: LockstepSim` trait implemented for `sim::Sim` and `proto::testkit::FakeSim`.
   - `ReplayPlayer<S>`:
     - Incremental `step_index(budget_ticks)` and `index_all()` driving the exact `Lockstep` reading rule, recording RAM-budgeted keyframes, deriving `MomentIndex` (`Knockout` from `Knockout`/`RingOut`, `UltimateCast` from `Cast { slot >= 5 }`, `Chain3Plus` from `>= 3` explosions in a turn, `MatchEnd` from `MatchEnded`) + `CastLogHighlight`s, and verifying settled `TurnHash`es (reporting `HashMismatch` cleanly without panicking).
     - `step_playback(ticks, events)` and `PlaybackSpeed` (`0.25×`–`4×`).
     - `seek(target_tick)` restoring the nearest keyframe `<= target_tick` (or stepping directly if already ahead of it) and fast-forwarding silently with byte-identical `state_hash` parity to straight forward playback.
     - `jump_to_moment(idx)` landing at `moment.tick.saturating_sub(120)`.
   - §10 version/content fallback: `check_compatibility`, `open_replay`, `OpenedReplay::Incompatible(Box<IncompatibleReplay>)` exposing advisory `summary()`, `seats()` builds, `blobs()`, and Neon's modal copy without constructing `Sim`.

3. **`crates/net/src/replay.rs` (`pub mod replay;` in `crates/net/src/lib.rs`)**
   - Re-exports `proto::replay_file::*` and `proto::replay_player::*`.
   - Defines `ReplayContentValidator` trait (same inversion-of-control pattern as `net::session::MatchFactory`) plus unified `validate_replay_file`, `validate_replay_file_with_tables`, and `validate_replay_file_structural` entry points.
   - Strict `#r=<id>&t=<tick>` share-link fragment formatter and parser (`format_replay_fragment`, `parse_replay_fragment`, §9).

## PM Integration Note (`content` wiring & `check-deps.sh`)

Per `scripts/check-deps.sh` and `docs/tech-architecture.md` §1, `crates/net/Cargo.toml` currently depends only on `proto` (and transport crates), not on `content` or `sim` (`net -> content` is disallowed by `scripts/check-deps.sh`). To keep zero `Cargo.toml` edits and `scripts/check-deps.sh` green, `net::replay::validate_replay_file` takes `&mut impl ReplayContentValidator` (identical to `net::session::MatchFactory`).

Callers linking `content` (`client`, `harness`, `ui`, or `relay` once `content` is added on `main`) wire it in ~20 lines:

```rust
pub struct ContentReplayValidator<'a>(pub &'a content::Tables);

impl net::replay::ReplayContentValidator for ContentReplayValidator<'_> {
    fn validate_level_blob(&mut self, _hash: &proto::BlobHash, bytes: &[u8]) -> Result<(), String> {
        let level = content::LevelData::from_blob(bytes).map_err(|e| format!("{e:?}"))?;
        if let Some(m) = level.cells.iter().find(|m| self.0.mat(**m).is_none()) {
            return Err(format!("unknown material {}", m.0));
        }
        let report = level.validate(self.0);
        if !report.ok() {
            return Err(format!("invalid level: {:?}", report.rules()));
        }
        Ok(())
    }

    fn validate_skin_blob(&mut self, _hash: &proto::BlobHash, bytes: &[u8]) -> Result<(), String> {
        let skin = content::Skin::from_canonical(bytes).map_err(|e| format!("{e:?}"))?;
        skin.validate().map_err(|e| format!("{e:?}"))
    }

    fn validate_seat_spellbook(&mut self, _seat: proto::SeatId, book: &sim::Spellbook) -> Result<(), String> {
        content::validate_spellbook(self.0, book).map_err(|e| format!("{e:?}"))
    }
}
```

At merge time, the PM may also replace `proto::replay_file::xxh3_64` with `xxhash_rust::xxh3::xxh3_64` if `xxhash-rust` is added to `crates/proto/Cargo.toml` and `scripts/check-deps.sh`.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` via `nix develop .#headless`.

- `cargo fmt --check -p proto -p net` → exit 0 (clean)
- `scripts/check-deps.sh` → `check-deps: ok (10 crates)`
- `cargo clippy -p proto -p net --all-targets -j 2 -- -D warnings` → exit 0 (0 warnings)
- `cargo nextest run -p proto -p net -j 2` → `Summary [ 0.387s] 78 tests run: 78 passed, 0 skipped`
  - Includes 10 new tests across `proto::replay_file`, `proto::replay_player`, and `net::replay`:
    - `xxh3_64_matches_sim_id_and_official_vectors` (cross-checked against `sim::sim_id` + 23 exact length-branch vectors `0..=4099`)
    - `round_trip_valid_rbrp`
    - `rejects_every_section_5_container_and_payload_error` (all 16 container, checksum, postcard, config, tick, moment, summary, blob, and seat error cases)
    - `fuzz_decode_replay_file_20k_never_panics` (20,000 deterministic byte-mutation iterations: 0 panics)
    - `rbrp_round_trip_real_sim_index_and_seek_exact_hash_parity` (real `sim::Sim` match recorded through `Lockstep`, encoded/decoded as `ARRP`, incrementally indexed with tight RAM budget + adaptive thinning, all 4 moment kinds `UltimateCast`/`Chain3Plus`/`Knockout`/`MatchEnd` derived, `jump_to_moment` lands at `tick.saturating_sub(120)`, forward/backward/resumed seeks match direct playback `state_hash` bit-for-bit)
    - `keyframe_budget_matches_section_7_table` (Desktop 48 MiB / Phone 16 MiB across S/L maps + 300-tick minimum interval)
    - `reports_hash_mismatch_without_panicking_and_handles_incompatible_version`
    - `playback_speed_ticks_per_frame`
    - `unified_validator_routes_level_skin_and_spellbooks`
    - `replay_fragment_round_trip_and_rejection`
