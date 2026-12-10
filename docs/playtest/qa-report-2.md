# QA2 LLM playtest report

Date 2026-12-10. Binary `target/release/sp` from branch `qa2-llm-playtest` (main at 31aea57, SIM_VERSION 8), `rustc 1.97.1`.
Evidence: `playtests/r2-<match>/` (match.json, log.jsonl, trail.jsonl, meta.json, transcript.md). Same four pairings and seeds (11-14) as QA1.

## Gate result

| criterion | result |
| :--- | :--- |
| No crashes / errors | PASS (errors 0 in all 4) |
| No invariant violations | PASS (0) |
| No engine softlocks | PASS: all 4 reached MATCH OVER. Two near-stalls were ours (coordinator did not prompt Neon in m4 T7; Sonnet stopped early in m2 and was told to continue). Positional stalemates are findings F2, F5 |
| Determinism (replay-check) | PASS, 4/4 replay to identical hash trails |
| Matches complete | PASS (4/4) |

## Matches

| match | models | map | seed | result | turns | plans acc | rejected | failed steps | viol. | err | replay |
| :--- | :--- | :--- | ---: | :--- | ---: | :--- | :--- | :--- | ---: | ---: | :--- |
| r2-m1 | Haiku 5.5 (s1) v bot:tactical | drowned_apothecary | 11 | bot wins (W1 burned to 0 on a collapsed wood floor, r6) | 12 | [6,0] | [0,0] | [0,0] | 0 | 0 | ok |
| r2-m2 | Sonnet 5.5 (s1) v bot:tactical | gallows_bridges | 12 | Sonnet wins (W2 died to lava tide; W2 never left its pocket) | 38 | [19,0] | [0,0] | [3,0] | 0 | 0 | ok |
| r2-m3 | Gemini 4 Neon (s1, file) v bot:tactical | gallows_bridges | 13 | bot wins (W1 burned to 0 in chaos, r6) | 12 | [6,0] | [1,0]* | [0,0] | 0 | 0 | ok |
| r2-m4 | Neon (s1, file) v Haiku (s2) | drowned_apothecary | 14 | Haiku wins (direct lob on 20-HP W1, r4) | 8 | [4,4] | [0,0] | [0,0] | 0 | 0 | ok |

\* The one rejection was a malformed `end_turn` plan sent by the coordinator while probing F1 below (not a playtester error).
Neon needed ~1 coordinator round-trip per turn; no turn exceeded 10 min.

## Round 1 vs round 2

| | QA1 | QA2 |
| :--- | :--- | :--- |
| Turns (m1..m4) | 24, 5, 8, 8 | 12, 38, 12, 8 |
| Results | bot, bot, Neon, Neon | bot, Sonnet, bot, Haiku |
| Rejected plans | 1 (wrong seat) | 0 from playtesters |
| Wizard deaths by | lava tide, ring-out x3 | fire x3 (m1, m3, m4 near-lethal), lava tide x1, direct hit x1 |

Status of QA1's F1-F18 (judged from playtester reports; "not seen" = not exercised, not proof):

| status | findings |
| :--- | :--- |
| Fixed | F4 (side ring-out: none seen), F9 (`preview --plan` exists and was used; but see N3), F13 partly (damage lines now name causes: "touching Fire", "Burning status", "tide", "fall"), F8 partly (a failed `move_to` now reports PARTIAL/FAILED with a reason) |
| Still seen | F3 (position reported vs real, see N1), F5 (gallows_bridges: bot sits unreachable in its edge pocket; m1 mortar cannot reach W2), F6 (fire damage swingy: 45-78 Burn in a turn; cause now named, magnitude unchanged), F10 (blast r9 listed, r12 observed), F12 (0.6 s default preview hides shots; `--ticks 180` needed), F16 (bot repeats identical shot / never repositions), F17 (2x2 local map aliasing) |
| Improved, not fully | F1 (no boxed-in lava death, but `move_to` "stuck for 40 ticks" with open air shown; N5) |
| Not seen / not exercised | F2, F7, F11, F14, F15, F18 |
| New | N1-N9 below |

## Findings (QA2)

