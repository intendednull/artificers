# QA3 LLM playtest report

Date 2026-12-11. Binaries `target/debug/sp` (`--features online`) and `target/debug/relay` from branch `qa3-playtest` (main at `62f9e1b`, `SIM_VERSION 10`), `rustc 1.97.1 (8bab26f4f 2026-07-14)`.
Player: Gemini 4 Neon (playing LLM seats directly via `artificers-cli match observe|preview|act|status` with `--detail brief`, using `--detail standard` once per map for layout).
Evidence: `playtests/r3-m1-neon-vs-tactical-apothecary/`, `playtests/r3-m2-neon-vs-tactical-gallows/`, `playtests/r3-m3-neon-online-vs-easy/` (`match.json`, `start.json`, `log.jsonl`, `trail.jsonl`, `meta.json`, `transcript.md`, plus `join.json` and `blobs/` for the online match). Targeted probes for Wet/Oiled scaling, OOB sky shots, non-damaging drops and ceiling wedges were run in `/tmp/r3-probes/` (`p1-oob`, `p2-wet`, `p3-fall`).

## Gate result

| criterion | result |
| :--- | :--- |
| Matches complete | PASS (3/3 reached MATCH OVER) |
| No crashes / errors | PASS (errors 0 in all 3) |
| No rule / invariant violations | PASS (0 invariant violations; 0 rejected plans; 0 failed steps) |
| No engine softlocks | PASS (all 3 completed cleanly in 5–7 turns; online relay host & joiner both exited 0) |
| Determinism (`replay-check`) | PASS (3/3 replay to identical hash trails; online host and joiner produced byte-identical `log.jsonl`, `trail.jsonl`, `start.json`, final hash `2e46584105c7586e`) |

## Matches

Output of `./target/debug/artificers-cli match summarize playtests/r3-m1-neon-vs-tactical-apothecary playtests/r3-m2-neon-vs-tactical-gallows playtests/r3-m3-neon-online-vs-easy`:

| match | map seed | seats | result | turns | plans | rejected | failed steps | violations | errors | replay |
| :--- | :--- | :--- | :--- | ---: | :--- | :--- | :--- | ---: | ---: | :--- |
| playtests/r3-m1-neon-vs-tactical-apothecary | drowned_apothecary 11 | llm v bot:tactical | team B wins (seat 2 bot:tactical) | 7 | [3, 0] | [0, 0] | [0, 0] | 0 | 0 | ok |
| playtests/r3-m2-neon-vs-tactical-gallows | gallows_bridges 12 | llm v bot:tactical | team A wins (seat 1 llm) | 7 | [4, 0] | [0, 0] | [0, 0] | 0 | 0 | ok |
| playtests/r3-m3-neon-online-vs-easy | relay level 4bedacd3 10014923198209305955 | remote v llm | team B wins (seat 2 llm) | 5 | [0, 3] | [0, 0] | [0, 0] | 0 | 0 | ok |

Damage taken, by source (`artificers-cli match summarize`):
- `playtests/r3-m1-neon-vs-tactical-apothecary`: W1 133 (66 seat 2 (hit), 30 Burning status, 20 fall, 16 seat 2 (blast), 1 touching Fire); W2 69 (42 seat 1 (hit), 10 Burning status, 9 seat 1 (blast), 8 Corroding status)
- `playtests/r3-m2-neon-vs-tactical-gallows`: W1 18 (18 seat 2 (hit)); W2 126 (72 seat 1 (hit), 24 inferno, 17 seat 1 (blast), 11 blast, 2 touching Fire)
- `playtests/r3-m3-neon-online-vs-easy`: W1 122 (50 Burning status, 30 seat 2 (hit), 25 touching Fire, 10 seat 2 (blast), 6 blast, 1 touching Ember)

