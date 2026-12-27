# Moving the opening pair on three maps

The first two places move along their current ledge in Skyforge Aqueducts, Alchemist’s Cistern and Frozen Reliquary. No cell or other spawn changes. All six maps still offer a first-turn shot from either side. The other three keep their starts.

## Turn-based Tactical duels

Opener wins are per game including draws. Exact means no added error. Human aim here is an automated approximation using the league’s deterministic error (standard deviations 3° and 3 power points) on the outgoing cast after planning. The placement target is 45–60% for the opener with that error. Perfect aim still favors the opener on Skyforge and Cistern.

| Arena | Left foot before → after | Exact, of 80 | With error, of 80 | Independent with error, of 100 | Both error samples, final places |
| --- | --- | --- | --- | --- | --- |
| Skyforge Aqueducts | (108,145) → (102,145) | 54 → 57 | 52 → 42 | 67 → 51 | 93/180 (51.7%) |
| Alchemist’s Cistern | (126,141) → (135,141) | 63 → 58 | 49 → 42 | 55 → 49 | 91/180 (50.6%) |
| Frozen Reliquary | (124,137) → (116,137) | 59 → 43 | 52 → 42 | 58 → 56 | 98/180 (54.4%) |
| Acid Catacombs | (116,139) | 64 | 43 | 57 | 100/180 (55.6%) |
| Belltower Foundry | (214,246) | 53 | 38 | 51 | 89/180 (49.4%) |
| Sunken Orchard | (384,309) | 52 | 43 | 44 | 87/180 (48.3%) |

The independent sample is the check on selection. It used fresh seeds, with matching seat swaps on the old and new coordinates. Opener wins across the three changes fell from 180 to 156 in 300 games. The paired changes on Skyforge, Cistern and Frozen were −16, −6 and −2 percentage points, with standard errors of 6.6, 6.3 and 6.1 points when grouped by seed. The last two estimates have substantial uncertainty. The new Frozen result with exact aim also moved from 73.8% to 53.8%. The earlier observation that the second player won most games on Frozen did not recur with these books and rules.

Sunken Orchard fell one win below the band on the independent sample, with four draws (44/96 decided). Neither alternative near the spring improved the first sample with error. Belltower’s two nearer alternatives at x=196 and 203 moved the advantage to the second player. Acid Catacombs’ upper gallery could take a first shot but produced 32–34 turns per duel in the initial screen. Its middle ledge gives a shorter fight and closer results with error. Exact aim there remains a follow-up.

## Playability and other modes

At each position both sides had to hit the opponent or land within 16 pixels on turn one with the default book and calm wind. All six final positions passed. On the independent sample mean lengths with error were 9.2, 9.8 and 11.5 turns on the three moved maps, against 8.7, 9.3 and 11.3 before. No game in that sample ended with an opening knockout.

Each comparison with the `JSON` output folder set exports a playable level cartridge and a separate `-preview.png` showing the six Wardrobe sprites against the actual level palette. The chosen starts are on the stone-capped ice spire clear of the ice needle, on the Cistern’s stone shelf clear of the chute and on the aqueduct pier away from the magazine. The test `duel_lanes_and_safe_mirrored_teams` also checks six grounded Artificers at full health in 3v3 and Live after the opening second.

The multiplayer check swaps book assignments across sides at each seed. Six-seat 3v3 uses alternating teams and 3° / 3 power error. Live uses two seats with the Live Tactical bot. Count left wins, right wins and draws, regardless of the starting seat.

| Moved map | 3v3 before | 3v3 after | Live before | Live after |
| --- | --- | --- | --- | --- |
| Skyforge | 7–12–1 | 7–10–3 | 10–10–0 | 8–12–0 |
| Cistern | 12–8–0 | 13–7–0 | 10–10–0 | 12–8–0 |
| Frozen | 12–8–0 | 9–11–0 | 13–7–0 | 10–9–1 |
| Total | 31–28–1 | 29–28–3 | 33–27–0 | 30–29–1 |

No common advantage for one side emerged. Twenty games per map and mode are a smoke check, too few to rule out small differences. The three unchanged maps returned the same counts before and after.

The old spawn lists are in `content::builtin::former_levels`. A test pins all three earlier blob hashes, and the client plays recorded inputs on all earlier placements with and without embedded level bytes, comparing the final state hash. The simulation rules and default book are unchanged.

## Repeating the comparison

Use [Simulations](../github-checks.md) with example `opening_advantage`. Pass `{part} {parts}` before the arguments below. The harness uses those placeholders for sharding, so `count` only needs to be large enough for the runner count. Use `python3 scripts/duel-starts.py out/all.txt` for a table of arena, left x and y, error, games, first and second wins, draws, mean turns, opening knockouts and opener percentage. Supply both results files together to see paired differences on the same seeds. For the side checks, read each file separately.

- `starts 13400` screens possible pairs for safety, a shot and ten mirrored book pairings. Run 52069052175 on `1f5442ea`.
- `compare 15200 4` followed by `map,base,x:y,...` for each arena plays each of the ten distinct book pairs both ways four times per aim setting. The baseline run was 52069701007 at `bdc0012a`. Runs 52070293647 and 52072027372 compared alternatives on the same seeds.
- `hold 18000 5 skyforge_aqueducts,base,108:145 alchemists_cistern,base,126:141 acid_catacombs,base frozen_reliquary,base,124:137 belltower_foundry,base sunken_orchard,base` plays just the error setting with five repeats (run 52073142631 at `a1762eae`).
- `rosters 17000` runs the full team and Live comparisons, before on `59be952e` (52070508621) and after on `a1762eae` (52073144706).

For example, to replay the selection sample on the current maps, use the same list from `hold` after `compare 15200 4`. Each sample swaps the books within a seed, retaining the first seat, wind and aim noise. Rust 1.97.1 from the project flake on GitHub’s standard runners.
