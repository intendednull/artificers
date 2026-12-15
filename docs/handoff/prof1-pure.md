# Prof-1-pure handoff: Portable `.artificers` Profile & Share Bundle Codec

Branch `prof1-pure` (branched from `sb0-contract`). Implements the pure, I/O-free `.artificers` profile & share-bundle codec, untrusted validation, and deterministic merge under `crates/content/src/profile/` per `docs/handoff/profiles-spec.md` (§1–§4, §6.1, §10.1–§10.2) and `docs/handoff/artificer-spec.md` (§12).

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

## Scope & Files Owned

- `crates/content/src/lib.rs`: added `pub mod profile;` (single line).
- `crates/content/src/profile/mod.rs`: public constants, §1 caps, §2.2 data model (`Profile` / `ProfileBody`, `Item`, `ItemKind`, `Provenance::{Gallery, Player}`, `FieldEntry`, `ContentStamp`), §2.3 field registry (`1..=5`), §2.4 `SyncedSettings` (strictly excluding device-local settings), §6.1 lifetime stats (`1..=5`, `StatKind::{Sum, Max}`) and all 10 honor-system Grimoire Feats (`ALL_FEATS`, `feat_meta`, `known_feat_bitmask`), zero PII.
- `crates/content/src/profile/codec.rs`: §2.1 `ARPF` binary container (`magic: ARPF`, `format: u16 = 1`, `flags: u16` with `0 = FLAG_PROFILE` / `1 = FLAG_BUNDLE`, `body_len: u32`, `postcard(ProfileBody)`, trailing `xxh3_64` LE; exact `20 + body_len <= 4 MiB`), canonical sorting, 180-day tombstone expiry on `encode`, bounded deserialization (`WireProfileBody`), `encode_bundle` (§10.1), `decode` (§3 steps 1–5), and §10.2 inline `#share=` base64url+deflate helpers (`encode_inline_share` / `decode_inline_share` with 8 192-char / 64 KiB inflate caps).
- `crates/content/src/profile/validate.rs`: §3 steps 4–5 per-entry validation, `ImportReport` (`kept`, `skipped`, `cleared_provenance`, `needs_attention`), spellbook/skin/map content validation against `&Tables`, §2.2 invalid-provenance clearing (keeping the item), §2.5 `content_hash` stamp-mismatch retention for profiles (while bundles drop invalid items per §10.1), and §3 future-clock clamp (`> now + 24 h → now`).
- `crates/content/src/profile/merge.rs`: §4 `Base`, `item_content_hash`, `field_content_hash`, `merge` (`MergeMode::Sync`) and `merge_with_mode` (`Sync` vs `FileImport`), `MergeReport`, conflict-copy naming (`"{name} (copy)"` safely bounded to 32 chars, preserving `provenance`), duplicate collapse (smallest id survives, others become tombstones with empty bytes and `provenance: None`), slot collision resolution, `Sum`/`Max` stat arithmetic, feat union (earliest `earned_ms`), and §10.1 `import_bundle` (items-only; never touches fields/settings/stats/feats).
- `crates/content/src/profile/xxh3.rs`: safe (`unsafe_code = "forbid"`) pure-Rust exact `XXH3_64` (default secret, seed 0), cross-checked against official vectors and workspace `xxhash-rust` (`sim::sim_id` and `Tables::compute_content_hash`).
- `crates/content/src/profile/tests.rs`: unit, boundary, error/skip-reason, merge-property, and 50 000-iteration deterministic mutation fuzz suite.

No other crates, `Cargo.toml`, `Cargo.lock`, or parallel-owned `crates/content/src/{share,skin,level,compile,schema,tests,ugc_tests}.rs` files were modified.

## Notes for PM & Subsequent `Prof-1` / `Codec-1` / `SB-1` Integration

