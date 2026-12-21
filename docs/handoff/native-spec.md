# Artificers desktop client

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) desktop UX.
This contract describes the planned desktop features from `Nat-0` to `Nat-4`.
The [release workflow](../../.github/workflows/native.yml) defines the current packages.

**Current release status, v0.32.0 and v0.33.0.** These are local previews with desktop audio.
The public relay, clipboard, version check and disk-backed saves below remain planned. The
release workflow checks that the network crate builds with TLS separately from building
the game. That check alone does not establish cross-play. Verify each capability against a
packaged client before advertising it.

## 0. Decisions

| Decision | By |
| :--- | :--- |
| Artificers ships as a real desktop game for Linux, Windows and macOS, downloaded from GitHub Releases | operator |
| **Unsigned early-access builds.** No paid signing for now; the release notes explain the Windows SmartScreen and macOS Privacy & Security steps | operator |
| **Relay-only online in v1**, plus local hot-seat and bots. No native P2P | operator, Fable |
| **Release-on-deploy:** every deploy that changes the sim, the content or the protocol is followed by a native release cut from the same commit | lead |
| First public release after `SB` and `Lives` have landed. `Nat-0` and `Nat-2` may start now | operator |
| Speaker safety: `--no-audio` and an environment switch are mandatory, and every dev shell and script is silent by default | Fable, lead |
| Every persistent item goes through one storage adapter, built in `Prof-1` | Fable, lead |
| Two window modes (`Windowed`, `Borderless Fullscreen`); files are `.artificers` and `.artreplay` only; copied links use the configured relay origin; saves happen on change; a `version.json` check on Create and Join | Fable, Neon, lead |

**Unchanged:** the sim, `SIM_VERSION`, `PROTO_VERSION`, the relay's room code, every stored
format. A native player and a browser player in one room run the same bytes.

## 1. What exists and what is missing

- The client already builds and runs natively. Every asset is embedded in the binary (content
  RON, starter maps, fonts, shaders), so a release is one executable.
- Missing: sound (the native backend drops every command), persistence, clipboard, `wss`, links
  and files, packaging.
- **Measured gain** (`docs/handoff/a1-sim-ca.md`; S map, native against `wasm32-wasip1` under
  wasmtime, machine under load): settled scene 93 µs against 120 µs a tick; flood 2.4 ms against
  4.0 ms mean and 8.7 ms against 18.0 ms at p99. The sim is about 1.5–2× faster in heavy scenes.
  M and L maps, the browser build and rendering are unmeasured; `Nat-0` measures them.

## 2. Version skew (the main product risk)

A room accepts one `sim_id` (sim version and content hash) and one `PROTO_VERSION`. The web
client updates on every deploy; a downloaded binary does not.

- **Release-on-deploy.** When a deploy changes `sim_id` or `PROTO_VERSION`, the PM tags the
  deployed commit and the release workflow (§7) publishes the native builds. Deploy and tag are
  the same commit, or the content hash differs and cross-play fails.
- **`version.json`.** The web build writes a static file served at `<origin>/version.json`:

  ```json
  { "sim_id": "9f3c0a51d2e47b06", "proto": 4, "release": "v0.13.0" }
  ```

  `sim_id` is 16 hex digits, produced by the same code the client uses for `Hello`. Served with
  `Cache-Control: no-cache`.
- **Check on Create and Join.** The native client fetches the file from its configured relay
  origin when the player presses Create or Join, before any room exists. On a mismatch it shows
  `modal.version_mismatch` and does not connect. Without this an outdated build creates a room
  on its old version, and its up-to-date friends are the ones refused.
- The read is capped at 1 KiB with a 5 s timeout. A missing file (a self-hosted or older relay)
  or a failed read does not block; the relay's `ErrorCode::VersionMismatch` remains the backstop
  and opens the same modal.
- **No check at boot** and no request to any other host. The client contacts only its relay
  origin, and only when the player goes online.
- `btn.mismatch.open_releases` opens the Releases page in the system browser. **The URL is a
  constant compiled into the client**, never a value received from the relay.

## 3. Audio (`Nat-2`)

### 3.1 Speaker safety (mandatory, AGENTS rule 4)

The operator can hear this machine. A native client with sound on by default would play through
the speakers whenever an agent launches it.

- **Silent mode** is selected by any of: `--no-audio`; the environment variable
  `ARTIFICERS_NO_AUDIO` set to anything but empty or `0`; `--headless`; `--bench`; a test build.
- In silent mode **the audio output plugin is not added at all**, so no device is opened. The
  director still runs and the null backend counts commands, as today.
