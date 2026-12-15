# Handoff: License Audit & Rule 10 Publishability Inventory (`License-Audit-1`)

> Historical record. Preview hostnames use reserved example domains.

Author: License-Audit-1 (Gemini 4 Neon).  
Branch: `license-audit1` · Toolchain: `rustc 1.97.1 (8bab26f4f 2026-07-14)` · Scope: `AGENTS.md` Rule 10 & `docs/handoff/native-spec.md` §3.3, §7.

## 1. Executive Verdict

- **Cargo dependencies (`Cargo.lock`):** **643 / 643** external crates resolved across all workspace features (`cargo metadata --format-version 1 --locked --all-features`) are **100% permissive**.
  - **0** missing `license` fields.
  - **0** mandatory copyleft (`GPL`, `AGPL`, `LGPL`, `EPL`, `CDDL`, `SSPL`) crates.
  - **0** weak-copyleft (`MPL-2.0`) crates (matching `native-spec.md` §3.3).
  - **2** disjunctive permissive-OR-copyleft crates (`r-efi 5.3.0` and `r-efi 7.2.0`: `MIT OR Apache-2.0 OR LGPL-2.1-or-later`), where we elect `MIT OR Apache-2.0` — and `r-efi` is UEFI-target-only (not compiled into web `wasm32`, Linux, macOS, or Windows builds).
- **Bundled assets:** All 3 fonts (2 repo-bundled + 1 Bevy-embedded `FiraMono-subset.ttf`, all `OFL-1.1`), all 19 streamed `.m4a` music tracks (`ACE-Music-V1-Flash`, ACE Music v1 Flash Community License output terms), and all first-party maps/shaders/procedural assets are verified and documented in [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md).
- **Rule 10 strict repo hygiene:** **PASS** — `0` tracked `/home/`, `/storage/`, or `/Users/` local paths; `0` tracked PNGs outside the 2 intentional first-party starter maps in `content/levels/`; `0` private LAN / Tailscale CGNAT IPs; `0` committed tokens/secrets; `0` legacy `preview-one.example` strings in `content/`, `web/`, `deploy/`, `.github/`, or `scripts/`.
- **Rule 10 legacy advisories logged for PM cleanup:** `33` pre-existing `preview-one.example` references (`4` in `crates/net/src/http_native.rs` unit tests + `29` in historical docs) and `4` non-RFC-5737 IPv4 literals in historical docs / a comment (exact file + line numbers in §5).

## 2. Deliverables

| File | Purpose |
| :--- | :--- |
| [`scripts/license-audit.sh`](../../scripts/license-audit.sh) | Reproducible, zero-new-dependency (`cargo` + `jq` from `nix develop .#headless`) SPDX 2.3 Boolean license evaluator, asset provenance verifier, `THIRD_PARTY_NOTICES.md` generator/drift checker, and Rule 10 hygiene auditor (`--check`, `--generate`, `--summary`, `--hygiene-report`). |
| [`THIRD_PARTY_NOTICES.md`](../../THIRD_PARTY_NOTICES.md) | Canonical top-level notices covering Project License (§1), Bundled Assets & Provenance (§2: fonts, 19 music tracks with model & license terms, first-party assets), and all 643 `Cargo.lock` crates (§3). |
| [`docs/handoff/license-audit.md`](license-audit.md) | This audit report and handoff for Project Lead / PM / `Nat-4`. |

## 3. Cargo Dependency License Inventory (`Cargo.lock`)

### 3.1 Critical Discovery: `--all-features` Coverage Gap

Running `cargo metadata --format-version 1 --locked` **without `--all-features`** resolves only **603** external packages, omitting **40** locked crates behind optional features (`net/wss`, `client/dynamic_linking`, etc.) — including `aws-lc-rs`, `aws-lc-sys`, `rustls`, `ring`, `webpki-roots`, `webpki-root-certs`, and `reqwest`.

