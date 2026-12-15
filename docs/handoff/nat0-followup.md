# Handoff: Nat-0 Follow-Up — Linux & macOS Release Dry-Run Fixes & Full `THIRD_PARTY_NOTICES.md` Wiring

> This earlier build report uses the current artifact names for reference. Its measurements apply to the original build.

Author: Fix-Nat0-Workflow (Gemini 4 Neon), 2026-12-13.  
Branch: `fix-nat0-workflow` (stacked off `license-audit1` `d1bb624`).  
Specs: `docs/handoff/native-spec.md` §7, `docs/handoff/nat0.md`, `docs/handoff/license-audit.md`.

## 1. Root-Cause Audit of Real GitHub Actions Dry-Run (`48981800872`)

Inspecting the actual GitHub Actions dry-run of `.github/workflows/native.yml` on `main` (`bdd4e6e`, run `48981800872`, 2026-12-12) revealed the exact two blockers — while confirming that `windows-2022` and `macos-15-intel` already built, verified `aws-lc-rs`, passed the determinism gate, and packaged cleanly:

| Matrix Target | Runner in Run `48981800872` | Dry-Run Outcome | Root Cause / Details |
| :--- | :--- | :--- | :--- |
| `x86_64-unknown-linux-gnu` | `ubuntu-22.04` | **FAILED** (`exit 101`) | `.cargo/config.toml` sets `target.x86_64-unknown-linux-gnu.rustflags = ["-C", "link-arg=-fuse-ld=mold"]`. Setting `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS: ''` did **not** override it because Cargo merges `target.<triple>.rustflags` arrays across config layers (confirmed empirically with `cargo check -v`). `cc` received `-fuse-ld=mold` and failed with `collect2: fatal error: cannot find 'ld'`. |
| `aarch64-apple-darwin` | `macos-14` | **CANCELLED** (0 steps) | Annotation: `"The configuration 'macos-14-arm64-us-default' is not supported"`. GitHub Actions retired `macos-14` on 2026-11-02; the active standard Apple Silicon runner label is `macos-15`. |
| `x86_64-apple-darwin` | `macos-15-intel` | **PASSED** (29m) | `artificers-cli` determinism gate, `net --features wss` (`aws-lc-rs` 1.19.0 / `aws-lc-sys` 0.47.0), `client --profile dist` (`69,962,692` B), ad-hoc signed `Artificers.app`, `.zip` (`24,361,039` B) all succeeded. |
| `x86_64-pc-windows-msvc` | `windows-2022` | **PASSED** (22m) | `artificers-cli` determinism gate, `net --features wss` (`aws-lc-rs` / `aws-lc-sys` via preinstalled CMake), `client --profile dist` (`74,854,400` B), `.zip` (`23,605,374` B) all succeeded. |

### Additional Workflow & Notices Issues Caught in Audit

1. **Incomplete notices in release archives (`License-Audit-1` gap):**
   - `scripts/third-party-notices.sh` previously ran `cargo metadata --format-version 1 --locked` without `--all-features`, omitting 40 locked crates (`aws-lc-rs`, `aws-lc-sys`, `rustls`, `ring`, `webpki-roots`, `reqwest`, etc.) and omitting all bundled `OFL-1.1` font and `ACE-Music-V1-Flash` soundtrack notices.
   - `native.yml` packaged `THIRD-PARTY-NOTICES.txt` instead of the audited canonical `THIRD_PARTY_NOTICES.md`.
2. **`jq 1.6` incompatibility on `ubuntu-22.04` for `scripts/license-audit.sh --check`:**
   - `ubuntu-22.04` ships `jq 1.6`, whereas `scripts/license-audit.sh`'s `JQ_SPDX_LIB` uses negative array index assignment (`.out[-1] = ...`), which requires `jq 1.7+` (`--generate` does not invoke `JQ_SPDX_LIB` and works on `jq 1.6`).
   - Running the dedicated `license-audit` job on `ubuntu-24.04` (`jq 1.7.1`) runs the full `--check` gate reliably without touching `scripts/license-audit.sh` outside this unit's ownership. *(Follow-up advisory for PM: switching `.out[-1] = ...` to `.out[.out | length - 1] = ...` in `scripts/license-audit.sh:86` will also make `--check` compatible with `jq 1.6`.)*
3. **Node.js 20 deprecation warnings on GitHub Actions:**
   - Run `48981800872` emitted deprecation warnings for `actions/checkout@v4.4.0` and `actions/upload-artifact@v4.6.2` (forced onto Node 24). All third-party actions are now updated to verified Node 24 releases pinned by full commit SHA.
