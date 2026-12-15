# Handoff: Nat-0 native desktop build workflow & benchmarks

> This earlier build report uses the current artifact names for reference. Its measurements apply to the original build.

Author: Nat-0 implementer (Gemini 4 Neon), 2026-12-12.
Branch: `nat0` (from `main` `a670a86`).
Spec: `docs/handoff/native-spec.md` §7, §8, §10.

## What landed

1. **`[profile.dist]` in `Cargo.toml`**:
   - Inherits `release`, `lto = "thin"`, `strip = true`, and `[profile.dist.package.sim] overflow-checks = true` (preserving INV-1/INV-2 overflow semantics on every target).
   - Thin LTO was chosen over fat LTO to keep GitHub Actions runner RAM and build times reasonable for Bevy while still giving full cross-crate optimization and stripping.
2. **Third-party notices generator (`scripts/third-party-notices.sh`)**:
   - Generates `THIRD-PARTY-NOTICES.txt` directly from `Cargo.lock` via `cargo metadata --format-version 1 --locked` + `jq` (zero extra dependencies, works on Linux, macOS, and Windows Git Bash).
3. **GitHub Actions workflow (`.github/workflows/native.yml`)** — dry-run ready:
   - Triggers: `workflow_dispatch` (dry-run) and `push` on `v*` tags.
   - Permissions: `contents: read` at workflow level; `contents: write` only on the `publish` job. No secrets beyond `GITHUB_TOKEN`. All third-party actions pinned by commit SHA (`actions/checkout`, `actions/upload-artifact`, `actions/download-artifact`, `Swatinem/rust-cache`).
   - Matrix (4 targets):
     - `x86_64-unknown-linux-gnu` (`ubuntu-22.04`, glibc 2.35 reach; overrides `.cargo/config.toml`'s local `clang`+`mold` via `CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc` and empty rustflags)
     - `x86_64-pc-windows-msvc` (`windows-2022`)
     - `aarch64-apple-darwin` (`macos-14`)
     - `x86_64-apple-darwin` (`macos-15-intel`)
   - Toolchain: read from `rust-toolchain.toml` (`1.97.1`, AGENTS rule 3 exception).
   - Per-target determinism gate (before packaging): builds `artificers-cli` with `--profile dist --locked`, runs `artificers-cli replay verify tests/replays/*.json`, and records `artificers-cli hash-trail` (seeds 1, 7, 42; 1200 ticks, every 60) plus `artificers-cli replay trail` for every golden replay.
   - `net --features wss` (`aws-lc-rs`) compile check runs on every target so the first dry-run immediately validates Windows/macOS TLS builds.
   - Packaging: archives named per §7 (`artificers-<tag>-linux-x86_64.tar.gz`, `-windows-x86_64.zip`, `-macos-arm64.zip`, `-macos-x86_64.zip` with ad-hoc signed `Artificers.app`), each bundling the binary, `LICENSE-MIT`, `LICENSE-APACHE`, and `THIRD-PARTY-NOTICES.txt`.
   - `verify-and-checksum` job diffs all four targets' hash trails byte-for-byte (extending INV-2 across Linux, Windows, macOS arm64, and macOS x86_64) and generates `SHA256SUMS.txt`.
   - `publish` job runs **only on a pushed `v*` tag** (`if: github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')`) and creates a `--draft` GitHub Release (skipped on `workflow_dispatch`).
   - Validated locally with `nix run nixpkgs#actionlint -- .github/workflows/native.yml` (0 errors, 0 warnings).

## Local build sizes (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

> Note: the local Linux binary is linked in the Nix dev shell (glibc 2.42) and is not portable; portable release binaries come from `.github/workflows/native.yml` on `ubuntu-22.04`.

| Artifact | Profile | Uncompressed | Compressed |
| :--- | :--- | ---: | ---: |
| Local Linux `client` binary (stripped) | `dist` (`lto = "thin"`) | 89,180,728 B (85.0 MiB) | — |
| Local Linux release archive (`.tar.gz`, bin + licenses + notices) | `dist` | — | 28,055,698 B (26.8 MiB) |
| Local Linux `artificers-cli` harness binary (stripped) | `dist` | 3.4 MiB | — |
| Browser `client` `.wasm` (reference) | `web` (`opt-level = "s"`, fat LTO) | 27,348,397 B (26.1 MiB) | 5,635,573 B (5.4 MiB, brotli-9) |

## Benchmarks (`rustc 1.97.1 (8bab26f4f 2026-07-14)`)

All existing maps are **512×288** (the two starter maps `drowned_apothecary` and `gallows_bridges`, plus the 512×288 `churn`/`flood`/`storm` arenas; S/M/L map sizes arrive with Map-0). Measured locally at low host load (< 2).

### 1. Headless sim (`artificers-cli bench`, `--profile dist`, seed 1, 60 warmup + 600 ticks)

Native `x86_64-unknown-linux-gnu` vs `wasm32-wasip1` under `wasmtime` (INV-2 verified identical across seeds 1, 7, 42 on `dist` profile):

| Scene (512×288) | Native mean (ms/tick) | Native p99 (ms/tick) | `wasm32-wasip1` mean (ms/tick) | `wasm32-wasip1` p99 (ms/tick) | Ratio (wasm / native) mean / p99 |
| :--- | ---: | ---: | ---: | ---: | ---: |
| `churn` (mean 87 / max 116 of 144 awake chunks) | 0.446 | 1.007 | 0.781 | 1.341 | **1.75×** / **1.33×** |
| `flood` (mean 94 / max 117 of 144 awake chunks) | 1.845 | 4.187 | 3.426 | 7.801 | **1.86×** / **1.86×** |

### 2. Full client: native Linux (`--profile dist`, `--headless`, Vulkan) vs browser (`--cargo-profile web`, headless Chromium `--mute-audio`, WebGL2 SwiftShader)

Measured 4 s per scene after 1 s warmup (`--secs 4`):

| Scene (512×288) | Native `tick_us` (ms/tick) | Browser `tick_us` (ms/tick) | Sim ratio (browser / native) | Native `cpu_ms` (mean / p95) | Browser `cpu_ms` (mean / p95) | Native FPS / `dt_ms` | Browser FPS / `dt_ms` (SwiftShader) |
| :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| `drowned_apothecary` (starter, settled) | 0.026 | 0.025 | 0.96× (idle floor) | 1.25 / 2.23 | 3.16 / 4.70 | 792.7 / 1.26 | 16.9 / 59.12 |
| `gallows_bridges` (starter, settled) | 0.028 | 0.031 | 1.11× (idle floor) | 1.48 / 2.35 | 4.32 / 6.30 | 670.0 / 1.49 | 11.4 / 87.97 |
| `storm` (active CA) | 0.776 | 1.481 | **1.91×** | 1.61 / 2.80 | 8.61 / 15.30 | 616.0 / 1.62 | 17.2 / 58.25 |
| `synthetic-low` (render upload) | 0.020 | 0.022 | 1.10× | 1.53 / 2.44 | 2.76 / 4.20 | 649.0 / 1.54 | 17.9 / 55.72 |
| `synthetic-max` (144-chunk upload) | 0.124 | 0.172 | **1.39×** | 1.90 / 2.69 | 3.11 / 4.30 | 521.9 / 1.92 | 17.1 / 58.31 |

**Takeaways:**
- Under heavy CA load, native sim is **1.75–1.91× faster** than wasm (`churn` 1.75×, `flood` 1.86×, `storm` in Chromium 1.91×), and p99 on `flood` drops from `7.801 ms` to `4.187 ms` (well inside the 16.67 ms 60 Hz frame budget).
- On settled starter maps (`drowned_apothecary`, `gallows_bridges`, 0 dirty chunks), the sim sits at its ~25–31 µs/tick idle floor on both targets; total frame CPU time is 2.5–2.9× lower natively.
- Browser `dt_ms` (55–88 ms) reflects headless SwiftShader CPU WebGL2 rendering rather than a real GPU; `tick_us` and `cpu_ms` are the direct CPU/sim metrics.

## Unverified (pending first GitHub Actions dry-run & later units)

- **`aws-lc-rs` (`net --features wss`) on Windows and macOS runners:** verified on Linux (`cargo check -p net --features wss`), unverified on `windows-2022`, `macos-14`, and `macos-15-intel` until `.github/workflows/native.yml` runs on GitHub. (Windows `aws-lc-sys` may require `nasm` or prebuilt bindings; the workflow's dedicated `Verify net/wss` step will surface this immediately.)
- **Portable binary sizes** on `ubuntu-22.04`, `windows-2022`, `macos-14`, and `macos-15-intel`, and whether `macos-15-intel` is available on the repo's GitHub Actions plan (fallback: cross-compile `x86_64-apple-darwin` on `macos-14` and run `artificers-cli` under Rosetta 2).
- **M and L map sizes:** not yet in the repo (arrive with Map-0); re-run benchmarks once they land.
- **Native vs WebGL2 real-GPU rendering gain:** headless Chromium ran on SwiftShader; hardware-GPU browser comparison remains open.