- **Both flake dev shells export `ARTIFICERS_NO_AUDIO=1`**, and every helper in `scripts/` that
  starts the client sets it. Release binaries leave it unset, so players get sound.
- An agent that needs real output asks first and routes it to a null sink (rule 4).
- A machine with no audio device runs silently and logs one line.
- Tests: silent mode adds no audio output plugin; the synth tests of §3.2 never open a device.

### 3.2 Backend

- **A Bevy-free synth, `audio::synth`,** executes the same `content/audio.ron` patches as
  `audio.js`. This needs `audio → content` in the dependency table (tech §1), a PM change.

  ```rust
  pub struct Synth { /* fixed voice pool, buses, reverb, limiter */ }
  impl Synth {
      pub fn new(patches: &content::present::AudioPatches, tones: &[(f32, f32)], sample_rate: u32) -> Synth;
      pub fn apply(&mut self, cmd: &SynthCommand);      // AudioCommand with the patch name resolved to an index
      pub fn render(&mut self, out: &mut [f32]);        // interleaved stereo
  }
  ```

- `render` runs on the audio thread: **no allocation, no lock, no panic.** Commands cross from
  the main thread through a bounded queue; the main thread resolves patch names first, so no
  string reaches the audio thread. A full queue drops the command and counts it.
- **Output** is Bevy's `bevy_audio` (rodio on cpal) with the synth as one custom source. Both
  crates are already in `Cargo.lock`; rodio and `bevy_audio` are MIT OR Apache-2.0, cpal is
  Apache-2.0. The features are enabled **for native targets only**, so the wasm build does not
  grow.
- The WebAudio convolver tail becomes a small feedback-delay reverb and the compressor a
  limiter. The result is close to the web, not sample-identical. **Neon signs off by ear.**
- `web/` keeps `audio.js`. Each new patch feature is therefore written twice; running the Rust
  synth in an AudioWorklet on the web is a later option.
- A one-day look at the `web-audio-api` crate (MIT) at the start of the unit is allowed: it
  could replace the hand-written graph. Adopt it only if its dependency licenses are clean and
  it builds on all three systems.
- **Tests (device-free):** every shipped patch renders non-silent output; no sample is NaN or
  above full scale; a `Stop` fades to silence; the same commands give the same buffer.

### 3.3 Music files

- None are in the repo today; the score is procedural.
- A bundled track ships natively as **OGG Vorbis** (Bevy's `vorbis` feature, the `lewton`
  decoder, MIT OR Apache-2.0), embedded like the other assets. The web keeps `.m4a`.
- **No AAC natively:** the only decoder available is MPL-2.0.
- The command for playing a file belongs to the soundtrack unit, not to this spec.

## 4. Storage (`Prof-1` builds the adapter, `Nat-3` the file side)

### 4.1 Requirement on `Prof-1`

Today the client handles no storage effect; only the seat token and the quality tier are saved,
by direct `localStorage` calls. `Prof-1` introduces persistence (profiles-spec §5.1).

**Every persistent item goes through one interface in `crates/client/src/profile_store.rs`,**
with a browser implementation in `Prof-1` and a file implementation in `Nat-3`:

- Items: the profile, the profile revision, `seat`, `device`, `sync` (Phase C), `keys`,
  `quality`, and the replay library.
- **Request and poll.** The browser's reads are asynchronous, so the interface is too; the file
  implementation answers at once.
- No other module calls `localStorage`, IndexedDB or the filesystem for player data.
- The rules of profiles-spec §5.1 hold on both sides: load before input, never write unless the
  first read succeeded, write 500 ms after the last change.

### 4.2 Files

| System | Directory |
| :--- | :--- |
| Linux | `$XDG_DATA_HOME/artificers`, else `~/.local/share/artificers` |
| macOS | `~/Library/Application Support/artificers` |
| Windows | `%APPDATA%\Artificers` |

`--data-dir <path>` overrides it. **Tests always pass a temporary directory.**

| File | Content |
| :--- | :--- |
| `profile.artificers` | the profile container, the same bytes as an exported file |
| `profile.artificers.bak` | the previous good profile |
| `device.json`, `seat.json`, `keys.json`, `quality.json` | the device-local records, same JSON as the browser's `artificers.*.v1` values |
| `sync.key` | Phase C only; owner-readable only on Unix |
| `replays/<id>.artreplay`, `replays/index.json` | the replay library |
| `lock` | held while the game runs |

- **Atomic writes:** write a temporary file in the same directory, flush it, rename it over the
  target. The profile's previous version is kept as `.bak`.
- **Saves happen on change** (the 500 ms write-behind). The flush on window close is a last
  step only; a crash or a kill never reaches it.
