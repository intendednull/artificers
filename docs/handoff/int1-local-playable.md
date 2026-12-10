# Handoff: Integration 1, local playable (branch `int1-local-playable`)

Author: Integration 1 implementer (Claude Opus 5.5), 2026-12-10.

## Play it

```fish
bash -c 'cd /storage/projects/spellpaint-int1 && nix develop --command trunk serve --release --port 8080'
```

Then open <http://127.0.0.1:8080/>. **Quick Duel** starts a local room with an Easy Bot. In the
lobby, pick a map, click Ready, then Start.

- **Hot-seat:** in the lobby, kick the bot. The Add button then cycles Local Player → Easy Bot →
  Tactical Bot.
- **Controls:** A/D walk, W/Space hover, mouse aims. Hold the left button to charge and release it
  to cast. 1–4 pick a wand (or click the dock). Q casts swift, Enter ends the turn, the Pause
  button opens the pause menu (resume, forfeit).

## What exists

### Real services behind the UI model (`crates/client/src/play.rs`)

`ClientRooms` and `ClientSim` implement D1's `RoomService` and `SimService`. `Core` holds
`HeadlessShell<ClientRooms, MemStorage, ClientSim>` in one of two modes:

- **`Mode::Real`** is the default page.
- **`Mode::Stub`** gives D1's scripted relay, P2P and sim. The browser walker resets to it for
  suites A–F (`cmd({reset: {real: false}})`).

**Local rooms** (`RoomTransport::Local`: Quick Duel and hot-seat):

- The room is a real `proto::RoomCore` served by `net::RoomHost<Loopback>`. Our `net::Session`
  joins it.
- At `Start`, `Factory::build` runs `content::resolve` and then `Sim::new` (the room's logged
  `MatchStart`, so `local_start` is not used). This yields `proto::Lockstep<Sim>`.
- Each frame, `Net::step` advances the lockstep by up to 8 ticks:
  - The active **human** seat takes C2's `LocalInput` (buttons and aim). Its acts come from the
    UI model.
  - **Bot** seats are driven by `agent::Bot` (Easy or Tactical) through `agent::Controller`, as
    `harness::play` does.
  - A seat given a plan over the **game bridge** follows it through its Controller for that turn.
- One `pump` round trip each covers flush, `RoomHost::pump` and `Session::pump`.

**Lobby glue:**

- **Levels:** the model's `SetLevel(doc hash)` is translated to the content level blob
  (`LevelData::to_blob`), uploaded with `Session::set_level`. Lobby hashes are mapped back to doc
  hashes for the model.
- **Spellbooks:** owned seats without a spellbook get a preset. Without one, the room starts them
  with the empty book.
- **Rematch:** a finished room cannot restart (F1 backlog 3). `ClientRooms` rebuilds a fresh room
  with the same seats, config, books, teams and level on the first lobby action after the result.

**HUD:** `HudFacts` comes from `sim::view`:

- phase, turn, round, ticks left, wind;
- per-wizard HP, mana and hover, the top stain, and `danger` (HP ≤ 25 %);
- the active wizard's cooldowns, swift cooldown and swift used;
- the aim angle and charge on a human turn;
- the callout.

**Post-match:** rows per seat are approximate. The sim's `Damage` event carries no source, so:

- damage is attributed to the active seat;
- damage to its own wizard counts as self damage;
- Burn, Corrode, Choke and Shock count as environmental damage;
- KOs are tracked;
- the highlight line is "Heaviest Hand".

**Content catalog:** `play::real_catalog()` builds it from compiled `content` (tables, the 3
shipped spellbooks, the two starter arenas). Wardrobe presets stay as D1 made them.

**Threading:** room, session and lockstep use `Rc` and boxed closures, so they live in a
thread-local `Net`. Every system that reaches it takes `NonSendMarker`: ui_view `clock` and
`pointer_and_keys`, `game::tick_world`, `juice::aim_arc`, and `play::forward_input` /
`route_callouts`.

### The match in the world