Replay checks (`rustc 1.97.1 (8bab26f4f 2026-07-14)`):
- `r3-m1-neon-vs-tactical-apothecary`: `replay-check ok: the log (384 entries) replays to the same 7 turn hashes`
- `r3-m2-neon-vs-tactical-gallows`: `replay-check ok: the log (397 entries) replays to the same 7 turn hashes`
- `r3-m3-neon-online-vs-easy`: `replay-check ok: the log (198 entries) replays to the same 5 turn hashes`

### Online match commands (runbook check)

Exact commands executed for `r3-m3-neon-online-vs-easy`:

```bash
# 1. Build sp (with --features online) and relay
nix develop .#headless -c bash -c "rustc --version && cargo build -j 4 -p harness --features online -p relay"

# 2. Start local relay (background daemon)
mkdir -p /tmp/r3-m3-relay
RELAY_MACHINE_ID=qa3-solo RELAY_ADDR=127.0.0.1:18080 RELAY_INTERNAL_ADDR=127.0.0.1:18081 \
  RELAY_SIBLINGS="" RELAY_STATIC_DIR=/tmp/r3-m3-relay ./target/debug/relay

# 3. Host room with easy bot + 1 LLM Harness Slot (background)
./target/debug/artificers-cli host http://127.0.0.1:18080 --dir /tmp/r3-m3-host --bot easy \
  --map drowned_apothecary --llm-think 300 --name EasyHost
# Printed: ROOM 0Y5YPD / TOKEN seat 2 <32-hex-token>

# 4. Join LLM seat (no --bot, background)
./target/debug/artificers-cli join ws://127.0.0.1:18080 --room 0Y5YPD --token <32-hex-token> \
  --dir playtests/r3-m3-neon-online-vs-easy --name Neon

# 5. Play turn loop (identical to offline, plus --wait 300 while remote acts)
./target/debug/artificers-cli match status playtests/r3-m3-neon-online-vs-easy --wait 300
./target/debug/artificers-cli match observe playtests/r3-m3-neon-online-vs-easy --detail brief
./target/debug/artificers-cli match preview playtests/r3-m3-neon-online-vs-easy --wand 3 --aim 137 --power 1.0 --ticks 180 ...
./target/debug/artificers-cli match act playtests/r3-m3-neon-online-vs-easy --plan '<json>'
```

Runbook verdict: `docs/playtest/llm-playtest.md` and `docs/playtest/rules-primer.md` matched actual CLI behavior cleanly; every online command succeeded on the first attempt, and `diff` confirmed byte-identical `log.jsonl`, `trail.jsonl` and `start.json` between `/tmp/r3-m3-host` and `playtests/r3-m3-neon-online-vs-easy`.

## Verification of QA2 fixes (N1–N12) and P3b/P3c additions