- **Loads go through the same `content` validators and caps as an import.** A profile that fails
  falls back to `.bak`; if both fail, the files are kept untouched, the session runs in memory,
  and Settings → Profile says so.
- **File names come from a fixed table.** No path is built from a stored key or a network value;
  a replay id is checked as hex before use.
- **Second instance:** the first holds an exclusive lock on `lock`. A second instance runs with
  storage read-only and shows a notice. Two windows on one machine can still play each other.
- The seat record's `origin` is the relay origin in use.
- Cloud save and short links on native arrive with `Prof-2` and `Share-3`. They need the HTTP
  helper in `net` extended (request bodies, larger capped responses) and fall under the same
  security review.

## 5. Online, links and files (`Nat-1`, `Nat-3`)

### 5.1 Relay

- The client enables `net`'s `wss` feature on native targets (rustls with `aws-lc-rs` and bundled
  web roots, as `artificers-cli join` uses today).
- **Relay origin:** `https://artificers.fly.dev` by default; `--relay <url>` or `ARTIFICERS_RELAY`
  overrides it. `http://` is accepted for local testing.
- Room creation uses `net::http_post`; `version.json` uses a new `net::http_get` with the same
  timeouts and a response cap. **Neither the request nor the connect runs on the frame:** both
  go to a worker thread and are polled.
- Stated limits: no system proxy support; the OS trust store is not read.
- The relay needs no change. It has no `Origin` check.

### 5.2 No P2P

- `btn.create.p2p_host` and `btn.join.p2p_join` are absent on native.
  `badge.lobby.native_online_note` reads "Online rooms cross-play with web, mobile & desktop."
- A browser P2P code pasted into `input.join.room_code` gives `err.join.p2p_browser_only`.

### 5.3 Links and codes

- **One parser** accepts a full share, replay or room URL, a bare room code, a share code and a
  sync key. It serves `input.join.room_code` with `btn.join.paste_code`,
  `btn.library.import_paste`, `btn.profile.import_link`, the manual `modal.paste_link`, and the
  command line: `artificers <url-or-file>`.
- **Copied links are ordinary web URLs on the configured relay origin,** so they open in a
  browser, on a phone or through paste in another desktop client.
- No `artificers://` scheme in v1.
- **Clipboard:** Bevy's `bevy_clipboard` (arboard, MIT OR Apache-2.0, already in `Cargo.lock`),
  native targets only. `Ctrl+V` and `Cmd+V` paste into the focused text field.

### 5.4 Files

- Open and save dialogs through `rfd` (MIT; a new dependency through the PM), for `.artificers`
  and `.artreplay`.
- Dropping a file on the window imports it. **Winit 0.30 has no file drop on Wayland** (checked
  in its source), so the dialog is always reachable and drop is a convenience.
- Every file goes through the untrusted-input validators, whatever its extension.
- `btn.profile.open_data_folder` opens the data directory in the system file manager.

## 6. Desktop UX (Neon; `ui`, `client`)

All of it is device-local and absent on the web.

| Item | Rule |
| :--- | :--- |
| Quit | `btn.title.quit`; `btn.pause.quit_desktop`, with a confirmation during an online match |
| Window | title `Artificers` only (never a room code); logical minimum 960×540 |
| `select.settings.window_mode` | `Windowed` (default, 1280×720) or `Borderless Fullscreen`; `F11` and `Alt+Enter` toggle. Both keys are reserved in the keybind table (`seats-and-keys-spec.md` §2.2) |
| `toggle.settings.vsync` | default on; in `tab.settings.video` |
| `toggle.settings.mute_unfocused` | default off |
| Audio output | the system default device; no picker in v1 |
| Turn start while unfocused | the OS attention request; best effort |
| Close (`X`, `Cmd+Q`, `Alt+F4`) | a final flush of pending writes, then exit |
| Updates | `modal.version_mismatch` and `btn.mismatch.open_releases` (§2) |

Exclusive fullscreen is left out: it is unavailable on Wayland and fragile on macOS. It can be
added later with no format change.

## 7. Builds and releases (`Nat-0`, `Nat-4`)

- **Releases are built by a GitHub Actions workflow, never on a dev machine.** A binary linked
  in the Nix shell is not portable.
- **Targets:** `x86_64-unknown-linux-gnu` on an older Ubuntu image (for glibc reach),
  `x86_64-pc-windows-msvc`, `aarch64-apple-darwin`, `x86_64-apple-darwin`.
- **Toolchain:** the version pinned in `rust-toolchain.toml`. This is the one stated exception
  to "toolchain comes from the flake" (rule 3); the PM records it.
- **Profile `dist`:** inherits `release`, stripped, with link-time optimisation, and
  **`overflow-checks = true` for `sim`** like every other profile.
