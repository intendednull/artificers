# QA4 LLM playtest report

> Historical record. Preview hostnames use reserved example domains.

Date 2026-12-11. Binary `$HOME/.cache/artificers-target/qa4/release/sp` (`--features online --release`) from branch `qa4-playtest` (`main` at `a774d75`, `SIM_VERSION 11`, `PROTO_VERSION 3`), `rustc 1.97.1 (8bab26f4f 2026-07-14)`.
Player: Gemini 4 Neon (playing LLM seats directly via `artificers-cli match observe|preview|act|status` with `--detail brief`, using `--detail standard` once per map for layout).
Evidence: `playtests/r4-m1-neon-vs-tactical-apothecary/`, `playtests/r4-m2-tactical-vs-neon-gallows/`, `playtests/r4-m3-neon-online-vs-easy/` (`match.json`, `start.json`, `log.jsonl`, `trail.jsonl`, `meta.json`, `transcript.md`, plus `join.json` and `blobs/` for the online match). Targeted probes for cooldown rejections, `artificers-cli match rules`, `artificers-cli host --help`, Gallows central keg rig, Vial spellbook (`0/1/1/0`), and Ignis `Napalm Brush` were run in `$HOME/.cache/artificers-target/qa4/playtest/probes/` (`p1-cd`, `p2-vial-keg`, `p3-vial`, `p4-napalm`).

## Gate result

| criterion | result |
| :--- | :--- |
| Matches complete | PASS (3/3 reached MATCH OVER) |
| No crashes / errors | PASS (errors 0 in all 3) |
| No rule / invariant violations | PASS (0 invariant violations; 0 rejected plans; 0 failed steps) |
| No engine softlocks | PASS (all 3 completed cleanly in 5–7 turns; live Fly relay host & joiner both exited 0 with 0 reconnects, 20 ms RTT) |
| Determinism (`replay-check`) | PASS (3/3 replay to identical hash trails; live online host and joiner produced byte-identical `log.jsonl`, `trail.jsonl`, `start.json`, final hash `5a27dbb1d97d2938`) |

## Matches

Output of `$HOME/.cache/artificers-target/qa4/release/artificers-cli match summarize playtests/r4-m1-neon-vs-tactical-apothecary playtests/r4-m2-tactical-vs-neon-gallows playtests/r4-m3-neon-online-vs-easy`:

| match | map seed | seats | result | turns | plans | rejected | failed steps | violations | errors | replay |
| :--- | :--- | :--- | :--- | ---: | :--- | :--- | :--- | ---: | ---: | :--- |
| playtests/r4-m1-neon-vs-tactical-apothecary | drowned_apothecary 41 | llm v bot:tactical | team B wins (seat 2 bot:tactical) | 7 | [3, 0] | [0, 0] | [0, 0] | 0 | 0 | ok |
| playtests/r4-m2-tactical-vs-neon-gallows | gallows_bridges 42 | bot:tactical v llm | team A wins (seat 1 bot:tactical) | 5 | [0, 2] | [0, 0] | [0, 0] | 0 | 0 | ok |
| playtests/r4-m3-neon-online-vs-easy | relay level 01176897 10989926233163379172 | remote v llm | team B wins (seat 2 llm) | 6 | [0, 3] | [0, 0] | [0, 0] | 0 | 0 | ok |

Spellbooks played:
- `r4-m1`: `ignis` (seat 1 LLM) vs `ignis` (seat 2 `bot:tactical`) on `drowned_apothecary` (seed 41).
- `r4-m2`: `ignis` (seat 1 `bot:tactical`) vs `volta` (seat 2 LLM) on `gallows_bridges` (seed 42).
- `r4-m3`: default `ignis` (seat 1 `bot:easy` host) vs `ignis` (seat 2 LLM joiner) on `gallows_bridges` over live `https://preview-one.example`.