4. **Cross-platform packaging, permissions, and locale polish:**
   - Windows `jq.exe` emits CRLF (`\r\n`); normalizing with `tr -d '\r'` in `scripts/third-party-notices.sh` guarantees LF output matching Linux, macOS, and committed `THIRD_PARTY_NOTICES.md` byte-for-byte.
   - Dry-run tarball inspection caught `mktemp`'s default `0600` file mode leaking onto `THIRD_PARTY_NOTICES.md`; `chmod 0644 "$tmp"` before `mv` ensures `-rw-r--r--` permissions matching `LICENSE-MIT` and `LICENSE-APACHE`.
   - `LC_ALL=C` in the determinism gate guarantees identical `tests/replays/*.json` glob ordering across locales on all 4 targets.
   - macOS packaging now runs `plutil -lint "$app/Contents/Info.plist"` and `codesign --verify --deep --strict --verbose=2 "$app"` before `ditto`, and strips BSD `wc -c` leading whitespace.

## 2. Changes Made

| File | Summary |
| :--- | :--- |
| `.github/workflows/native.yml` | - **Linux linker fix:** Replaced broken `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS: ''` with `CARGO_ENCODED_RUSTFLAGS: ''` + `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER: cc` in `build` job `env:` (top Cargo precedence; lets `cc` link with rustc's bundled `lld` on `ubuntu-22.04` while keeping glibc 2.35 reach).<br>- **macOS arm64 runner fix:** Changed `aarch64-apple-darwin` runner from retired `macos-14` to `macos-15`.<br>- **macOS bundle verification:** Added `plutil -lint` and `codesign --verify --deep --strict --verbose=2` on `Artificers.app`.<br>- **Full license audit & archive notices:** Added `license-audit` job on `ubuntu-24.04` (`jq 1.7.1`) running `bash scripts/license-audit.sh --check`, gating `verify-and-checksum` (`needs: [license-audit, build]`). Every target packages `$stage/THIRD_PARTY_NOTICES.md` via `scripts/third-party-notices.sh` and asserts 0 drift against committed `THIRD_PARTY_NOTICES.md`.<br>- **Determinism & toolchain hardening:** Added `export LC_ALL=C` in determinism gate, `rustup target add "$TARGET"`, and `ARTIFICERS_NO_AUDIO: '1'` preserved globally.<br>- **Node 24 SHA-pinned actions & least-privilege permissions:** Updated `actions/checkout` (`v7.0.1`, `3d3c42e5aac5ba805825da76410c181273ba90b1`), `actions/upload-artifact` (`v7.0.2`, `cf430e030ddbb5b0abf93d22962f4752f3646cd9`), `actions/download-artifact` (`v8.0.2`, `9000827ccba6bdab643e8b6fd33ac0654aef8333`), kept `Swatinem/rust-cache` (`v2.9.3`, `d1527c8f67ef9af357290475d4af4b0fab8f12e0`). Workflow `permissions: contents: read`; `contents: write` only on `publish` (runs only on pushed `v*` tags). |
| `scripts/third-party-notices.sh` | Delegates to `scripts/license-audit.sh --generate` (`--all-features`, 643 `Cargo.lock` crates + `OFL-1.1` fonts + 19 `ACE-Music-V1-Flash` tracks), normalizes CRLF → LF (`tr -d '\r'`), resolves relative output paths cleanly, defaults to `THIRD_PARTY_NOTICES.md`, sets `chmod 0644`, and writes atomically with a non-empty guard. |

## 3. Static & Local Verification

- `bash -n scripts/third-party-notices.sh && bash -n scripts/license-audit.sh`: exit `0`
- `actionlint .github/workflows/native.yml`: exit `0` (0 errors, 0 warnings)
- Python `yaml.safe_load(".github/workflows/native.yml")`: exit `0`
  - `jobs: ['license-audit', 'build', 'verify-and-checksum', 'publish']`
  - `permissions: {'contents': 'read'}`
  - `matrix: [('x86_64-unknown-linux-gnu', 'ubuntu-22.04'), ('x86_64-pc-windows-msvc', 'windows-2022'), ('aarch64-apple-darwin', 'macos-15'), ('x86_64-apple-darwin', 'macos-15-intel')]`
- `nix develop .#headless --command scripts/license-audit.sh --check`: `ALL CHECKS PASSED` (`643/643` crates, `assets ok`, `THIRD_PARTY_NOTICES.md ok (0 drift)`, `hygiene ok`)
- `scripts/third-party-notices.sh "$tmp/THIRD_PARTY_NOTICES.md"` + `diff -u THIRD_PARTY_NOTICES.md`: exit `0` (`727` lines, `64,147` bytes, 0 drift)
- Cargo rustflags precedence test (`cargo check -p proto --target x86_64-unknown-linux-gnu -v`):
  - `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS=""`: still emitted `-C link-arg=-fuse-ld=mold`
  - `--config 'target.x86_64-unknown-linux-gnu.rustflags=[]'`: still emitted `-C link-arg=-fuse-ld=mold`
  - `CARGO_ENCODED_RUSTFLAGS=""`: **0** `-C link-arg=-fuse-ld=mold`, clean `-C linker=cc`

## 4. Fly Sprite Linux Release Dry-Run (`fix-nat0-gate`)

Executed on a Fly Sprite (`--backend sprite --job fix-nat0-gate --count 1 --needs nix --ttl 90m`) inside `nix develop` with `CARGO_BUILD_JOBS=4 CI_JOBS=4 ARTIFICERS_NO_AUDIO=1 CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc CARGO_ENCODED_RUSTFLAGS="" LC_ALL=C` (`rustc 1.97.1 (8bab26f4f 2026-07-14)`):

1. **License audit:** `bash scripts/license-audit.sh --check` → `ALL CHECKS PASSED` (`643/643` crates, `0` drift).
2. **Determinism gate (`artificers-cli`, `--profile dist`, `CARGO_ENCODED_RUSTFLAGS=""`):**
   - Built & linked cleanly with `-C linker=cc` (`34.54s` cold); verified **zero** `-fuse-ld=mold` in verbose `rustc` invocations.
   - `artificers-cli version`: `sim_version 14 proto_version 4 target native`
   - `artificers-cli replay verify tests/replays/*.json`:
     - `pass tests/replays/ignis_v_volta_apothecary.json (90 samples)`
     - `pass tests/replays/vial_v_ignis_gallows.json (81 samples)`
     - `pass tests/replays/volta_v_vial_v_ignis_apothecary.json (100 samples)`
   - Hash trail (seeds `1`, `7`, `42` × 1200 ticks/60 + all 3 golden replay trails): `337` lines, sha256 `dccc431276d4c812186efacfea3bd704d8540d7c1b05f236239509be4b306ca1`.
3. **`net/wss` (`aws-lc-rs`) target check:**
   - `cargo check --locked -p net --features wss --target x86_64-unknown-linux-gnu` → `Finished 'dev' profile in 1m 02s`.
4. **Native `client` (`--profile dist`):**
   - `cargo build --locked --profile dist -p client --target x86_64-unknown-linux-gnu` → `Finished 'dist' profile [optimized] in 8m 47s`.
   - Stripped ELF binary size: `92,664,144` bytes (`88.4 MiB`, now includes `Nat-2` native synth + `SB-1..5` + `Juice` + `Keys` + `P0B`).
5. **Release archive & `SHA256SUMS.txt` verification (after `chmod 0644` fix):**
   - Archive size: `28,501,487` bytes (`27.2 MiB`), `THIRD_PARTY_NOTICES.md` 0-drift verified against committed file.
   - Tarball listing (`tar -tzvf`):
     ```text
     drwxr-xr-x sprite/sprite        0 artificers-dryrun-check-linux-x86_64/
     -rw-r--r-- sprite/sprite    64147 artificers-dryrun-check-linux-x86_64/THIRD_PARTY_NOTICES.md
     -rw-r--r-- sprite/sprite     1071 artificers-dryrun-check-linux-x86_64/LICENSE-MIT
     -rwxr-xr-x sprite/sprite 92664144 artificers-dryrun-check-linux-x86_64/artificers
     -rw-r--r-- sprite/sprite     9723 artificers-dryrun-check-linux-x86_64/LICENSE-APACHE
     ```
   - `sha256sum -c SHA256SUMS.txt`: `OK` (`5020d8c696ea0be9ad89bc6ce4f92ad4587a8aa6f2a2f84d61a00fe711c1c1ef`).
   - Extracted archive notices check: verified 643 crates + `OFL-1.1` fonts + `ACE-Music-V1-Flash` soundtrack terms present.
   - Extracted `artificers --no-audio --headless --bench --secs 1`: executes ELF binary, respects silent mode (zero audio device opened), exits cleanly at Bevy wgpu GPU-adapter check on headless Sprite with no Vulkan ICD (note: `client` CLI `--help` early-exit flag is scoped to `Nat-1`).
6. **Sprite teardown:** `fly-dispatch compute down --backend sprite --job fix-nat0-gate --json` → `released: 1`, `keeper_cancelled: true`; confirmed `0` matches in `fly-dispatch compute ls --json`.

## 5. Follow-Up Advisories (Outside Ownership)

- **PM / `scripts/license-audit.sh:86`:** Replace `.out[-1] = (.out[-1] + " WITH " + $tok)` with `.out[.out | length - 1] = (.out[-1] + " WITH " + $tok)` so `scripts/license-audit.sh --check` also runs on older `jq 1.6` environments (`ubuntu-22.04`).
- **PM / GitHub Actions:** Once merged to `main` and pushed, trigger `gh workflow run native.yml` (`workflow_dispatch`) to confirm all 4 runners (`ubuntu-22.04`, `windows-2022`, `macos-15`, `macos-15-intel`) + `license-audit` (`ubuntu-24.04`) + cross-platform INV-2 `diff` + `SHA256SUMS.txt` go green end-to-end.
