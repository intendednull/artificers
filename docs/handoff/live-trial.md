# Live Trial: playable real-time matches (Live-3, Live-4 and Lives in Live)

Author: Claude Opus 5.5 (Live Trial builder), 2026-12-20. Branch `feat/live-trial`, on main bfff1dca.
`SIM_VERSION` 29 → 30: Live Trial lives and the Sticky detach on respawn. `PROTO_VERSION` stays 6: no wire
change. Turn-Based and open Sandbox are bit-identical: the three golden replays re-record with every
checkpoint unchanged.
Contract: [live-and-wego-spec.md §2](live-and-wego-spec.md), [lives-spec.md §2](lives-spec.md).
Built on Live-1 ([live1-lab1.md](live1-lab1.md)) and Live-2 ([live2-lab2.md](live2-lab2.md)).

The operator asked on 2026-12-20 for "a game mode where there are no turns, and everyone plays in real
time, and the turn cooldowns are just seconds." This unit makes Live Trial playable from the lobby to the
post-match screen.

## What a player sees

- **Lobby.** `select.lobby.play_style` offers Turn-Based or Live Trial. Live Trial hides the turn, retreat
  and Sudden Death round rows, because they mean nothing in real time. It keeps the Sudden Death switch,
  which starts at 90 / 120 / 150 s on S / M / L maps. In Live Trial, Add Bot cycles Easy and Tactical: there
  is no hot seat, and LLM seats are refused (spec §2.4).
- **Match.** Everyone moves, aims and casts at once.
  - A click casts at once. Power follows the cursor's distance from the Artificer: 20 % at the feet,
    100 % at 180 px (spec §2.2).
  - The touch slingshot works unchanged, with power from the pull.
  - The dock shows each spell's remaining cooldown in whole seconds ("4s"). A spell is dimmed during the
    0.6 s global recovery.
  - The turn banner reads Live Trial, Shielded, Respawning in Ns, or Eliminated · Watching.
  - The timer counts down to Sudden Death (m:ss, then "SD").
  - The round counter shows your lives, and `hud.artificer.<idx>.lives` shows pips for every Artificer.
- **Lives (sim).** Each Artificer has 4 lives. A knockout with a life left puts it down for 2 s (120
  ticks). It is then placed at the fallback spot farthest from enemies with full HP and hover. A 2 s shield
  ignores damage and any cast ends it. A down Artificer is still in play for the win check, and the last
  team standing wins.

## Design decisions and departures

| Item | Decision | Status |
| :--- | :--- | :--- |
| Respawn placement | Automatic fallback after 2 s. Pick-anywhere needs `Act::Respawn { x, y }`, which is a contract change | Operator asked via the advisor; Astra supports it |
| Cooldowns through a knockout | Keep counting; dying never recharges a spell | Default, flagged to the advisor |
| Lives count | Fixed at `LIVE_TRIAL_LIVES = 4` in `LiveState`; no `MatchConfig.lives` yet | Lobby Lives control later |
| Cooldown seconds | Today's live table (`live_slot_cd`). The shared points→seconds curve (`sim::cooldown`, commit `83785495`) waits for operator approval and switches together with the turn side | Pending |
| Spawn shield | HP and stains are restored after the tick, and that tick's `Damage` events for the shielded Artificer are dropped. Knockback still applies, and leaving the grid still rings out | |
| P2P host input delay (spec §2.1) | Not built: a P2P host's own inputs reach its sequencer without delay | Backlog |
| LLM seats | Refused in Live rooms, as the spec says | |

## Architecture

- `crates/sim/src/sim/lives.rs`: lives, down timer, placement and shield.
  - The state lives in `LiveActor` (`lives`, `down`), so Turn-Based and open Sandbox hashes are unchanged.
  - `Sim::live_life(id)` and `Sim::live_sudden_death_in()` serve the HUD and bots.
  - `restore` validates the new fields.