| # | severity | kind | repro (DIR, turn) | finding | model |
| :--- | :--- | :--- | :--- | :--- | :--- |
| N1 | major | bug / confusing | m2 T1-T2; m3 T2, T6 | Retreat policies move the wizard huge distances with no event: m2 `flee` took W1 [142,119]->[9,172] and W2 [371,119]->[503,172] (both ended in edge stone pockets, W1 embedded with walk_room 0/0); m3 `retreat:"right"` went 184 px over a 37 px tower, `retreat:"left"` 227 px. Events say "stayed at ...". `settled` can also be mid-fall (m4 T5: W2 [404,145] vs real [404,205]). | Sonnet, Neon, Haiku |
| N2 | major | bug | m3 T11-T12 | W1 reached 0 HP in T11 chaos ("settled: W1 down") yet was still handed T12 ("YOUR TURN", hp 0, knocked_out true) and took 12 more Burn; the match ended only after the dead wizard ended its turn. Death/win check seems to run one turn late for burn kills. | coordinator |
| N3 | major | bug | m2 T7 | `preview --plan` showed no self-hit; the real act landed the lob on W1 at [303,115] (24+9 and Burn). `move_to` "ended at [298,120]", real [294,119]. Preview rehearsal and real run diverge. | Sonnet |
| N4 | major | unfun | m1 T12; m3 T11; m4 T4-T6 | Fire on wood floors: m1 W1 35->0 with no damage line when the floor burned away (fall into [102,234]); m4 W2 took 52 Burn in one chaos step, W1 45+; wizards on wood with a fire-trail spark are nearly dead in a turn, with no warning in the observation. | Haiku, Neon |
| N5 | major | softlock (positional) | m2 T9-T13 | From [253,106] on Ash, `move_to` to two targets returned "stuck for 40 ticks" while the local map showed open air left; walk_room 0/23. Two turns lost. | Sonnet |
| N6 | major | unfun | m2 T5-T38; m3 T9+ | Gallows_bridges stalemate: bot parks in the pocket [503,172] and fires the same wand-1 shot (92 deg, 35%) at its own cover stone every turn; lobs land 38-50 px short or leave the map. Match decided only by the lava tide (W1 on high ground took none). | Sonnet, Neon |
| N7 | major | unfun | m1 T2-T10 | Drowned_apothecary: heavy mortar cannot reach W2 from the left spawn (tower at x~144-151, platform x~280); only a hover-up level spark line reaches, a symmetric 12-per-turn trade the first-striker wins. | Haiku |
| N8 | minor | bug | m1 T10 | `retreat {"to":[x,y]}` did not hold the target (settled at the "stay" position); m4 overshoots by ~2 px. | Haiku, Neon |
| N9 | minor | confusing | m4 T7-T8; m4 T5-T6 | Falls without a damage line (70-90 px drops, e.g. [260,168]->[354,260]); "round" increments every two turns with no round event; event order puts `settled` after next `to act`, and `cast` before `moved`. | Haiku, Neon |
| N10 | minor | confusing | m1 T12 | `swift gust_wave` logs only "used swift", no aim/effect. Same as QA1 F13 remainder. | Haiku |
| N11 | minor | bug | m4 T6 | `move_to` to an exact footing point (262,168) used all fuel (PARTIAL, ended [294,253]); neighbouring targets worked. | Haiku |
| N12 | polish | confusing | m3 T4-T10 | Neon suspected its own casts "vanished" (no impact/OOB event) for shots that leave the map or fly far; projectiles crossing the edge produce no event. Wand 4 is typed `material_brush` but has projectile stats; primer calls brush instant. `stains.Burning:50` unexplained. | Neon |

## Coordinator observations

- Engine stability is clean again: 70 turns, 0 errors/violations, all replays identical.
- The map redesign fixed dead openings on drowned_apothecary (turn-1 shots landed in m1 and m4) but the gallows_bridges pocket makes the bot unreachable and the tide the only winner.
- The dominant new theme is fire/wood lethality plus silent retreat travel (N1, N4): both produce deaths the player cannot see coming.
- Process: file-driven Neon works but is turn-by-turn serialized; double-prompting an agent produced duplicate plan files (guarded by moving plan.json after each act).
