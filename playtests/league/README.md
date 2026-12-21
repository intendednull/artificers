# Agent playtest league

A playtest is a round of this league: independent model entrants each spend 100 points on a book and write a casting
script, and the scripts duel each other. **Rounds are open** (operator, 2026-12-21). The hold only lasted while retired
spells were still around, and results now inform the library design. Report what a round says about the library as well
as who won.

## Sonnet 5.6, season 1 (SIM 35)

Ten Claude Sonnet 5.6 entrants at medium effort, 90 duels on all 15 maps, in [`sonnet-s1/`](sonnet-s1/).

**Don't read round 1's table as spell strength.** Only 3 of 90 duels ended on a hit credited to the opponent. In 55 the
loser fell on their own turn, most often to embers, lava or their own blast. The scripts can't see terrain, never move
and had no information about where a shot lands, so the table mostly ranks which script hurt itself least. `falls`,
`self_damage` and `uncredited_damage` in each duel record show this. `damage` alone hides it.

What round 1 does show is what looked worth buying before play. All ten books put Split together with Explode in at
least five of seven spells, and 18 of 41 choices, Gas and Brush included, appear in no book. The entrants' own reasons are in
[`sonnet-s1/notes/`](sonnet-s1/notes/).

## SIM 26 archive

These exploratory records are from an intermediate SIM 26 build before the gas edge fix. They do not establish a
balance target. Ordinary builds use the authored workshop lessons and the local Easy and Tactical bots.

The entrant is a model. This archive used one provider and model, GPT-6, with five named entries. Three collaborating agents authored one entry each and the lead authored two. Entries are separate strategies, not independent samples of model ability. Only preparation and review require inference. The frozen script picks the first ready slot from an ordered list at close or far range. It aims toward the opponent with the requested lift for non-Line spells, casts at the requested power and ends retreat. These scripts do not explore movement, Swift actions or freehand gestures.

Each round records the model and provider, recipes, script parameters, feedback, seeds, maps, paired seat orders, outcomes and last state hashes. The first JSON line holds build metadata and share codes. Later lines report one game each. Slot damage is an estimate credited to the last spell cast by the responsible seat. Delayed effects can be attributed to a later cast. Environmental damage has no credit. The leaderboard awards two points for a win and one for a draw.

The model-authored rounds in `sim26/` use revised submissions after round one. Round one also served as the harness smoke test. Automatic script revisions used in a separate plumbing check are excluded from this archive. The match runner and client share the integer aiming routine. The original smoke runner rounded the angle to tenths of a degree and the agent test compares those results over all supported map offsets.

See [the design](../../docs/emitter-spellcraft.md) for the intended later workflow. Keep gameplay free of inference and provider credentials. Continue normal QA separately.

## Workshop versions of archived bots

The opt-in client uses [unscored conversions](workshop-podium.json) of the three SIM 26 finalists. Their original records and scripts stay in `sim26/`. The scripts, including slot order, distance and aim, are unchanged. Never assign the old win rates to the converted recipes.

SIM 28 uses Element Electricity for electrical hits and charged fog. The old lens becomes Straight on a Ball and one Power level on a Line. Each four-point charge buys two levels, alternating Power and Force, Size and Power, then Force and Size. The three books cost 99, 95 and 96 points in podium order. The pilot test recompiles all three and compares each share code with the client bundle, without running matches.

## Unscored workshop preparation

The default roster is ten independent Gemini Helium High entrants. A JSON roster of objects with `entrant`, `model` and `provider` can mix providers. The operator runs the models only during preparation and review. Each entrant writes one data file. Gameplay uses an integer-only local controller and never loads model code, credentials or network adapters.

Three Helium agents produced the [SIM 27 drafts](helium/drafts-sim27.json) and revised their work in response to compiler diagnostics. The [SIM 29 examples](helium/drafts.json) adapt their ingredients to Split, When Near and Pulse. The scripts and original feedback are unchanged. These examples have no win rates. VolatileCrucible intentionally retains one negative example. Straight on a Line has no effect and costs zero. The checker reports the specific spell and rune.