- **Render:** `WorldSource::Match(MatchView)` keeps a copy of the lockstep sim's cells. Changed
  32×32 chunks are diffed and marked dirty, which also covers a rollback replacing the sim.
- **Juice and audio:** wizards, bodies and turn come from the sim each frame. Per-tick
  `(TickStats, events)` go to `SimClock.frame_ticks` and `frame_events`.
- **Audio cues:** `Cue::MatchStarted { local_team }` fires on match start (`local_team = None` for
  hot-seat).
- **Attract scene:** back on the title, the configured starter scene returns.

**World input:**

- C2 aims at the cursor and charges while the button is held. On release, `forward_input` sends
  the UI model a world click at `CameraRig::screen_to_cell(cursor)`.
- The model validates the click: cooldown, mana, and the `badge.hud.overcast_warn` badge. It then
  emits `MatchAct::Cast`, whose power is replaced by the charge.
- D2 no longer turns a `canvas.hud.world` release into its own click while a local match runs.
- Q and 1–4 reach the model as keys, Enter goes to the sim as `EndTurn`, and the dock's selected
  wand drives C2's preview.

**Pause:** any open modal holds the local match (no ticks).

**Forfeit** concedes the active local human seat, or else the first one (`Session::concede` →
`ClientMsg::Concede`).

**Hot-seat:**

- The model's `my_turn` uses `hud_seat()`: the active seat if it is a human seat with the same
  owner as ours. "Your Turn", the dock and the book follow whoever is up.
- The camera follows the active wizard as before.
- The aim arc draws only on local human turns.

### Neon's D2 must-fixes

- **PiP arena (a):** D2's UI camera was a `Camera2d` and also drew the world mesh at 1:1, which
  made the centred inset. It now sits on an empty render layer (`UI_ONLY_LAYER = 26`).
- **No all-caps Jacquard (b):**
  - Banners: "Your Turn", "Enemy Turn", "Retreat!", "Resolving...", "Alchemy Lab".
  - C3 callouts: "Self-Own!", "Conducted!", "Floor Gone!", "Alchemical Masterpiece!",
    "Double KO!".
  - C3's diegetic "Retreat 3".
  - The view Title-Cases any shouted toast.
- **Copy and layout (c):**
  - Mana and hover sit on an 85 % `noir.slate_bg` backing.
  - Label/value pairs are de-duplicated ("Round 1", "Ready", "Easy Bot").
  - Phase display copy: Preparing, Aim & Cast, Retreat! (amber), Resolving..., Turn End. The
    snapshot keeps the raw tokens.
  - Post-match rows are a name line over a stats line.
  - The roster lists only the match's wizards: HudFacts comes from the sim.
  - The dock reads "[1] Ember Dart · 22m" and "[Q] Gust Wave".

### Review wiring

- `juice::Callout` → `play::route_callouts` → `Net.callout` (1.8 s) → `HudFacts.callout` →
  `hud.toast.callout`.
- When the UI view runs (`HudOwnsCallouts`), juice draws no Text2d banner. Headless and bench runs
  keep it.
- One `fonts::Fonts` resource serves the D2 theme and C3 juice.

### Game bridge: `window.__brimstroke_game` (tech §5.6)

| Call | Returns |
| :--- | :--- |
| `observe(detail)` | `agent::obs` JSON for the active local seat (`brief`, `standard` or `full`). Events "since last obs" are tracked per seat. |
| `act(plan)` | Takes a `TurnPlan` (object or JSON text). It is checked with `TurnPlan::check` and then drives that seat's Controller for this turn. Returns `{ok, seat, turn, steps}` or `{error}`. |
| `state()` | `{running, tick, phase, turn, round, ticks_left, active_seat, active_wizard, driver: human/bot/llm/remote, your_seats, outcome, reports}` |

## Contract changes

None of the gated kind: no dependency, feature or `Cargo.lock` changes, and no
sim/proto/content type changes. Two in `ui`, both backward-compatible:

- `ui::walk::check` is now generic over the shell's service types (`HeadlessShell<R, S, M>`).
  Its stored-key check uses `Storage::load`.