- `scripts/license-audit.sh` runs `cargo metadata --format-version 1 --locked --all-features` and explicitly asserts that the resolved external package count equals the `^source = ` package count in `Cargo.lock` (`643 == 643`).
- **Action for PM / `Nat-4`:** `scripts/third-party-notices.sh` (used by `.github/workflows/native.yml:146`) currently calls `cargo metadata --format-version 1 --locked` without `--all-features` and omits bundled font/music notices. Consider shipping `THIRD_PARTY_NOTICES.md` (verified by `scripts/license-audit.sh --check`) directly in release archives, or updating `scripts/third-party-notices.sh` to invoke `scripts/license-audit.sh --generate`.

### 3.2 Complete SPDX Expression Breakdown (643 Crates)

| Count | SPDX Expression | Audit Classification |
| ---: | :--- | :--- |
| 346 | `MIT OR Apache-2.0` | Permissive |
| 110 | `MIT` | Permissive |
| 43 | `Apache-2.0 OR MIT` | Permissive |
| 22 | `Unicode-3.0` | Permissive |
| 21 | `MIT/Apache-2.0` | Permissive |
| 14 | `Apache-2.0` | Permissive |
| 14 | `Zlib OR Apache-2.0 OR MIT` | Permissive |
| 7 | `Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT` | Permissive |
| 7 | `Zlib` | Permissive |
| 5 | `MIT OR Apache-2.0 OR Zlib` | Permissive |
| 5 | `Unlicense OR MIT` | Permissive |
| 4 | `Apache-2.0/MIT` | Permissive |
| 4 | `BSD-3-Clause` | Permissive |
| 3 | `Apache-2.0 OR ISC OR MIT` | Permissive |
| 3 | `BSL-1.0` | Permissive |
| 3 | `CDLA-Permissive-2.0` | Permissive |
| 3 | `ISC` | Permissive |
| 3 | `MIT-0` | Permissive |
| 2 | `BSD-2-Clause OR Apache-2.0 OR MIT` | Permissive |
| 2 | `BSD-3-Clause OR Apache-2.0` | Permissive |
| 2 | `BSD-3-Clause OR MIT OR Apache-2.0` | Permissive |
| 2 | `CC0-1.0 OR MIT-0 OR Apache-2.0` | Permissive |
| 2 | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | Permissive (elect `MIT OR Apache-2.0`) |
| 2 | `MIT OR Zlib OR Apache-2.0` | Permissive |
| 2 | `Unlicense/MIT` | Permissive |
| 1 | `(MIT OR Apache-2.0) AND Unicode-3.0` | Permissive |
| 1 | `0BSD OR MIT OR Apache-2.0` | Permissive |
| 1 | `Apache-2.0 / MIT` | Permissive |
| 1 | `Apache-2.0 AND ISC` | Permissive |
| 1 | `Apache-2.0 AND MIT` | Permissive |
| 1 | `BSD-2-Clause` | Permissive |
| 1 | `BSD-2-Clause OR MIT OR Apache-2.0` | Permissive |
| 1 | `CC0-1.0 OR Apache-2.0 OR Apache-2.0 WITH LLVM-exception` | Permissive |
| 1 | `ISC AND (Apache-2.0 OR ISC)` | Permissive |
| 1 | `ISC AND (Apache-2.0 OR ISC) AND Apache-2.0 AND MIT AND BSD-3-Clause AND (Apache-2.0 OR ISC OR MIT) AND (Apache-2.0 OR ISC OR MIT-0)` | Permissive |
| 1 | `MIT AND BSD-3-Clause` | Permissive |
| 1 | `Zlib AND (MIT OR Apache-2.0)` | Permissive |
| **643** | **Total** | **0 missing, 0 MPL-2.0, 0 forbidden** |

### 3.3 Notable Crates & Target Reachability