- **Determinism gate:** each job runs the golden replay corpus on its own system before it
  packages. A job that fails publishes nothing. Windows and both macOS architectures are new
  targets for the sim, so this extends INV-2.
- The workflow checks the golden replays with `artificers-cli` from the `harness` crate.
  It builds the game with `--bin client` and packages it as `artificers`, `artificers.exe`
  or `Artificers.app`. The ad-hoc signed macOS bundle contains `Contents/MacOS/artificers`.
- Each [release archive](../rename-artificers.md#native-releases) includes both license files
  and `THIRD_PARTY_NOTICES.md`. The release also includes `SHA256SUMS.txt` for all four files.
- **Workflow safety:** triggered by a tag pushed by the PM, or manually; no secrets beyond the
  workflow's own token; write permission only on the publishing job; third-party actions pinned
  by commit hash.
- **`Nat-0`** runs the same workflow without publishing and reports: build success on each
  system (the unverified part is `aws-lc-rs` on Windows and macOS), binary sizes, and sim
  benchmarks native against the browser build on every map size that exists, with
  `rustc --version`.
- Rule 5 authorizes a release tag on the exact deployed commit. Check the public web build
  first and inspect all four draft archives before publishing.

### Release notes template

```markdown
# Artificers <tag> (early access)

This is a local preview for Spellcraft, bots and hot-seat games. Edits last until you quit.
For saved books and public rooms, use [Artificers on the web](https://artificers.fly.dev).
Simulation <N>, protocol <M>.

## Download
| System | File | Open after extraction |
| :--- | :--- | :--- |
| Windows 10 or later, 64-bit | `artificers-<tag>-windows-x86_64.zip` | `artificers.exe` |
| macOS, Apple Silicon | `artificers-<tag>-macos-arm64.zip` | `Artificers.app` |
| macOS, Intel | `artificers-<tag>-macos-x86_64.zip` | `Artificers.app` |
| Linux, x86_64 | `artificers-<tag>-linux-x86_64.tar.gz` | `artificers` |

Checksums are in SHA256SUMS.txt.

## First launch
These early-access builds have no verified publisher signature, so your system may ask before running them.
- **Windows:** on "Windows protected your PC", choose More info, then Run anyway.
- **macOS:** open the app once, then go to System Settings → Privacy & Security and choose
  Open Anyway.
- **Linux:** make the file executable (`chmod +x artificers`). It needs a Vulkan-capable driver.

## Good to know
- Desktop profiles, spellbooks, settings and replays stay in memory for this session.
- Use the browser for online play, spell links, clipboard sharing and profile backups.
- Visit the releases page for updates.

## Changes
- <list>

License: MIT OR Apache-2.0. Third-party notices are inside each archive.
```

## 8. Units

| Unit | Content | Rough size | Placement |
| :--- | :--- | :--- | :--- |
| **Nat-0** | the workflow without publishing; sizes; benchmarks (§7) | 2–3 days | now |
| **Nat-1** online | §2, §5.1–5.3, the desktop UX of §6 | 1–1.5 weeks | after `Mob-2` merges and the `SB-3` rename |
| **Nat-2** audio | §3 | 1.5–2 weeks | now; touches only `audio` and the client's backend module |
| **Nat-3** storage and files | §4.2, §5.4 | 1 week | after `Prof-1` |
| **Nat-4** release | packaging, notices, the publishing job, the first release | 3–4 days, then a small cost per release | after `Nat-1` to `Nat-3`, `SB` and `Lives` |

Dependency changes (PM, on `main`): Bevy's `bevy_audio`, `vorbis` and `system_clipboard`
features and `net/wss` for native targets of `client`; `rfd`; `audio → content`.
`docs/tech-architecture.md` §1, §4.6 and §11.2 are updated by Fable when the units are
scheduled.

## 9. Done when

- A release archive from each of the four targets starts, plays a local match with sound, and
  completes an online match against a browser client through the relay.
- An outdated build pressing Create or Join gets `modal.version_mismatch` and creates no room.
- Killing the process during play loses at most the last 500 ms of changes, and the profile
  still loads.
- In a dev shell, starting the client produces no sound.

## 10. Unverified

- `aws-lc-rs` and the full client building on the Windows and macOS runners.
- Binary sizes; cold start; M and L sim cost; any rendering gain over WebGL2.
- The attention request and borderless fullscreen on each Linux compositor.
- Whether `rfd`'s portal dialogs work on every Linux desktop without extra packages.
- The exact Gatekeeper steps on each macOS version; the release notes are checked on a real
  machine before the first release.
- All sizes are rough estimates.
