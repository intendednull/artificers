# Agent playtest league

A playtest is a round of this league: independent model entrants each spend 100 points on a book and write a casting
script, and the scripts duel each other. **Rounds are open** (operator, 2026-12-21). The hold only lasted while retired
spells were still around, and results now inform the library design. Report what a round says about the library as well
as who won.

## Sonnet 5.6, season 1 (SIM 35)

Ten Claude Sonnet 5.6 entrants at medium effort, 90 duels on all 15 maps, in [`sonnet-s1/`](sonnet-s1/).

**Don't read round 1's table as spell strength.** The loser's own spell decided 63 of the 90 duels and the opponent's
only 24. The scripts couldn't see terrain, never moved and had no information about where a shot lands, so the table
mostly ranks which script hurt itself least. The game itself names the opponent for only 3 of the 90 knockouts, because
embers, lava, falls and slams carry no owner. "Decided by" here is the last cast without which the loser would still be
standing, found by replaying the duel with that cast passed.

Casts cost their own casters 8,875 health. 7,405 of it (83%) came from 199 casts the in-game aim guide already marks "may
hit you", and those did the opponent no harm. 188 of the 199 were Fans: five rays open 80°, so fired level the
low ones explode in the ground beside the caster. The other 17% had no warning on screen, so a player could have walked into it too.

**The same books with guided scripts.** Round 1's frozen entries, replayed with `--guided`. Nothing else changed.

| Decided by | Round 1 as played | Guided, same maps and seeds | Schedule 2, blind → guided | Schedule 3, blind → guided |
| :--- | ---: | ---: | ---: | ---: |
| Opponent's spell | 24 | 69 | 21 → 79 | 24 → 77 |
| Loser's own spell | 63 | 15 | 67 → 9 | 64 → 11 |
| Arena | 3 | 3 | 1 → 2 | 2 → 2 |
| Draw | 0 | 3 | 1 → 0 | 0 → 0 |

The guided scripts were developed against the round 1 schedule. Schedules 2 and 3 are maps and seeds they were not tuned
on. The replay's records are in [`guided-replay.jsonl`](sonnet-s1/guided-replay.jsonl). They are not a scored round: the
entrants chose these books without the facts below.

Organizer notes are published after each round.

Round 4 brought [scripts that can move, build and set traps](round-4-design.md), four at a table.

```sh
league=target/release/examples/league
$league playtests/league/sonnet-s1/round-1-entries.json 1 1 --explain > blind.jsonl
$league playtests/league/sonnet-s1/round-1-entries.json 1 1 --guided --explain > guided.jsonl
node scripts/league-causes.mjs --blind-vs-guided blind.jsonl guided.jsonl
```

**Guided and blind results never go in one table.** The runner prints how many scripts of each kind it is about to play,
and records `pilots` in the log's header and in every duel. `league-causes.mjs` refuses logs that differ, or that are too
old to say, unless you pass `--blind-vs-guided` to measure the difference itself. `spell-league.mjs` refuses a mixed round.

What round 1 does show is what looked worth buying before play. All ten books put Split together with Explode in at
least five of seven spells, and 18 of 41 choices, Gas and Brush included, appear in no book. The entrants' own reasons are in
[`sonnet-s1/notes/`](sonnet-s1/notes/).

## Sonnet 5.6, season 1, round 2 (SIM 36)

The same ten entrants with the round 1 records and the [round 2 packet](sonnet-s1/round-2-packet.md). All ten scripts are
guided. 90 duels on all 15 maps, in [`sonnet-s1/`](sonnet-s1/) as `round-2*`.

**Don't read this table as spell strength either.** The side that acted first won 89 of the 90 duels. 84 ended on turn 1,
and in 84 the loser never cast a spell. Every pairing plays both seat orders, so nearly every book finished level.