| Crate(s) | License | Reachability / Shipping Target | Notes |
| :--- | :--- | :--- | :--- |
| `r-efi` `5.3.0`, `7.2.0` | `MIT OR Apache-2.0 OR LGPL-2.1-or-later` | UEFI-target-only (`getrandom` cfg edge); **not** in `wasm32`, Linux, macOS, or Windows builds | Disjunctive `OR`; `MIT OR Apache-2.0` elected. |
| `aws-lc-rs` `1.19.0`, `aws-lc-sys` `0.47.0` | `ISC AND (Apache-2.0 OR ISC)` (+ `MIT`/`BSD-3-Clause`/`MIT-0`) | Native `harness` (`reqwest`) and `net/wss` (planned for native `client` in `Nat-1`); **not** in `wasm32` or `relay` | All conjunctive terms are permissive; no OpenSSL license clause in `0.47.0`. |
| `ring` `0.17.14` | `Apache-2.0 AND ISC` | Non-Linux target edge via `rustls` / `reqwest` (`harness`); **not** in `wasm32`, Linux `client`, or `relay` | Both conjunctive licenses permissive. |
| `webpki-roots` `0.26.11`/`1.0.12`, `webpki-root-certs` `1.0.12` | `CDLA-Permissive-2.0` | Native `net/wss` & `harness`; **not** in `wasm32` or `relay` | Linux Foundation Community Data License Agreement Permissive 2.0 (Mozilla CA root bundle). |
| `ogg` `0.8.0`, `lewton` `0.10.2`, `tiny-skia` `0.11.4`, `libloading` `0.8.9`, `arrayref` `0.3.9` | `BSD-3-Clause`, `MIT OR Apache-2.0`, `ISC`, `BSD-2-Clause` | Native desktop `client` only (`bevy_audio`/`vorbis`, windowing); **not** in `wasm32` | Confirms `native-spec.md` §3.3 (OGG Vorbis via `lewton`/`ogg`, zero MPL-2.0 AAC decoders). |
| `clipboard-win` `5.5.0` | `BSL-1.0` | Windows native `client` only (`arboard`) | Boost Software License 1.0 (permissive). |
| `matchit` `0.8.4` | `MIT AND BSD-3-Clause` | `relay` server only (`axum`) | Both conjunctive licenses permissive. |
| `xxhash-rust` `0.8.21`, `subtle` `2.6.1`, `dpi` `0.1.2`, `encase` `0.12.1`, `blake3` `1.8.9`, `adler2` `2.0.1`, `unicode-ident` `1.0.27` | `BSL-1.0`, `BSD-3-Clause`, `Apache-2.0 AND MIT`, `MIT-0`, `CC0-1.0 OR ...`, `0BSD OR ...`, `... AND Unicode-3.0` | Shipped in both `wasm32` and native `client` (and core crates) | All permissive; standard notice retention satisfied by `THIRD_PARTY_NOTICES.md`. |

## 4. Bundled Asset & Provenance Verification

1. **Fonts (3 total, all `OFL-1.1`):**
   - `content/fonts/Jacquard12-Regular.ttf` — embedded via `include_bytes!` in `crates/client/src/fonts.rs`; sibling license text verified at `content/fonts/Jacquard12-OFL.txt` (Copyright 2023 The Soft Type Project Authors).
   - `content/fonts/PixelifySans-Variable.ttf` — embedded via `include_bytes!` in `crates/client/src/fonts.rs`; sibling license text verified at `content/fonts/PixelifySans-OFL.txt` (Copyright 2021 The Pixelify Sans Project Authors).
   - `FiraMono-subset.ttf` — embedded via `bevy_text 0.20.1` (`default_font` feature in `crates/client/Cargo.toml:34`, used as `Theme::mono` in `crates/client/src/ui_view/theme.rs`). Verified from embedded TTF `name` table: *Fira Mono Medium* (`3.206;CTDB;FiraMono-Medium`), Digitized data copyright © 2012–2015 The Mozilla Foundation and Telefonica S.A. (Carrois Corporate GbR & Edenspiekermann AG), `OFL-1.1`.
   - **Note for PM:** `README.md` currently documents `Jacquard 12` and `Pixelify Sans`, and could mention Bevy's embedded `FiraMono-subset.ttf` + link to `THIRD_PARTY_NOTICES.md` during the `SB-3` README rename pass.