- `crates/client/src/play/live.rs`: the live client driver. It reuses the room session `Net` already owns,
  and the room's `RoomCore` already starts Live rooms (Live-2).
  - Per frame it samples the local human seat and the bot seats it owns at 60 Hz as `LiveInput`, and runs
    only logged bundles through the adaptive jitter buffer (`recommended_live_step(3)`).
  - It catches up in 12 ms slices past a 12-tick backlog.
  - "Catching up" means more than 10 s behind (spec §2.1). A jitter buffer always holds a few ticks.
  - The HUD projects the local seat as the active one (`workshop::local_turn`), as the Lab does.
- `crates/agent/src/live.rs`: `LiveBot`, the reactive bot (spec §2.4).
  - Each decision runs at most 48 `Sim::preview_shot` calls on the world as it is, with no sim clone:
    heaviest ready spell first, six elevations and four powers.
  - Easy decides 3 times a second and takes only clean shots. Tactical decides 6 times a second and also
    takes near misses within 3× tolerance.
  - It holds mid range, hovers over walls and away from hot ground. Out of position, it closes in and
    alternates direction to climb out of pockets.
- `crates/harness/src/live.rs` and `artificers-cli live`: headless Live Trials of reactive bots, with
  invariants checked every tick and a hash trail every 120 ticks.

## Verification

Toolchain `rustc 1.97.1 (8bab26f4f 2026-07-14)` from the flake. Each worktree has its own `CARGO_TARGET_DIR`.

**Headless suites** (`nix develop .#headless`), on main 02701c72 (SIM 28):

- `cargo nextest run -p sim -p content -p agent -p ui -p proto -p harness -E 'not test(lab1_restore_mutation_fuzzer_50000)'`:
  814 run, 811 passed. Three failed, all from this branch, and all were fixed and re-run green:
  - The new lives id was not yet covered by a headless suite.
  - An e2e assertion counted events that `deliver_all` had already consumed.
- `cargo nextest run -p ui --test walk -p harness --test live2_lab2_real_sim_e2e`: 7 passed. These include
  `real_sim_live_trial_reactive_bots_play_a_whole_match_over_the_sequencer`: three peers, each with a
  reactive bot sending `LiveInput` through `RoomCore`, play to one survivor with identical 120-tick hash
  trails and no desync.
- The 50,000-iteration restore mutation fuzzer passed with the new `LiveActor` fields:
  `2058 s, 0 panics`, before the rebase onto SIM 28.
- `live1_immediate_death_and_win_check` now asserts the Lives rule: a ring-out costs one of four lives,
  the Artificer is placed back after 120 ticks with a shield, and the match goes on.

**Headless Live Trials** (`artificers-cli live`, reactive bots, invariants every tick):

| Map | Seats | Outcome | Length | Knockouts / respawns |
| :--- | :---: | :--- | ---: | :--- |
| drowned_apothecary, seeds 1–4 | 2 | a winner every time | 58–122 s | 4–7 / 3–5 |
| gallows_bridges, powder_mill, volcanic_forge, obsidian_spire, belltower_foundry | 4 | a winner every time | 46–148 s | 14–15 / 11–12 |
| crystal_conduit, skyforge_aqueducts | 6 | a winner every time | 46–169 s | 21–23 / 16–18 |

Cost: a 6-seat Tactical match under continuous combat takes 20.6 s of wall time for 10,140 ticks
in a native release build. That is about 2.0 ms per tick for the sim plus six bots; idle seats cost
0.02 ms per tick. Phones are unmeasured.

Matches run shorter than the spec's 2.5–4.5 minutes because bots trade blasts constantly. Under rule 12
this is reported, not tuned.

**Rebased onto SIM 29** (`feat/spellcraft-library` 7638ff4e, throwaway branch `test/live-on-29`): one export
conflict, resolved. `detach_lost_hosts()` now runs before a down Artificer is placed again. The Lives,
`live1_lab1` and Live e2e tests pass (23 of 23). 4-seat Live Trials on three maps end with winners.