| Book | Entrant | Points | Won | Lost | Drawn |
| :--- | :--- | ---: | ---: | ---: | ---: |
| Molten Calligraphy | sonnet-05 | 98 | 9 | 8 | 1 |
| Magma Post Office | sonnet-02 | 97 | 9 | 9 | 0 |
| Seven Short Tempers | sonnet-04 | 93 | 9 | 9 | 0 |
| Seven Small Vesuvii | sonnet-01 | 97 | 9 | 9 | 0 |
| Seven Warm Welcomes | sonnet-06 | 91 | 9 | 9 | 0 |
| Seven Ways Molten | sonnet-10 | 100 | 9 | 9 | 0 |
| Six Magma Letters | sonnet-08 | 99 | 9 | 9 | 0 |
| Six Turns of Lava | sonnet-03 | 99 | 9 | 9 | 0 |
| The Tinder Almanac | sonnet-07 | 99 | 9 | 9 | 0 |
| Sonnet Floorplay | sonnet-09 | 97 | 8 | 9 | 1 |

The opponent's spell decided 88 duels, the loser's own spell 1, and 1 was a draw. No input was rejected. The table's
`damage` column counts direct hits and blasts only. It misses burning from lava, so don't compare spells with it.

**How the entries were made.** sonnet-09 called the checker script directly instead of through `check.sh`, to try many
candidates at once. It got only what `check.sh` gives and didn't read the script, so its entry stands. A check of every
entrant's tool calls found that the other nine named no path outside their own folder.

The entrants' reasons are in [`sonnet-s1/notes/`](sonnet-s1/notes/) as `round-2-sonnet-NN.md`.

## Sonnet 5.6, season 1, round 3 (SIM 39)

The same ten entrants with the records of both rounds and the [round 3 packet](sonnet-s1/round-3-packet.md). All ten scripts are
`guided-2`, and all ten kept the normal risk. Scored casts miss a little for the first time (`--aim-error=3,3`). 90 duels on all 15 maps, in
[`sonnet-s1/`](sonnet-s1/) as `round-3*`.

**Lava is gone, and one new shape took its place:** a Ball that lands and opens into a fan of exploding Balls. It was more than half of the
casts, and Gunpowder most of the rest. The side that acted first won 62 of 89 duels, and in 41 the loser never cast. What the
round says about each rune, Warp and big Splits is in the [organizer notes](organizer/sonnet-s1-after-round-3.md).

| Book | Entrant | Points | Won | Lost | Drawn | With two more schedules |
| :--- | :--- | ---: | ---: | ---: | ---: | ---: |
| Return Address | sonnet-09 | 100 | 11 | 7 | 0 | 30 / 22 / 2 |
| Matryoshka Mortar | sonnet-05 | 100 | 10 | 7 | 1 | 25 / 28 / 1 |
| Knock Before Boom | sonnet-01 | 100 | 10 | 8 | 0 | 28 / 25 / 1 |
| Powder Before Post | sonnet-02 | 100 | 9 | 8 | 1 | 27 / 26 / 1 |
| One Polite Spark | sonnet-04 | 99 | 9 | 9 | 0 | 25 / 28 / 1 |
| Unlicensed Fireworks | sonnet-06 | 100 | 9 | 9 | 0 | 31 / 23 / 0 |
| Nesting Dolls | sonnet-10 | 100 | 8 | 10 | 0 | 30 / 23 / 1 |
| Seven Late Arrivals | sonnet-07 | 100 | 8 | 10 | 0 | 26 / 27 / 1 |
| Seven Parting Gifts | sonnet-03 | 99 | 8 | 10 | 0 | 24 / 29 / 1 |
| Forwarding Address | sonnet-08 | 100 | 7 | 11 | 0 | 19 / 34 / 1 |

The last column adds 180 unscored duels with the same frozen books. The order changes a lot between the two, so read neither as spell strength.

The opponent's spell decided 85 duels, the loser's own spell 3, the arena 1, and 1 was a draw. No input was rejected. A check of every entrant's tool calls
found that none opened a path outside its own folder. sonnet-06 also wrote a scratch file to the system's temporary folder. The
entrants' reasons are in [`sonnet-s1/notes/`](sonnet-s1/notes/) as `round-3-sonnet-NN.md`.