Damage taken, by source (`artificers-cli match summarize`):
- `playtests/r4-m1-neon-vs-tactical-apothecary`: W1 134 (50 Burning status, 41 touching Fire, 24 inferno, 12 seat 2 (hit), 7 seat 2 (blast)); W2 63 (36 seat 1 (hit), 11 touching Fire, 10 seat 1 (blast), 5 blast, 1 touching Ember)
- `playtests/r4-m2-tactical-vs-neon-gallows`: W1 66 (36 touching Electricity, 30 seat 2 (hit)); W2 122 (30 Burning status, 30 seat 1 (hit), 24 inferno, 17 blast, 9 fall, 8 seat 1 (blast), 4 touching Fire)
- `playtests/r4-m3-neon-online-vs-easy`: W1 120 (42 seat 2 (hit), 30 Burning status, 24 inferno, 15 touching Fire, 8 seat 2 (blast), 1 touching Ember); W2 46 (24 touching Fire, 20 Burning status, 2 touching Ember)

Replay checks (`rustc 1.97.1 (8bab26f4f 2026-07-14)`):
- `playtests/r4-m1-neon-vs-tactical-apothecary`: `replay-check ok: the log (425 entries) replays to the same 7 turn hashes`
- `playtests/r4-m2-tactical-vs-neon-gallows`: `replay-check ok: the log (311 entries) replays to the same 5 turn hashes`
- `playtests/r4-m3-neon-online-vs-easy`: `replay-check ok: the log (328 entries) replays to the same 6 turn hashes`

### Online match commands (live deploy `https://preview-one.example`)

Exact commands executed for `r4-m3-neon-online-vs-easy` (seat claim token redacted as `<token>`):

```bash
# 1. Build sp once with --features online --release
nix develop .#headless -c env CARGO_TARGET_DIR=$HOME/.cache/artificers-target/qa4 \
  nice -n 10 cargo build -j 4 -p harness --features online --release

# 2. Host room on live Fly deploy with easy bot + 1 LLM Harness Slot
SP=$HOME/.cache/artificers-target/qa4/release/sp
$SP host https://preview-one.example --dir $HOME/.cache/artificers-target/qa4/playtest/r4-m3-host \
  --bot easy --map gallows_bridges --llm-think 300 --name EasyHost
# Printed: ROOM A7PD2Y / URL wss://preview-one.example/ws?room=A7PD2Y / TOKEN seat 2 <token>

# 3. Join LLM seat over wss://
$SP join wss://preview-one.example --room A7PD2Y --token <token> \
  --dir $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy --name Neon

# 4. Play turn loop (identical to offline, plus --wait 300 while remote acts)
$SP match observe $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy --detail brief
$SP match preview $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy --ticks 120 --plan '<json>'
$SP match act $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy --plan '<json>'
$SP match status $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy --wait 300

# 5. Confirm host and joiner logs are byte-identical
diff -s $HOME/.cache/artificers-target/qa4/playtest/r4-m3-host/log.jsonl \
        $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy/log.jsonl
diff -s $HOME/.cache/artificers-target/qa4/playtest/r4-m3-host/trail.jsonl \
        $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy/trail.jsonl
diff -s $HOME/.cache/artificers-target/qa4/playtest/r4-m3-host/start.json \
        $HOME/.cache/artificers-target/qa4/playtest/r4-m3-neon-online-vs-easy/start.json
```

Online verdict: `artificers-cli host https://preview-one.example` and `artificers-cli join wss://preview-one.example` connected on the first attempt (20 ms RTT, 0 reconnects), both processes exited 0 with `6 turn hashes, final 5a27dbb1d97d2938`, and `diff -s` confirmed byte-identical `log.jsonl`, `trail.jsonl`, and `start.json`.

## Verification of M1, C4 and QA3 fixes