| item | status | evidence / notes |
| :--- | :--- | :--- |
| **N1** bounded retreats & mid-fall `settled` | **verified** | Every retreat was bounded ≤ 72 px across and logged explicitly: m1 T1 (`13 px`), T2 (`45 px`), T6 (`47 px`); m2 T1 (`[142,119]->[70,138]`, exact `72 px`), T3 (`[132,119]->[204,124]`, exact `72 px`), T7 (`35 px`); m3 T1 (`31 px`); probe `p1-oob` T1 (`hover_left` bounded at `72 px`). Mid-fall `settled` now prints `still falling at [x, y] (a 'landed' line follows)` followed by `landed at [x, y]` (`p3-fall` T2–T3, `p2-wet` T6–T7). |
| **N2** turn-start burn KO ends match / skips turn at once | **verified** | Online match m3 T5: W1 had 18 HP with `Oiled` + `Burning`. When W2 passed (`end_turn`), W1 took `20 Burn (Burning status)`, `W1 knocked out at [124, 191]`, `match over: team B wins` immediately — no dead-wizard T6 was handed out. |
| **N3** preview equals real cast position | **verified** (caveat: R1) | `walk` + `cast` and grounded `move_to` + `cast` settled to the exact same origin in preview and real `act` (m1 T2 `[158,121]`, m1 T4 `[145,121]`, m2 T3 `[132,119]`, m2 T7 `[280,112]`, m3 T1 `[368,121]`, m3 T3 `[362,121]`), with impacts matching within 0–1 px. Even m1 T6's airborne `move_to` cast matched `[240, 154]` and impact within 1 px, but `preview --plan` missed the 20 HP landing fall damage (see **R1**). |
| **N4** fire on wood contact cap (≤ 20 HP/turn) | **verified** | m3 T1: W1 on burning Wood through 15 Brimstone chain explosions took `20 Burn (touching Fire)` (exact cap). m3 T2 took `5 Burn (touching Fire)` + `1 Burn (touching Ember)`; m1 T3 took `1 Burn (touching Fire)`. No 50–78 HP surprise wood-fire wipes occurred. |
| **N5** `move_to` escapes wedges / climbs ledges | **verified** (caveat: R5) | m2 T7 `move_to [280, 118]` climbed cleanly over the central gallows wall (`[140,119]->[280,112]`, `ok`); `p1-oob` T3 and `p2-wet` T3 climbed onto the gallows roof (`y=77`). When trapped 105 px below the wide Apothecary metal platform (`p3-fall` T4), it returned a clear `PARTIAL: stuck for 40 ticks 105 px from target (hover fuel used up)`. See **R5** on vertical arrival tolerance. |
| **N6** no Gallows edge pocket; Tactical repositions | **verified** | `gallows_bridges` outer spires are solid Stone flush to the map edges with flat Dirt + cairn (no edge pockets at `x=9`/`503`). After being blasted to `[496, 137]` on T1, `bot:tactical` had open sky, hit W1 on T2/T4, and on T6 walked forward 50 px (`[496,137]->[446,137]`) against `+0.35` headwind to land a direct hit instead of repeating dead shots. |
| **N7** turn-1 mortar reaches opponent on Apothecary | **verified** | m1 T1: W2 (`bot:tactical`) fired Wand 3 from spawn `[386, 121]` and directly hit W1 at `[129, 115]` (`24 Impact + 8 Blast`). m3 T1: from `[386, 121]`, Wand 3 landed 14 px from W1 without walking (inside r12 blast) and hit directly after a 15 px walk. |
| **N8** `retreat {"to":[x,y]}` holds target | **verified** (caveat: R3) | m2 T5 (`{"to":[142,119]}` -> `[140, 119]`, 2 px) and m3 T3 (`{"to":[375,121]}` -> `[377, 121]`, 2 px) both held within the 2 px spec. A target 5 px below a Brimstone surface in m1 T4 triggered a misleading "mid-air" snap down to `y=195` (see **R3**). |
| **N9** causal event order, round lines, non-damaging fall reason | **verified** (caveat: R2, R7) | `round N begins` appears every round; `moved`/`stayed` precedes `cast`; `settled` precedes next `to act`; `p3-fall` T3 printed `fell 188 px ([160, 121] -> [226, 265]) with no fall damage: hover thrust or liquid on the way breaks a fall`. Turn-start status damage still prints after `settled` under the prior turn number (see **R2**). |
| **N10** `swift` logs aim/effect | **verified** | m3 T1: step report logged `2. swift ok: gust_wave at 180.0° power 80%` and event logged `T1 W2 used swift gust_wave (a 60-degree cone 70 px long along its aim: shoves wizards and shots, clears gas, fans flames, pushes liquid)`. |
| **N11** `move_to` reaches footing points without burning all fuel | **verified** (caveat: R1, R5) | Gap-crossing (`m1` T6) and ledge-climbing (`m2` T7, `p1-oob` T3, `p2-wet` T3) `move_to` calls all returned `ok` without exhausting fuel. See **R1** and **R5** for landing fall damage and vertical tolerance edge cases. |
| **N12** OOB shot event, Wand 4 `instant` field, `stains` docs | **verified** (minor gap: R6) | Wand 4 now exposes `instant` with no misleading projectile speed/gravity/wind; `stains` thresholds and durations are clearly documented in the primer; horizontal OOB exits emit `shot left the map at [511, 86] (no impact)` (`p1-oob` T2) and `[511, 0]` (`p1-oob` T6). High-sky shots that expire/cap above `y=0` still emit no event (see **R6**). |
| **`danger` flag** (P3b) | **verified** | Triggered accurately for hot terrain (`"Acid 5 px"` / `"Acid 2 px"` in m1 T2 & m3 T3; `"Fire 4 px"` in `p2-wet` T7) and low HP (`"low hp"` on 18-HP W1 in m3 T5). See **R7** note on intact Crystal flasks. |
| **Wet / Oiled scaling** (P3c) | **verified** | Oiled doubled Burning status (`10 -> 20 Burn` in m1 T5, m3 T3/T5) and triggered `24 Burn (Inferno: fire on an Oiled coat)` in m2 T7. Wet halved Fire contact without rounding to zero (`15 Burn (touching Fire)` on Wet W1 in `p2-wet` T6) and doubled Electricity (`36 Shock (touching Electricity)` in `p2-wet` T5; `28 Shock (lightning arc)` = 2×14 in `p2-wet` T7). |