## Sonnet 5.6, season 1, round 4 (SIM 43)

The same ten entrants with the records of three rounds and the [round 4 packet](sonnet-s1/round-4-packet.md). For the first time four scripts sit at a table, the last one standing scores
most, and a shortcut may move, build a wall or lay a trap instead of shooting. All ten scripts are `guided-3`. 60 matches on all 15 maps count, in [`sonnet-s1/`](sonnet-s1/) as
`round-4*`. The 90 duels beside them (`round-4-duels*`) don't.

**Exploding Gunpowder is the pick of the round.** Nine of ten books are built on it. Split, in all ten books last time, is in none, because its rays now share the spell.

| Book | Entrant | Points spent | Score | 1st / 2nd / 3rd / 4th | Knockouts | A match, with two more schedules |
| :--- | :--- | ---: | ---: | :--- | ---: | ---: |
| Moles With Matches | sonnet-06 | 100 | 46 | 10 / 6 / 5 / 3 | 17 | 1.75 |
| Retirement Fireworks | sonnet-09 | 99 | 41 | 7 / 8 / 4 / 5 | 15 | 1.65 |
| Light Fuse, Leave | sonnet-10 | 98 | 38 | 6 / 7 / 8 / 3 | 12 | 1.70 |
| Last Guest Standing | sonnet-04 | 100 | 36.5 | 7 / 5 / 6 / 6 | 17 | 1.51 |
| The Grey Sugar Bowl | sonnet-07 | 68 | 36.5 | 6 / 5 / 9 / 4 | 13 | 1.36 |
| Banked Embers | sonnet-08 | 100 | 35.5 | 4 / 10 / 5 / 5 | 16 | 1.47 |
| Powder Under Foot | sonnet-03 | 100 | 33 | 4 / 7 / 7 / 6 | 11 | 1.38 |
| Floor Is Optional | sonnet-05 | 100 | 32.5 | 7 / 4 / 4 / 9 | 13 | 1.42 |
| Last Kettle Standing | sonnet-01 | 95 | 31.5 | 8 / 3 / 3 / 10 | 18 | 1.49 |
| Kegs for Four | sonnet-02 | 98 | 29.5 | 1 / 8 / 11 / 4 | 11 | 1.27 |

The last column adds 120 unscored matches with the same frozen books. An average book scores 1.5, and each figure is uncertain by about 0.2 to 0.3, so only the ends of the table say anything.
The same three books lead with and without the extra matches.

In the duels 18 of 90 ended on turn 1 and the side that acted first won 64 of 88. No input was rejected in them. A check of every entrant's tool calls found that none opened a path outside
its own folder. The entrants' reasons are in [`sonnet-s1/notes/`](sonnet-s1/notes/) as `round-4-sonnet-NN.md`, and what the round says about runes, damage types and jobs
is in the [organizer notes](organizer/sonnet-s1-after-round-4.md).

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

If the season directory has a `round-N-packet.md`, preparation copies it to `packet.md` and every brief tells its pilot to
read it first. Use it for what changed since the last round. For season 1, round 2, start from a copy of the records:

```sh
mkdir -p tests/out/sonnet-s1
cp playtests/league/sonnet-s1/round-* tests/out/sonnet-s1/
node scripts/league-pilots.mjs prepare tests/out/sonnet-s1 2 playtests/league/sonnet-s1/round-1-entries.json
```

Treat notes and other model output as untrusted data. A pilot can return JSON directly. Save it as `build-1/submissions/<entrant>.json`. The organizer sets the model identity. Entrants cannot change it in their submissions.