- Model behaviour:
  - local rooms' `btn.lobby.add_bot` cycles `AddLocalSeat` / Easy / Tactical, with labels
    "Add Local Player" etc.;
  - the HUD speaks for the active owned human seat;
  - wand dock labels and values changed (Suite F stub expectations updated).

## Evidence (rustc 1.97.1, load average 15–22 on the shared box)

- **Native end-to-end** (`cargo nextest run -p client`, 26 tests):
  - `play::tests::quick_duel_vs_easy_bot_on_each_map_reaches_a_result_and_rematches` drives the
    real UI model through Quick Duel on both maps to a result. The human seat plays through the
    game bridge. Then it rematches, forfeits, and returns to the title.
  - `hot_seat_passes_control_between_local_humans` checks hot-seat.
- **Browser, scripted end-to-end** (`scripts/int1-duel.js` via
  `node scripts/web-bench.mjs --script scripts/int1-duel.js --until 'INT1 DONE' [--gpu]`):
  Quick Duel vs Easy on both maps reaches a result. On GPU, Easy Bot won 11 rounds / 8 248 ticks
  on Drowned Apothecary and 10 rounds / 7 588 ticks on Gallows Bridges.
- **Frame times** (1280×720, 15 s of live match per map):
  - Host GPU (RX 9070 XT, vsync): mean 16.7 ms, p95 16.7–16.8 ms, max 16.8 ms.
  - SwiftShader: mean 131 / 122 ms, p95 250 / 233 ms. This is in line with C3's 107–144 ms
    SwiftShader baseline.
- **Screenshots** in `tests/out/int1/` (gitignored):
  - `01-title.png` (no PiP)
  - `02-lobby.png`
  - `04-match-mid-explosion.png` (Ember Dart impact sparks)
  - `03-match-*-after-cast-*.png`
  - `05-post-match-{0,1}.png`
  - walker shots under `walk/` and `walk-real/`
- **Browser walker** (`node scripts/ui-walk.mjs --size 1280x720` and `--size 1920x1080`):
  - All 7 suites pass at both sizes: A–F on the stubs, plus `real/suite_f_real_match`.
  - UI-2: 321/321 visible, 225/225 activated. UI-8: 0 findings. UI-10: 0 console errors.
- **Full gate:** `CI_JOBS=4 scripts/ci.sh` is all green.
  - 231 headless tests and 26 client tests pass.
  - The trunk build succeeds.
  - INV-2 native == wasm on 3 replays.

## Backlog (found here, not done)

1. **net:** `Session` acknowledges a level hash only once. Re-selecting the current level resets
   the room's acks to Pending forever (worked around in `play`: same-hash `SetLevel` is skipped).
2. **sim/agent:**
   - The bridge's `act` sometimes reports "you are knocked out" for the active human seat in
     Action. The sim still asks a KO'd wizard's seat for input until the turn ends; check with A.
   - `Damage` has no source, so post-match attribution is approximate.
3. **Not real yet:**
   - Sandbox (Alchemy Lab), Spellforge testbox and level physics still run on `ScriptedSim`.
   - Custom World Canvas maps are not uploaded to local rooms (no `LevelDoc` → `LevelData`).
   - Skins are not sent (`skin: None`).
4. **Tactical bot** plans synchronously inside a frame. This may hitch on wasm. Move it to a
   time-sliced plan if it shows.
5. **UI-9 / reload:** walker `reload` builds a fresh shell, but a real page reload still loses
   `MemStorage` (needs `localStorage`, a web-sys feature change).
6. **Room seeds** come from wall-clock entropy (`play::entropy`). Fine for local play. Rooms on the
   relay use the relay's entropy.
7. **Neon review:**
   - Callout toast timing (1.8 s, TUNE).
   - "Heaviest Hand" / "Cold Feet" highlight copy.
   - Local-room Add cycle labels.
   - `hud.phase` and `hud.banner.turn` both say "Retreat!" during retreat.
