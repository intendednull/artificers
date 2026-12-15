# QA1 LLM playtest report

Date 2026-12-10. Binary: `target/release/sp` built from branch `qa1-llm-playtest` (main at 8d5b788, SIM_VERSION 6).
Evidence: `playtests/<match>/` (match.json, log.jsonl, trail.jsonl, meta.json, transcript.md).

## Gate result

| criterion | result |
| :--- | :--- |
| No crashes / errors | PASS (errors 0 in all 4) |
| No invariant violations | PASS (0) |
| No softlocks (engine) | PASS: every match reached its normal end. One *positional* trap (F1) is a game-design softlock for the player, not an engine stall |
| Determinism (replay-check) | PASS, all 4 replay to identical hash trails |
| Matches complete | PASS (4/4) |

## Matches

| match | models | map | seed | result | turns | plans acc | rejected | failed steps | violations | errors | replay |
| :--- | :--- | :--- | ---: | :--- | ---: | :--- | :--- | :--- | ---: | ---: | :--- |
| m1-haiku-vs-bot | Claude Haiku 5.5 (seat 1) v bot:tactical | drowned_apothecary | 11 | bot wins (Haiku burned to death by lava tide, r12) | 24 | [12,0] | [0,0] | [2,0] | 0 | 0 | ok |
| m2-sonnet-vs-bot | Claude Sonnet 5.5 (seat 1) v bot:tactical | gallows_bridges | 12 | bot wins (Sonnet rang out into the abyss, r3) | 5 | [3,0] | [0,0] | [0,0] | 0 | 0 | ok |
| m3-neon-vs-bot | Gemini 4 Neon (seat 1, file-driven) v bot:tactical | gallows_bridges | 13 | Neon wins (ring-out off right edge, r4) | 8 | [4,0] | [0,0] | [0,0] | 0 | 0 | ok |
| m4-neon-vs-haiku | Gemini 4 Neon (seat 1, file-driven) v Haiku 5.5 (seat 2) | drowned_apothecary | 14 | Neon wins (Haiku rang out off right edge, r4) | 8 | [4,4] | [0,1] | [1,1] | 0 | 0 | ok |

The single rejected plan (m4 seat 2) was Haiku submitting on seat 1's turn: expected rejection.
Process notes: Gemini sessions cannot run shell, so the coordinator ran `artificers-cli match act/observe` and passed plans via `plan.json` / `obs.txt`; no stalls over 10 min. Wizard lifetimes were short (5, 8, 8 turns) except m1.

## Findings

Severity is the playtesters' own, lightly merged. Repro is DIR + turn from the observation.

| # | severity | kind | repro (DIR, turn) | finding | model |
| :--- | :--- | :--- | :--- | :--- | :--- |
| F1 | blocker | softlock (positional) | m1, T20 | Boxed in at [230,253] (metal left, stone above/right, lava 2 px below); hover up/left did nothing despite hover 100; lava tide burned 30/turn to death. No escape or warning. | Haiku |
| F2 | major | bug | m1 T22; m4 T2,T4 | Hover into a wall returns "ok" but does not move (m4: "hover left 40" went straight up); move_to reported "no hover fuel" while observe showed hover 100. Blocked steps are not marked partial. | Haiku |
| F3 | major | confusing | m1 T4,6,8,14,16; m2 T1-3,T5; m4 T4,T6 | Reported "ended at" position after hover/move differs from the real position next turn: retreat/chaos lets the wizard fall (+12 Impact fall damage not shown in step output). Plans that end hovering with retreat "stay" are fatal over pits (m2 T5 ring-out into the abyss, instant loss) with no warning, although move_to "refuses unsafe drops". | Haiku, Sonnet, Neon |
| F4 | major | bug | m4 T8 | Wizard rang out at x=516 on a 512-px map after "hover right 30" (ended [477,69], rang out [516,144]); m3 T8 also horizontal right-edge ring-out, not described in the primer (bottom only). Check map-edge clamping/ring-out rules. | Haiku, Neon |
| F5 | major | unfun | m2 T1; m1 T3-19; m4 T2-8 | Enemy is unreachable from spawn on both maps: metal/stone dividers (m1 x216-231, m4 x168-183/328-343/440-447, m2 central pillar) block straight shots; heavy mortar (grav 150%) lands ~90-130 px; m4 W2 was pinned for 6 turns on a ledge [447,113] with 100 unusable mana. | all |
| F6 | major | unfun | m3 T7-8 | One grazing spark bolt on a wood tower caused 68 Burn in the non-interactive chaos phase plus 12 more (120→40) with no source breakdown. | Neon |
| F7 | major | bug | m3 T2 | `local` ASCII map near the left edge prints an unclamped `top-left [-12,111]` while rendering from x=0, so coordinates are off by 6 columns. | Neon |
| F8 | major | confusing | m4 T1 | `move_to` silently aborted at a ledge (did not hover across a 56 px gap), logged nothing in events, and the following cast fired from the wrong spot into own platform. Gap/hover behaviour not documented. | Neon |
| F9 | major | confusing | m1 T20 | `preview` simulates from the current position, not after the plan's movement steps (self-hit of 31 from a lob into an adjacent wall); m4 T6 preview reports a self-hit "on wizard W2" for a point-blank wall shot. | Haiku |
| F10 | minor | bug | m1 T12 | Rules list wand 3 blast r9, cast reported explosion r12 (on_impact flask?). | Haiku |
| F11 | minor | confusing | m1 T14; m3 T2,T4,T6 | Direct hits log "impact [..] on Air" (cell behind the wizard) while damage is applied; expected "on W2". | Haiku, Neon |
| F12 | minor | confusing | m1 T4 | Wand 4 preview labelled "instant ray" yet "no impact within first 0.6 s". Previews are only 0.6 s; cannot judge whether a shot clears a wall (m2 T3). | Haiku, Sonnet |
| F13 | minor | confusing | m2 T5 | Ten "explosion r4" events with no cause (gunpowder chain); events omit cause and swift details ("used the swift utility" with no name/aim, m3 T8); opponent moves not in events. | Sonnet, Neon |
| F14 | minor | bug | m3 T6,T8 | Observation's example command adds +20° to bearing without wrapping: `--aim 376`, `--aim 365`. | Neon |
| F15 | minor | bug | m3 post-match | observe after MATCH OVER still prints "not your turn" and the full options. | Neon |
| F16 | minor | unfun | m3 T1-7 | Bot sits on the far-right cliff edge [496,129] after 3 hits and never moves; ring-out was trivial. Bot also fires into stone repeatedly (m1 T3-19). | Neon, Haiku |
| F17 | polish | confusing | all | Observation lacks base gravity / power→speed units for computing arcs; `skyline` is all zeros under a stone roof; 8×8 map downsample hides thin supports (floating oil, m3 T8) and a wizard glyph overwrote a wall cell; file-only mode still suggests `artificers-cli match preview`. | Neon |
| F18 | polish | unfun | m4 T4 | Passing at the 100 mana cap silently wastes the turn's income. | Haiku |

## Coordinator observations

- Determinism, replay and engine stability were clean: 45 turns across four matches with 0 errors/violations.
- Both human-readable obs formats worked for three different models with no plan rejections other than the wrong-seat case. Models used `preview` to calibrate and it was effective (Neon hit three times in a row on m3).
- Biggest quality themes: (1) movement feedback (F2, F3, F8) does not tell the player where they will actually stand; (2) map geometry makes the first few turns dead (F5); (3) lava-tide and fire damage are opaque (F1, F6).