| item | status | evidence / notes |
| :--- | :--- | :--- |
| **M1** pure-cooldown JSON (`cooldown`, `cd`, `ready`) & tick-down | **verified** (UI nit: Q4-4) | Zero `mana`/`overcast` fields in brief/standard observations or `artificers-cli match rules` (only rules line 24 noting `(no mana, no Overcast)`). Ignis (`0/0/3/0`), Volta (`0/1/1/3`, new order `[1] Frost Prism, [2] Rainmaker, [3] Chain Bolt, [4] Thunderhead`), and Vial (`0/1/1/0`, probe `p3-vial`) emit accurate `cooldown`, `cd`, `ready`, and tick down by 1 each turn (`r4-m1` T4 `cd:3` → T6 `cd:2`; `r4-m3` T4 `cd:3` → T6 `cd:2`). |
| **M1** cooldown rejections | **verified** | Probe `p1-cd`: `REJECTED (nothing was applied; the match is unchanged): step 1: wand 3 is on cooldown for 3 more turns` and `step 1: the swift utility is on cooldown for 1 more turn(s)`. Crystal clear. |
| **C4** chain reactions & overhead rigs | **verified** (nit: Q4-7) | Deliberately triggered: (1) `r4-m1` T2 mortar into W2's shelf + inner keg → `14 chain explosions r6-7` (51 HP total, dropped W2 into basin); (2) `r4-m1` T6 Ember Dart into right overhead chandelier Wood plank `[282, 45]` → `7 chain explosions r6-7` from `[255, 39]` down to center Brimstone `[303, 170]`; (3) `r4-m3` T4 bank-shot Oil Pitcher onto Burning W1 + T6 Ember Dart → `20 Burn` + `12 Impact + 24 Inferno` exact lethal KO; (4) `p2-vial-keg` T1/T2 central Gallows keg + left spire keg (`7 + 4 chain explosions r6`); (5) `p3-vial` T2 `Volatile Gel` → `117 chain explosions r6-8` (54 HP total, fair). Zero surprise 120→0 one-shots. |
| **QA3 R1** `preview --plan` airborne fall warning | **verified** (caveat: Q4-2) | `r4-m3` T4 hover previews explicitly warned `WARNING: you end your moves airborne over a drop of more than 60 px (or the abyss) (11–20 HP fall damage on landing); your retreat will try to reach footing first`. |
| **QA3 R2** turn-start status damage tag & order | **verified** | `r4-m1` T2/T4/T6, `r4-m2` T2/T4, `r4-m3` T3/T4/T5/T6 all log turn-start `Burning status` after prior `settled` with the *new* turn tag `T<n>`. |
| **QA3 R4** Wand 3 `blast_radius` match | **verified** | Observation reports `"blast_radius": 14` and detonation logs `explosion r14`. |
| **QA3 R6** `lightning_arc` `impact on Air` | **verified** | `r4-m2` T2 `Thunderhead` arc logged `T2 shot stopped at [67, 0]` instead of `impact [67, 0] on Air`. |
| **QA3 R7** non-damaging fall apex coords | **verified** | `r4-m1` T3 logged `T3 W2 fell 71 px ([370, 189] -> [338, 260])` using the actual hover apex `[370, 189]`. |
| **QA3 R8** `artificers-cli host --help` | **verified** | Probe `p1-cd`: `$SP host --help` exits 0 and prints full `artificers-cli join`/`artificers-cli host` usage. |

## New findings (Round 4)