**Rendered browser playtest** (`scripts/ui-walk.mjs`, headless Chromium with `--mute-audio`, 1280×720,
`tests/ui/real/suite_f_live_trial.json` on the real services):
- The player picks Live Trial in the lobby, adds two bots and starts a four-seat match.
- The HUD reads Live Trial, 4 lives and the Sudden Death clock.
- A real click casts at once, and the dock counts seconds.
- The match plays to the post-match screen. 41 steps pass, with 0 console errors and 0 layout findings.

The first browser runs found three bugs that native tests could not see. Each is fixed and now has a
test:
1. `std::time::Instant` panicked on wasm in the live driver.
2. The post-match card and cast log were blind to Live ticks: `RoomSim::tick_multi` bypassed the
   scorecard.
3. Lives pips were missing from the Artificer cards.
`live_trial_bots_move_cast_score_and_both_peers_agree` (native client, two relay peers, two host bots)
now guards the driver, the bots, the scorecard and hash agreement.

**Spawn shield against instant deliveries** (found by Astra's review of 7cced819). A Line resolves its
hit inside the caster's input, before the shield used to take its baseline. The shield is now captured
before any input, and only a cast by the shielded Artificer itself releases it for that tick.
`crates/content/tests/live_trial_shield.rs` fires a real Line from either seat with the timeline
shifted by 60 ticks, so both input orders run:
- shield ticks 30 and 120 (the last protective tick): no HP lost, no Damage event;
- tick 121: the same Line lands;
- the victim casting on the same tick: the Line lands.
With the old ordering the test fails ("no HP lost", left 12, right 0).

**Slow frames.** The first rendered P2P walk ran two pages under software rendering at a few frames a
second, and the host fell more than 10 s behind its own sequencer ("Syncing..."). Each frame now runs at
least the ticks its time produced, and catch-up gets three quarters of the frame (12–120 ms).
`live_trial_slow_frames_keep_pace_with_the_sequencer` checks 4 frames a second natively.

**Final gate** on the branch rebased onto bfff1dca:
- `scripts/ci.sh` on 4155940b:
  - fmt, deps, licenses, wasm-bindgen, browser storage, and clippy for the workspace and wasm32 net:
    all green.
  - Headless tests: 1025 passed, including the 50,000-iteration restore fuzzer. Doc tests: 58 passed.
    net wss: 3 passed.
  - The run stopped at the native client stage on one timing-sensitive assertion in my new test,
    fixed in c59c5c03.
- Re-run on the rebased tree (`view.rs`, scripts and ledgers differ from 4155940b): fmt; workspace
  clippy; `cargo nextest run -p client` (329 passed); `-p ui --test walk` (4 passed); `trunk build`;
  `scripts/p2p-proof.sh` (all green: same hash trail, same outcome, HostLeft, no console errors).
- Browser walks, muted headless Chromium pinned to four cores, on the rebuilt `dist/`:
  - `tests/ui/real/suite_f_live_trial.json` at 1280×720: four seats to post-match, 41 steps, 0 layout
    findings, 0 console errors. Pips show on every card, and the post-match card records dealt,
    environment damage, KOs and the cast log.
  - `ui-walk --p2p --live`: a WebRTC Live Trial of 11,520 ticks, with the same outcome and identical live
    hashes at all 96 checkpoints on both pages; HostLeft and clipboard parts pass; 0 console errors.
  - `ui-walk --e2e --live`: two pages over two local relays and the dev proxy. The guest's socket is
    dropped at tick 609 and it reconnects in 1.2 s. The match runs 11,056 ticks with identical live
    hashes at all 93 checkpoints, and both pages clear the seat token; 0 console errors.

Known gaps (backlog):
- The post-match cast log stamps every Live cast 0:00, because it groups by turn.
- Phone tick cost on a real device is unmeasured.