2. **Streamed Soundtrack (`web/music/`):**
   - **19 `.m4a` tracks** (40,210,245 bytes total across `menu` [4], `match` [3], `sudden_death` [2], `victory` [2], `defeat` [4], `crafting` [2], `exploration` [2]).
   - Exact 1:1 match verified by `scripts/license-audit.sh --check` across tracked `web/music/*.m4a`, `web/music/manifest.json`, and `web/music/CREDITS.md`.
   - Source model: `ACE-Music-V1-Flash` (`ace_music_v1_flash`, Q8_0 GGUF, TimeDomain, Inc.). Only pre-rendered audio `Outputs` are distributed (no weights). Output terms under the ACE Music v1 Flash Community License Agreement (Sections 1.5, 5.1, 5.3 anti-AI-training/distillation restriction, 6.2 & Exhibit A AUP) are explicitly carried into `THIRD_PARTY_NOTICES.md` §2.2.
3. **First-party binary / media assets (0 third-party images/icons/SFX):**
   - `content/levels/drowned_apothecary.png` and `content/levels/gallows_bridges.png` (first-party starter arena maps, `MIT OR Apache-2.0`).
   - All UI icons, wizard/artificer sprites, audio SFX patches (`content/audio.ron`), and shaders (`crates/client/src/*.wesl`) are first-party Artificers works.

## 5. Rule 10 Repo Hygiene Scan Summary

### 5.1 Strict Checks (Enforced as Hard Failures in `--check`)

| Check | Result |
| :--- | :--- |
| Absolute local paths (`/home/<user>`, `/storage/<path>`, `/Users/<user>`) | **0 hits (PASS)** |
| Tracked `*.png` outside intentional starter maps (`content/levels/*.png`) | **0 hits (PASS)** |
| Private LAN / Tailscale CGNAT IPs (`10/8`, `172.16/12`, `192.168/16`, `100.64/10`) | **0 hits (PASS)** |
| Stale `preview-one.example` in `content/`, `web/`, `deploy/`, `.github/`, `scripts/` | **0 hits (PASS)** |
| Hardcoded Fly/GitHub/API tokens | **0 hits (PASS)** (all `FLY_API_TOKEN` uses read from `$TOKEN_PATH` / `$token_path`) |

### 5.2 Pre-Existing Advisory Findings (For PM Cleanup)

These pre-existing items are reported as non-fatal advisories in `--check` and itemized by `--hygiene-report`:

1. **Legacy `preview-one.example` in Rust test fixture (4 lines — easy cleanup in `SB-3`):**
   - `crates/net/src/http_native.rs:248, 252, 254, 267` (unit tests still use `https://preview-one.example/api/rooms`; `crates/harness/src/join.rs` was already migrated in `SB-2`).
2. **Legacy `preview-one.example` in historical docs (29 lines across 9 files):**
   - `docs/deploy/fly-spike-results.md:3, 33, 34, 41`
   - `docs/handoff/f1.md:37, 116`
   - `docs/handoff/playtest-iter-1.md:4`
   - `docs/handoff/pm.md:127, 145, 146`
   - `docs/handoff/profiles-spec.md:17`
   - `docs/handoff/sb2.md:26`
   - `docs/lead-handoff.md:12, 19, 31, 64`
   - `docs/playtest/qa-report-4.md:30, 42, 53, 55, 58, 76`
   - `docs/status.md:98, 190, 226, 235, 238, 262, 290`