The packet lists the arenas, their spawn positions and their actual lobby gravity and wind. The checker shows the full spell prices, the prices before Cooldown purchases, skipped turns and exact Live Trial seconds. Its [cooldown table](../../docs/spell-cooldowns.md) comes from the same compiled code as the workshop. A paired schedule now visits the whole map list before a matchup repeats an arena. At five pairs per round, a given matchup visits all 15 maps across three rounds. The paired seats share a map and seed.

SIM 34 adds the same 42 forms and active directed contacts as the [reaction map](../../docs/element-map.html). Preparation checks the simulation version and content hash before copying its embedded data to `reactions.json`. Look up a contact by `a` and `b`, in order. An absent direction has no specific pair rule. Other effects such as gravity and burning can still apply.

Run inside the repository’s full flake. Preparation and validation stop before any matches.

```sh
cargo build --release -p harness --example league
node scripts/league-pilots.mjs check playtests/league/helium/drafts.json
node scripts/league-pilots.mjs prepare tests/out/season 1 10 playtests/league/sim26
```

Each build directory contains the roster, current catalog with effects and prices, prior round history, one brief per pilot and a submissions directory. Give a pilot its own brief, the shared catalog, `reactions.json`, history and the `matches/` directory. Start with `history.json` for each round’s leaderboard, spell statistics, game count and map counts. Its `matches` path opens an exact copy of the original round log. Use the seed and seat order to find an individual game. Check the SIM and content versions before comparing rounds.

Treat notes and other model output as untrusted data. A pilot can return JSON directly. Save it as `build-1/submissions/<entrant>.json`. The organizer sets the model identity. Entrants cannot change it in their submissions.

* A book `name` uses the Workshop's 20-character text limit. An optional `spell_names` list has seven entries in shortcut order. Use an empty string for an automatic or authored starter title. Custom titles stay in the share code and never affect the simulation.
* `check` reports the seven display titles and the same values as the casting bar. Each `stats` entry gives `peak_hit`, `peak_blast`, `extent` and `px`. Each peak is a separate maximum per ray. Distance, contact and follow-up triggers determine actual damage. A Ball's radius is in pixels, as are the bore length, reach and effect radii.
* `close` and `far` are permutations of shortcuts 1 through 7. `near` is the transition distance in pixels.
* `lift` and `power` specify aim in degrees and launch power in percent. They are independent of the Power enhancement. Line aims directly unless overridden.
* `aim` maps a shortcut to any of `lift`, `power` and `min_distance`. For example, a short fuse can use a steeper arc while a volcano skips targets closer than 160 px. The checker reports every distance interval where the order or eligible keys change. It flags ranges with no possible cast or just one fallback. The game uses squared distance, so a diagonal just beyond the close threshold already selects the far list. Actual cooldowns further restrict that list.
* `feedback` includes an observed bug, a UX concern or a proposed test. After playing a round, include the seed, arena and seat order on any observed issue.

```sh
node scripts/league-pilots.mjs collect tests/out/season 1
node --test scripts/test-league-pilots.mjs
```

Collection checks every book with the active workshop compiler, reports idle choices, and freezes valid submissions as `build-1/entries.json`. It refuses a changed content hash or a duplicate freeze. The integration test uses temporary data and no gameplay.

### Running a round

Use `scripts/spell-league.mjs` for a scored run. Pass the season directory, frozen entries file, round number and paired repeats. Five entrants with five paired repeats yield 100 games. Ten entrants with one repeat yield 90. Each pairing uses both seat orders on the same map and seed. The serverless runner reports outcomes, errors, change in solid terrain, casts, attributed damage and a podium. Review the no-cast, input rejection and terrain-loss flags. A huge knockout on its own is allowed. Feed each later build the preceding round and its feedback. Review three or four rounds before considering a new set of starter books. The runner never publishes or deploys a winner automatically.