## New findings (Round 3)

| # | severity | kind | repro (DIR, turn) | owner | finding |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **R1** | **major** | bug / unfun | `playtests/r3-m1-neon-vs-tactical-apothecary`, T6 | agent / sim | **`move_to ok` self-inflicts 20 HP max fall damage on a 47 px net descent, with no warning in `preview --plan`.** From `[137, 115]`, `move_to {x: 240, y: 160}` hovered across the gap to the center platform (`y=162`, only 47 px below start) and returned `ok (ended at [240, 154])` while 8 px airborne; `preview --plan` printed no airborne/fall warning. On `act`, W1 cast from `[240, 154]`, touched down at `[240, 162]` during Retreat, and took `20 Impact (fall)` (maximum fall damage, apparently from the hover arc's apex or descent speed when `move_to` released thrust). The event also reported `T6 W1 moved [137, 115] -> [240, 162] in its action` (post-landing, not cast origin `[240, 154]`). Losing 20 HP unexpectedly directly swung the match into a T7 KO. |
| **R2** | **minor** | confusing | `playtests/r3-m1-neon-vs-tactical-apothecary` T2, T3; `playtests/r3-m3-neon-online-vs-easy` T1, T3 | agent / CLI | **Turn-start status damage prints *after* `settled` (whose HP already includes it) and carries the previous turn's tag.** E.g. m1 T2 prints `T2 settled: ... W2 at [400, 122] hp 69` (down 18 from 87) and *then* prints `T2 W2 took 10 Burn (Burning status)` and `T2 W2 took 8 Corrode (Corroding status)` before `T3 round 2 begins`. This looks like double-counted damage until the next turn's observation confirms W2 is still at 69 HP. |
| **R3** | **minor** | bug / confusing | `playtests/r3-m1-neon-vs-tactical-apothecary`, T4 | agent | **`retreat {"to":[x,y]}` treats a buried solid coordinate as "mid-air" and projects 74 px down through the floor.** Because a Brimstone mound raised the surface at `x=140` to `y=116`, `{"to":[140,121]}` (5 px inside solid Brimstone) printed `retreat target [140, 121] is mid-air; retreating to the footing under it at [140, 195]`. W1 stayed on the upper deck at `[138, 116]`, but the message and downward-only search are misleading when terrain has risen slightly. |
| **R4** | **minor** | bug | `playtests/r3-m1-neon-vs-tactical-apothecary` T1, T2, T7; `playtests/r3-m2-neon-vs-tactical-gallows` T1, T7; `playtests/r3-m3-neon-online-vs-easy` T1 | content / agent | **Wand 3 (`heavy_mortar`) blast radius mismatch persists (QA1 F10).** Observation lists `"blast_radius": 9`, while every actual detonation logs `explosion r12`. |
| **R5** | **minor** | bug / docs | `/tmp/r3-probes/p2-wet` T3; `/tmp/r3-probes/p1-oob` T3; `playtests/r3-m2-neon-vs-tactical-gallows` T7 (preview) | agent / docs | **`move_to` returns `ok` when ending 33–41 px above the target `y`.** The primer specifies `move_to` "arrives within 2 px across and 10 px up/down", but targeting `[250, 112]` or `[248, 118]` under the gallows roof climbed onto the roof (`y=77`, 35–41 px off vertically) and reported `move_to ok` instead of `PARTIAL`. |
| **R6** | **polish** | confusing | `/tmp/r3-probes/p1-oob` T1, T7; `/tmp/r3-probes/p2-wet` T5, T7 | sim / agent | **High-sky shots that expire or exit above the sky cap still vanish with no event (N12 residual); `lightning_arc` logs `impact [x, y] on Air`.** While horizontal exits log `shot left the map at [x, y] (no impact)` (`p1-oob` T2, T6), `wand 1` at `60° 100%` from `[142,119]` (T1) and `85° 100%` from `[248,77]` (T7) produced no expiry/OOB line at all. Separately, `lightning_arc` prints `impact [365, 0] on Air` / `impact [366, 116] on Air`. |
| **R7** | **polish** | confusing | `/tmp/r3-probes/p3-fall` T4; `playtests/r3-m1-neon-vs-tactical-apothecary` T2 | agent | **Non-damaging fall line prints turn-start coordinates instead of apex (`T4 W1 fell 78 px ([226, 265] -> [229, 265])`, `dy = 0`).** Also, `danger` flags Acid sealed inside unbroken Crystal flasks (`"Acid 5 px"` / `"Acid 2 px"` in m1 T2, m3 T3); accurate per the 8 px contact-material scan and useful as a fragility hint, though slightly ambiguous compared to loose Acid. |
| **R8** | **polish** | bug | CLI (`./target/debug/artificers-cli host --help`) | CLI | **`artificers-cli host --help` exits 2 with `artificers-cli host: --help needs a value`** (before printing usage), because `--help` hits the generic flag-value parser. |