3. **Non-RFC-5737 IPv4 literals in historical docs & comment (4 lines across 3 files):**
   - `docs/deploy/fly-spike-results.md:24, 33` (shared Fly IPv4 `66.241.124.17` and IPv6 `2a09:8280:1::24e:b15:0` from initial preview deploy spike)
   - `docs/status.md:230` (same shared Fly IPv4 `66.241.124.17`)
   - `scripts/ui-walk.mjs:62` (comment example `"MAP <app>.fly.dev 1.2.3.4"` — can switch to RFC 5737 `203.0.113.1`)

## 6. Verification Commands & Output

```bash
bash -n scripts/license-audit.sh
# (exit 0)

nix develop .#headless --command scripts/license-audit.sh --check
```

Output:
```text
license-audit: INFO: permissive option elected over copyleft alternative: r-efi 5.3.0 (MIT OR Apache-2.0 OR LGPL-2.1-or-later)
license-audit: INFO: permissive option elected over copyleft alternative: r-efi 7.2.0 (MIT OR Apache-2.0 OR LGPL-2.1-or-later)
license-audit: crates ok (643/643 Cargo.lock crates: 641 permissive, 2 permissive-OR-copyleft, 0 weak-copyleft MPL-2.0 warnings, 0 missing, 0 forbidden)
license-audit: assets ok (2 repo fonts + 1 embedded Bevy FiraMono, 19 music tracks verified against manifest.json & CREDITS.md)
license-audit: THIRD_PARTY_NOTICES.md ok (0 drift)
license-audit: NOTE (Rule 10 advisory): 33 legacy preview-one.example reference(s) in crates/ & historical docs/ (run --hygiene-report for details)
license-audit: NOTE (Rule 10 advisory): 4 non-RFC-5737 IPv4 literal(s) in historical docs/comments (run --hygiene-report for details)
license-audit: hygiene ok (0 local paths, 0 unexpected PNGs, 0 private IPs, 0 runtime stale domains)
license-audit: ALL CHECKS PASSED
```

SPDX Boolean parser negative/edge-case verification (`jq` test harness against `JQ_SPDX_LIB` from `scripts/license-audit.sh`):
- **16 / 16 pass** covering `MIT`, `MIT OR Apache-2.0`, `MIT/Apache-2.0`, `MIT OR Apache-2.0 OR LGPL-2.1-or-later`, `Apache-2.0 WITH LLVM-exception`, `aws-lc-sys`'s 7-clause conjunctive/parenthesized expression, `MPL-2.0` (`weak_copyleft_mpl`), `MIT AND MPL-2.0` (`weak_copyleft_mpl`), `MIT OR MPL-2.0` (`permissive_disjunctive_copyleft`), `GPL-3.0-only` (`forbidden`), `MIT AND GPL-3.0-only` (`forbidden`), `AGPL-3.0-or-later` (`forbidden`), `LGPL-2.1-only` (`forbidden`), `UNKNOWN-1.0` (`forbidden`), malformed `(MIT OR` (`forbidden`), and `null` (`missing`).

## 7. Recommendations / Decisions Needed (PM / Lead)

1. **Wire into `scripts/ci.sh`:** Add `scripts/license-audit.sh --check` as a fast (~1 s, zero-compile) gate in `scripts/ci.sh` once merged to `main` so future `Cargo.lock` or asset additions cannot drift `THIRD_PARTY_NOTICES.md` or introduce copyleft/unknown licenses.
2. **Release archive notices (`Nat-4` / `.github/workflows/native.yml`):** Replace or back `scripts/third-party-notices.sh` with `THIRD_PARTY_NOTICES.md` (or `scripts/license-audit.sh --generate`) so native release archives include all 643 locked crates (`--all-features`) plus the `OFL-1.1` font and `ACE-Music-V1-Flash` audio notices.
3. **Optional `SB-3` cleanup:** Update the 4 test fixture URLs in `crates/net/src/http_native.rs:248-267` to `preview-two.example`, switch `scripts/ui-walk.mjs:62`'s example IP to `203.0.113.1`, and link `THIRD_PARTY_NOTICES.md` + `FiraMono-subset.ttf` in `README.md`.