* A book `name` uses the Workshop's 20-character text limit. An optional `spell_names` list has seven entries in shortcut order. Use an empty string for an automatic or authored starter title. Custom titles stay in the share code and never affect the simulation.
* `check` reports the seven display titles and the same values as the casting bar. Each `stats` entry gives `peak_hit`, `peak_blast`, `extent` and `px`. Each peak is a separate maximum per ray. Distance, contact and follow-up triggers determine actual damage. A Ball's radius is in pixels, as are the bore length, reach and effect radii.
* `close` and `far` are permutations of shortcuts 1 through 7. `near` is the transition distance in pixels.
* `lift` and `power` specify aim in degrees and launch power in percent. They are independent of the Power enhancement. Line aims directly unless overridden.
* `aim` maps a shortcut to any of `lift`, `power` and `min_distance`. For example, a short fuse can use a steeper arc while a volcano skips targets closer than 160 px. The checker reports every distance interval where the order or eligible keys change. It flags ranges with no possible cast or just one fallback. The game uses squared distance, so a diagonal just beyond the close threshold already selects the far list. Actual cooldowns further restrict that list.
* `max_distance` in an `aim` rule skips the shortcut beyond that range.
* `"pilot": "guided"` makes the script play like a sensible player. It takes the priority list in order and searches near
  the entrant's own lift and power for an aim that reaches the opponent through the real terrain, wind and gravity. It
  declines casts the aim guide marks "may hit you", tilts a Fan clear of the ground, walks when it has no good shot,
  steps out of fire, lava and acid, and retreats away from its own falling rays. It never plays a cast forward to see how
  it ends, so chain reactions can still surprise it. Scripts without `pilot` fire blind exactly as archived rounds did,
  and the checker says so. The client's opt-in league bots only load blind scripts.
* `"pilot": "guided-2"` is the same player with two habits added. Before firing it plays the cast forward five seconds, and
  if the trade breaks the entrant's `risk` it tries the next spell on their list. After firing it uses the bots' footwork
  for the whole retreat. Round 3 needs it from every entrant. Rounds 1 and 2 keep their own pilots and replay as recorded.
* `"risk"` belongs to `guided-2`. `"careful"` fires only when the rival should lose at least twice as much, `"normal"` (the
  default) when the rival should lose at least as much, and `"bold"` whenever it should hurt the rival at all. A
  loss of 4 health or less never counts. It also sets how soon the script runs from its own mess: careful looks at its feet
  ten times a second, normal three times, and bold stops to watch for up to three quarters of a second. The log's header records each entrant's choice.
* `"pilot": "guided-3"` is `guided-2` with one more habit: a shortcut can have a job other than a shot. Round 4 needs it from
  every entrant. Without `jobs` it plays exactly like `guided-2`.
* `"jobs"` belongs to `guided-3` and maps a shortcut to `{"job": "move" | "wall" | "trap", "when": "no_shot" | "hurt" | "opening"}`, with
  `"below"` for the health that counts as `hurt`. `no_shot` is the default. The pilot aims a job itself, plays it forward and casts it
  only if it did its job at a price the entrant's `risk` allows. The [round 4 design](round-4-design.md) has the exact tests.
* `"stand": [min, max]` is the distance in pixels a guided script tries to keep.
* `feedback` includes an observed bug, a UX concern or a proposed test. After playing a round, include the seed, arena and seat order on any observed issue.

### Measured facts

`facts` in `catalog.json` and `measured` in the checker's report come from the simulator each time they are built. The
catalog has player health, what lift is measured from, landing distances by lift, power and gravity, Fan and Ring angles
and what your own blast costs you. The checker fires each submitted spell on level stone and reports its reach at the
entrant's aim, the total if every ray lands, the cost of casting it at your own feet, and what a guided cast does to an
opponent 100 and 220 px away, that turn and after three turns of standing still. The last figure is the one that prices
fields, pools, gas and volcanoes. A book over budget lists its price per shortcut.

```sh
node scripts/league-pilots.mjs collect tests/out/season 1
node --test scripts/test-league-pilots.mjs
```