## Fun and feel (player's point of view)

Round 3 felt **dramatically better** than Round 2 — genuinely fun, tactical, and legible:

- **Every turn had real agency.** On both maps, turn-1 mortars connected, `bot:tactical` played aggressively (pulling off a 56° right-wall bouncy Oil bank shot in m1 T5 and advancing 50 px into a `+0.35` headwind on Gallows in m2 T6), and there were zero positional stalemates.
- **Elemental combos felt rewarding and fair.** Setting up an Oil flask over the gallows on T5 and then vaulting the central tower with `move_to` on T7 to trigger a 75-HP Mortar + `Inferno` + Brimstone chain-reaction KO in m2 was a standout Noita-meets-Worms moment. Meanwhile, the 20-HP fire contact cap (N4) turned burning Wood from an instant coin-flip death into survivable, readable pressure (m3 T1/T2).
- **The CLI and online flow felt snappy and cohesive.** `preview --plan` was accurate enough to line up floor-rebound Oil trick shots (`m3` T3) and multi-step walk+cast plays with confidence, and playing the live relay seat via `artificers-cli join` + `artificers-cli match status --wait 300` felt indistinguishable from offline play.
- **Only real sour note:** `m1` T6's surprise 20-HP fall damage on a `move_to ok` across a 47 px drop (**R1**). Fixing `move_to` to brake/land gently (or having `preview --plan` warn when a move ends with lethal/damaging fall momentum) will remove the last unfair-feeling moment from this round.