| # | severity | kind | repro (DIR, turn) | owner | finding |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Q4-1** | **major** | unfun / balance | `playtests/r4-m2-tactical-vs-neon-gallows` T1; `playtests/r4-m1-neon-vs-tactical-apothecary` T1 | creative / sim / content | **Seat 1 Turn-1 alpha strike is overwhelming under M1 + C4 (70 HP + 137 px knockback on Gallows before seat 2 acts).** In `r4-m2` T1, seat 1 (`bot:tactical`, Ignis) fired ready 3-CD `Brimstone Mortar` from spawn `[142, 119]` (`40.0° power 100%`) directly onto W2 at `[371, 112]`: `24 Impact + 8 Blast (r14) + 17 Blast (5 chain explosions r7) + 2 Burn (touching Fire) + 9 Impact (fall) + 10 Burn (T2 Burning status) = 70 HP` (120 → 50 HP), knocking W2 to the far-right wall `[508, 127]` with no LOS before seat 2 ever touched a button. Even after seat 2 landed a 54-HP `Thunderhead` on T2 and 12-HP `Frost Prism` on T4, W2 died on T5. Similarly in `r4-m1` T1, the opening mortar (`16 chain explosions r6-7`) deleted W1's entire wooden deck and dealt 38 HP by T2 start. Directly explains the soak's 70/100 seat-1 win edge. |
| **Q4-2** | **minor** | bug / confusing | `playtests/r4-m2-tactical-vs-neon-gallows` T2 (previews and `act`) | agent | **`blink_step` reports pre-teleport coordinates and `moved [+0, +0]` in both `preview --plan` and `act`, hiding the destination and bypassing airborne warnings.** In `r4-m2` T2, `2. swift ok: blink_step at 140.0° power 100% (ended at [372, 117], moved [+0, +0])` is immediately followed by `3. cast ok (ended at [315, 69], moved [+0, +0])` — a 74-px teleport mid-air over the gallows roof that neither `swift`'s step report nor `preview`'s airborne/fall check reflects. Earlier from `[508, 127]`, `blink_step` reported `(ends at [508, 127])`, making it look like a no-op. |
| **Q4-3** | **minor** | bug / confusing | `playtests/r4-m2-tactical-vs-neon-gallows` T2 (previews of `wand 4`) | agent | **`artificers-cli match preview` misreports `airburst` triggers (`Thunderhead`) as `no impact within 120 ticks (2.0 s); the shot flies on from the last point`.** Previewing Volta's `wand 4` (`spark_bolt + airburst + flask[Water] + on_impact + lightning_arc`) at `172.0° power 75%` or `175.0° power 45%` ended at the apex (`[141, 57]` in ~28 ticks / `[279, 67]` in ~10 ticks) when `airburst` consumed the projectile, yet printed `no impact within 120 ticks (2.0 s); the shot flies on from the last point`. Should report `airburst after N ticks at [x, y]`. |
| **Q4-4** | **minor** | confusing | All 3 matches (`r4-m1` T2/T4/T6, `r4-m2` T4, `r4-m3` T2/T4/T6); probe `p1-cd` T4 | agent / CLI | **`--detail brief` `YOUR OPTIONS` uses `cd <base>` for base cooldown, colliding with JSON `"cd"` (turns left) and producing `swift: blink_step, cd 2, cd 2 left` and `wand 3: ..., cd 3, on cooldown 2 more turn(s)`.** In JSON, `"cooldown"` is base cooldown and `"cd"` is remaining turns (`"cooldown":3,"cd":2`). `--detail standard` prints `cooldown 3, READY`, matching JSON, whereas `--detail brief` abbreviates base cooldown to `cd`, producing jarring lines like `swift: gust_wave, cd 1, READY` and `swift: blink_step, cd 2, cd 2 left`. |
| **Q4-5** | **minor** | unfun / balance | `$HOME/.cache/artificers-target/qa4/playtest/probes/p4-napalm` T1–T3 | content / sim | **Ignis Wand 4 (`Napalm Brush`, 0 CD) self-Oils the caster and triggers a 54-HP self-Inferno even with immediate retreat.** Casting `wand 4` forward at `15.0° power 100%` with `retreat: "left"` immediately applied `T1 W1 is now Oiled` to the caster; 1.5 s later its `timed_fuse + spark_bolt` ignited the stream and dealt `24 Burn (Inferno)` + `20 Burn (touching Fire)` + `10 Burn (Burning)` = **54 self-damage** while burning out W1's own floor. With `Ember Dart` and `Oil Pitcher` both at 0 CD and full-map range under M1, `Napalm Brush` is currently never worth casting. |
| **Q4-6** | **minor** | bug / confusing | `playtests/r4-m1-neon-vs-tactical-apothecary` T7 | sim | **Fatal Intro/early-Action CA damage to a *non-active* wizard does not end the turn/match until `Chaos`/`Resolve`.** At T7 start (W2's turn), spreading fire hit 30-HP Oiled W1 for `24 Burn (Inferno)` + `20 Burn (touching Fire)` (0 HP) *before* W2 acted, yet W2 still spent a full action (`T7 W2 cast wand 1 at 0.0° power 35%` into Ash `[354, 268]`, retreated) before `T7 chaos resolves` → `T7 W1 knocked out at [223, 163]` → `match over`. QA3 N2 fixed active-wizard turn-start burn KO; non-active lethal CA damage before Action still plays out a dead turn. |
| **Q4-7** | **polish** | confusing | `$HOME/.cache/artificers-target/qa4/playtest/probes/p1-cd` T2; `playtests/r4-m1-neon-vs-tactical-apothecary` T2; `playtests/r4-m2-tactical-vs-neon-gallows` T1 | agent | **Direct crater gunpowder secondaries (`by = Some(seat)`) emit ungrouped `explosion r6 at [x, y]` lines, while fire-ignited chain blasts omit `by seat N`.** In `p1-cd` T2, a direct mortar hit on the Apothecary keg printed 4 separate `T2 explosion r6 at [330, 124..126]` lines before collapsing the 7 CA-ignited blasts into `T2 7 chain explosions r7 ...`; on a larger keg burst this can crowd out `--detail brief`'s 12-line `events` window. Meanwhile CA-ignited chain blast damage (`5 Blast` in `r4-m1` T2, `17 Blast` in `r4-m2` T1, `24 Blast` in `p3-vial` T2) is unattributed (`blast` in `summarize`), which is consistent with stateless CA cells but visibly splits attribution from direct crater secondaries. |
| **Q4-8** | **polish** | confusing | `playtests/r4-m1-neon-vs-tactical-apothecary` T1 → T2 | sim / agent | **Silent upward shift + Intro Fire damage between `T1 settled` and T2 Action with no `still falling` note.** `T1 settled` reported `W1 at [100, 109] hp 98` (no `still falling`), then T2 logged `T2 W1 took 10 Burn (Burning status)`, `T2 W1 to act`, `T2 W1 took 6 Burn (touching Fire)`, and W1 began Action airborne (`grounded: false`) at `[100, 94]` — 15 px higher than `settled`, with no event explaining the movement or why Fire damage landed during the 1 s Intro. |

## Feel: pure cooldowns, chain reactions, and Seat 2

- **Pure cooldowns (M1) feel dramatically cleaner and more fun than mana.** Not having to do mental mana arithmetic or worry about bricking your last turn with an empty gauge immediately frees you to focus on positioning, angles, and combos. Every turn had a real shot thanks to the guaranteed 0-CD wand (`Ember Dart` / `Oil Pitcher` on Ignis, `Frost Prism` on Volta, `Floor-Eater` / `Pilot Light` on Vial), and the 3-turn cooldown on `Brimstone Mortar` / `Thunderhead` created a genuine rhythm: open big, then spend the next 2–3 turns executing 0/1-CD follow-ups (like `r4-m3`'s T4 bank-shot `Oil Pitcher` → T6 `Ember Dart` exact 36-HP Inferno finish while Mortar cooled down). Volta's new wand order (`[1] Frost Prism`, `[2] Rainmaker`, `[3] Chain Bolt`, `[4] Thunderhead`) reads naturally left-to-right. The only dud wand across the books tested is Ignis's **Napalm Brush** (slot 4, **Q4-5**), which self-Oils and self-Infernos the caster while being outranged by two other 0-CD wands.
- **Chain reactions (C4) feel electric, legible, and fair — never cheap 120→0 wipes.** Every single match and probe produced memorable Rube-Goldberg payoffs: blowing out W2's shelf + inner keg in `r4-m1` T2 (`14 chain explosions`, 51 HP), sniping the overhead chandelier wood shelf in `r4-m1` T6 (`7 chain explosions` cascading down into the center Brimstone mound — and hilariously backfiring onto our own Oiled deck!), `bot:tactical` banking a 35%-power Ember Dart into the right Gallows gunpowder corbel to finish us in `r4-m2` T5, and `Volatile Gel` detonating `117 chain explosions` in `p3-vial` for a punchy-but-survivable 54 HP. Event summaries (`N chain explosions r6-7 between ...`) read cleanly (modulo **Q4-7** for direct crater secondaries).
- **Seat 2 first-move edge feels genuinely punishing right now (**Q4-1**).** Playing Seat 2 on `gallows_bridges` (`r4-m2`) drove home why the soak went 70/100 for Seat 1: with C4's bigger `r14` Mortar and nearby gunpowder/wood chains, Seat 1 gets a free, uncontested Turn-1 spawn-to-spawn alpha strike (`70 HP` + `137 px` knockback in `r4-m2`; `38 HP` + total floor deletion in `r4-m1`) before Seat 2 has any chance to move into cover. Starting 3-CD heavy wands on `cd: 1` for Turn 1 (or shielding/repositioning spawns out of direct T1 mortar sightlines) would make Turn 1 an exciting setup turn instead of a coin-flip haymaker.