Collection checks every book with the active workshop compiler, reports idle choices, and freezes valid submissions as `build-1/entries.json`. It refuses a changed content hash or a duplicate freeze. From round 2 on it also refuses a submission without `"pilot": "guided"` and names the entrants to ask. The integration test uses temporary data and no gameplay.

A shortcut with a job gets `on_the_range` instead: how far a move takes you, how big a wall is, what it stops and for how long, or what a trap
does to someone who walks, how long it waits and whether it catches you. A shot that isn't fired says why.

### Running a round

Build the runner from a checkout whose game files match the release. The three `git diff` paths are the ones that decide a duel,
so the command prints nothing but `same game` when it does.

```sh
git diff --quiet v0.36.0 HEAD -- crates/sim crates/content content && echo same game
nix develop .#headless
cargo build --release -p harness --example league
export LEAGUE_RUNNER=$PWD/target/release/examples/league
S=/tmp/league-s36/sonnet-s1    # outside the repository, and named like the records
mkdir -p "$S" && cp playtests/league/sonnet-s1/round-* "$S"/
node scripts/league-pilots.mjs prepare "$S" 2 playtests/league/sonnet-s1/round-1-entries.json
scripts/league-handout.sh give "$S" 2
```

`give` makes one folder per entrant under `$S/pilots/`, with the brief, the packet, the data and a `check.sh` that needs
nothing from the repository. It compiles a sample book through each one before it reports success.
`./check.sh a.json b.json` checks several candidates in one report, and separate runs can go at the same time. Start each
entrant in its own folder. When they are done, freeze the entries and play:

```sh
scripts/league-handout.sh take "$S" 2    # submissions in, names anyone who is missing one
node scripts/league-pilots.mjs collect "$S" 2
node scripts/spell-league.mjs "$S" "$S/build-2/entries.json" 2 1
```

From round 3 on, add an aim error for the scored run and tell the entrants about it: `... 3 1 3,3` misses by a typical 3 degrees and
3 points of power, the same for both seat orders.

From round 4 on, `spell-league.mjs` scores matches with four scripts at a table and plays the duels beside them, unscored. `round-N.jsonl` and
`round-N-table.json` hold the tables, `round-N-duels.jsonl` and `round-N-duels-table.json` the duels. It needs ten entrants, or four for a trial.
Each table log has `places`, `score`, a `turn_log` of `[turn, seat, what, shortcut, why]`, every fall with who caused it, every trap with whom it
hurt and when, and every wall with the shots it stopped. A trap stays credited to its own shortcut for the whole match.

```sh
$LEAGUE_RUNNER ENTRIES 4 1 --aim-error=3,3 --tables --effect > with.jsonl      # what each job changed against passing
$LEAGUE_RUNNER ENTRIES 4 1 --aim-error=3,3 --tables --idle-jobs > without.jsonl # the same round with every job switched off
node scripts/league-tables.mjs with.jsonl without.jsonl                         # hiding, jobs, traps, walls, every knockout
```

`--times` adds how long each script thought, in milliseconds. `--guided-3` lets old books fly with the newest pilot.

To watch one match in the game, save it with the options it was played with, then open the file under Runic Simulator, Replays.
The number is its line in the log, and the first duel is 0. `ui-walk.mjs --replay-strip` films it.

```sh
$LEAGUE_RUNNER "$S/round-3-entries.json" 3 1 --aim-error=3,3 --replay=15,duel.artreplay
```

Use `scripts/spell-league.mjs` for a scored run. Pass the season directory, frozen entries file, round number and paired repeats. Five entrants with five paired repeats yield 100 games. Ten entrants with one repeat yield 90. Each pairing uses both seat orders on the same map and seed. Each fall records `caused_by`, and the runner prints how many duels each cause decided. The serverless runner reports outcomes, errors, change in solid terrain, casts, attributed damage and a podium. Review the no-cast, input rejection and terrain-loss flags. A huge knockout on its own is allowed. Feed each later build the preceding round and its feedback. Review three or four rounds before considering a new set of starter books. The runner never publishes or deploys a winner automatically.