1. **Zero-conflict parallel merge with `SB-1` and `Codec-1`:**
   - `validate.rs` validates spellbooks using `[SPELLBOOK_FORMAT (2)] ++ postcard(sim::Spellbook)` + `BOOK_NAME_MAX` + `validate_spellbook(tables, &book)`, matching `artificer-spec.md` §4 (`SB-1`'s `content::spellbook_bytes` / `spellbook_from_bytes`) byte-for-byte. After `SB-1` merges, `validate_spellbook_bytes` and `spellbook_item_bytes` can optionally delegate directly to `crate::share::{spellbook_from_bytes, spellbook_bytes}`.
   - `validate.rs` validates skins via `crate::skin::Skin::from_canonical` and `Skin::validate`, so when `Codec-1` upgrades `content::skin` to `SKIN_FORMAT = 2` (Wardrobe 4-layer indexed pixels), profile validation picks it up automatically. (Update the `valid_skin` helper in `profile/tests.rs` when `Skin::blank` / `PALETTE_LEN` changes in `Codec-1`.)
   - `validate.rs` validates maps via `crate::level::LevelData::from_blob`, `tables.mat(m).is_some()`, and `LevelData::validate(tables)`.
2. **Optional `xxhash-rust` dependency consolidation on `main`:**
   - Because `crates/content/Cargo.toml` is PM-owned and does not yet list `xxhash-rust.workspace = true`, `profile/xxh3.rs` implements exact `XXH3_64` in safe pure Rust. If the PM later adds `xxhash-rust.workspace = true` to `crates/content/Cargo.toml`, `profile/xxh3.rs` can be replaced with a 1-line delegation to `xxhash_rust::xxh3::xxh3_64` with zero wire-format change.
3. **Notes for `Prof-1` storage & UI unit (`crates/ui` / `crates/client`):**
   - `SyncedSettings` lives in `content::profile::SyncedSettings` so `content::profile::decode` can validate field key `2` without depending on `ui`; `crates/ui/src/docs.rs` can re-export `content::profile::SyncedSettings` directly when splitting `Settings`.
   - `merge`, `merge_with_mode(..., MergeMode::FileImport, ...)`, and `import_bundle` are already implemented and tested in `content::profile` (ready for `ui::profile` to re-export or wrap directly, keeping `Prof-1` UI/storage wiring thin).
   - `PROFILE_HASH_DOMAIN` (`"artificers-profile-v1"`) is exported for `Prof-2`'s `SHA-256("artificers-profile-v1" || 0x00 || key_bytes)` object id derivation.
   - `decode` returns `(Decoded, ImportReport)`; callers must explicitly require `Decoded::Profile` (for browser store / profile file / cloud sync) or `Decoded::Bundle` (for `#share=`, `#s=`, shared file, party shelf, and `POST /api/share`). For `Share-3` relay uploads (§10.3), require `Decoded::Bundle(_)` with `report.skipped.is_empty() && report.cleared_provenance.is_empty()`.

## Verification

Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)`.

Commands run inside `nix develop .#headless` (`-j 2`, `nice -n 15`, `CARGO_TARGET_DIR` outside the worktree):

- `cargo fmt --all --check` → exit 0.
- `scripts/check-deps.sh` → `check-deps: ok (10 crates)` (exit 0).
- `cargo clippy -p content --all-targets -- -D warnings` → exit 0 (0 warnings).
- `cargo nextest run -p content -j 2` → exit 0 (all 64 unit tests pass: 50 existing + 14 new `profile::tests::*`).
- `cargo test -p content --lib` → `test result: ok. 64 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.37s`.
- `cargo test --doc -p content -j 2` → `test result: ok. 1 passed; 0 failed; 0 ignored`.

New test coverage in `crates/content/src/profile/tests.rs`:
- `xxh3_64_matches_official_vectors_and_workspace_xxhash_rust` (official vectors + direct cross-checks against `sim::sim_id` and `Tables::compute_content_hash` across all length tiers including multi-block >5 KiB).
- `full_profile_round_trip_canonical_and_accessors` (all 3 `ItemKind`s, tombstones, fields 1..=5 + unknown field 99, stats 1..=5 + unknown stat 999, all 10 Grimoire Feats + unknown feat 777, `Provenance::{Gallery, Player}`, canonical byte stability).
- `bundle_and_inline_share_round_trip` & `inline_share_rejects_oversized_and_zip_bomb` (`FLAG_BUNDLE`, inline `#share=` base64url+deflate round-trip, full-profile refusal, 8 192-char cap, 64 KiB deflate bomb cap).
- `cap_boundaries_exact_and_overflow` & `tombstone_180_day_expiry_at_encode_time` (exact §1 caps simultaneously: 128 books, 64 skins, 64 maps, 512 tombstones, 32 fields, 256 stats, 256 feats; cap+1 rejections on both `encode` and `decode`; 4 MiB container cap; 180-day tombstone expiry).
- `every_profile_error_variant_has_hand_written_case` & `per_entry_skip_reasons_provenance_clearing_stamp_mismatch_and_clock_clamp` (every `ProfileError` variant, every `SkipReason` variant, §2.2 provenance clearing, §2.5 stamp-mismatch `needs_attention` retention on profiles vs drop on bundles, §3 >24 h future-clock clamping).
- `merge_table_all_rows_stats_feats_slots_and_dedup`, `file_import_keeps_local_fields_and_skips_incoming_over_cap`, `import_bundle_leaves_stats_feats_settings_untouched_and_dedups`, & `merge_commutativity_and_no_live_bytes_lost_property` (200 seeded random pairs proving commutativity, idempotence, and zero live-bytes loss).
- `deterministic_mutation_fuzz_50000_iterations` (exhaustive truncation at every byte offset of valid profiles and bundles + 50 000 deterministic seeded mutations including re-signed postcard/varint/header/slice/garbage/inline-share mutations; 0 panics, strict re-encode/decode stability on every accepted output).
- `builtin_starter_spellbooks_round_trip_in_profile`.
