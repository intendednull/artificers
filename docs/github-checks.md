# Checks and simulations on GitHub

Workflows run on GitHub's standard runners, which cost nothing for a public repository. None has secrets or
deploys anything. Everything you push, and every log and result, is public.

Performance numbers don't come from here: the runners differ from one to the next.

## Before you push

- Read what you are about to publish. No personal details, private notes, quotes or paths from your own machine.
- Commit messages count too, and so does every commit in between, not only the last state.
- Publish through the team's push script, which scans all new commits. If it says LOOK FIRST, read every line.
- Never push to `main` for a check: that deploys.

## Release checks

`.github/workflows/release-checks.yml` runs everything a browser update has to pass.

**Start:** push your branch as `check/<name>`, `ci/<name>` or `candidate`. A new push to the same branch cancels the
older run. To repeat a run without a new commit:

```sh
gh workflow run release-checks.yml --ref check/my-change
```

**Read:**

```sh
gh run list --branch check/my-change
gh run watch RUN --exit-status        # ends with the run; fails if a job failed
gh run view RUN --log-failed          # only what failed
gh run download RUN --name suite-party --dir out    # pictures and logs of a failed suite, kept 3 days
gh run rerun RUN --failed             # only the failed jobs again
```

| Job | What it runs | Minutes | With `main`'s caches |
| :--- | :--- | ---: | ---: |
| Headless CI | `scripts/ci.sh`: lints, tests, native against WASI, golden replays, licences | 24 | 22 |
| Client, examples and page scripts | Client and harness example tests, clippy for the whole workspace | 20 | 6 |
| Web build and size | The page as it ships, its size against the limit, a relay for the suites | 16 | 13 |
| Suite, eleven jobs | `scripts/full-suites.mjs`, one part each, after the web build | 5 to 17 | 3 to 15 |

The whole run takes about half an hour, all jobs at once on four cores each. The longest way is the web build, then the
party suite.

The job **All release checks** is green only if every other job is. That is the one to quote, with its commit.

A suite that fails once and passes on a repeat is still a finding: write down which one and what it said.

## Browser suites

`.github/workflows/suites.yml` runs selected parts of `scripts/full-suites.mjs` on one branch without starting the
whole release check. It shares the web build and suite steps with `release-checks.yml` (`.github/actions/build-web`
and `.github/actions/run-suite`).

**Start:**

```sh
gh workflow run suites.yml -f branch=my-branch -f parts='craft phone'
gh workflow run suites.yml -f branch=my-branch -f parts=phone -f web_run=RUN_ID
```

| Input | Meaning |
| :--- | :--- |
| `branch` | Branch or commit to test. |
| `parts` | Space-separated part names from `release-checks.yml` (e.g. `craft phone`), or `all`. Parsed as data, never shell code. |
| `web_run` | Optional finished `release-checks.yml` or `suites.yml` run id whose unexpired `web` artifact to reuse instead of rebuilding. Allowed only when `crates/`, `content/`, `web/`, `Cargo.lock`, `Cargo.toml`, `.cargo/`, `Trunk*.toml`, `flake.nix`, `flake.lock` and `rust-toolchain.toml` are identical between both commits; refused otherwise. |

Each selected part writes its summary to the job summary and keeps `suite-<part>` logs and pictures for 3 days on failure (and for `friends*` / `shared-lab*`).

## Live walk

`.github/workflows/live-walk.yml` checks the live site after a deployment. Two browsers play a Live Trial against each
other and, in a second job, a short turn match. Each time one of them loses its connection and comes back. It is green
only if both pages end with the same result and the same state. Start it by hand as soon as `main` is pushed:

```sh
gh workflow run live-walk.yml                      # the newest commit on main
gh workflow run live-walk.yml -f commit=f6327c50   # or the one whose deployment you mean
```

It waits for the deployment of that commit (about 13 minutes), then takes about 10 minutes, most of it fetching the shell. If the first job is red, the
deployment failed, never came, or a later one has replaced it; the message says which. If a match is red, its log and
pictures are in `live-walk-live` or `live-walk-turns` for 3 days. The matches use rooms of their own on the public server.

## Simulations

`.github/workflows/simulations.yml` builds one harness example, splits the seeds over up to 16 runners with four
processes each, and keeps what they printed.

**Start:** the branch has to be on GitHub.

```sh
gh workflow run simulations.yml -f branch=check/my-bots -f example=match_census -f args='{count} both {from}' -f count=320 -f jobs=8
```

| Input | Meaning |
| :--- | :--- |
| `branch` | Branch or commit to play. `main` unless given. |
| `set` | A standing set instead of an example, [see below](#a-rules-change-against-books-made-for-the-rules). It needs only `branch` and `jobs`. |
| `example` | A file or folder in `crates/harness/examples`, without `.rs`. |
| `args` | Its arguments. `{from}` and `{count}` become each process's first seed and number of seeds. For examples that split their own work, use `{part}`, `{parts}` and `{total}`. |
| `from`, `count` | First seed, and seeds in total. At least one seed for each process. |
| `jobs` | Runners, 1 to 16. The account has 20 at once for everything, deployments too, so leave some free. |

| Example | `args` |
| :--- | :--- |
| `match_census` | `{count} both {from}` or `{count} live {from}` |
| `restore_census` | `{count} 15 {from}` |
| `match_trails` | `{total} turns {part} {parts}` |
| Any that takes `FROM COUNT …` | `{from} {count} …` |

Check what a seed means in your example. In the first three, one seed is a match on **every** map.

Each process gets one thread (`JOBS` and `CI_JOBS` are 1), and `JSON` names a folder of its own for examples that write
files. If an example takes its threads as an argument, give it 1.

**Read:** the run's page says how many processes ended well and how many seeds a core played in an hour. The rest is in
one artifact, kept 5 days:

```sh
gh run download RUN --name results --dir out
```

`all.txt` holds everything in the order of the seeds, with the commit at the top. Each process prints its own totals: add
counts, but don't average percentages of unequal shares. A process that failed is listed, and turns the run red.

**How fast:** 960 turn-based duels between a Tactical and an Easy Bot took 53 core minutes: about 1,100 duels an hour on
a core, 4,300 on a runner, 35,000 on eight. Building and packing take 2 to 3 minutes before that. Live Trials
weren't measured; the summary of a small run tells you.

### A rules change against books made for the rules

The ten books of [league round 4](../playtests/league/README.md) are the standing test of a change to rules, prices or damage. Older books miss what
a new rule makes strong: on the same rules they ended 0 of 90 duels on turn 1, these ended 18.

```sh
gh workflow run simulations.yml -f branch=check/my-rules -f set=round-4-books
```

It plays 360 duels and 240 matches at tables of four, always the same ones, on eight runners unless `jobs` says otherwise. The run's page then shows
the table below with a column for your branch. `summary.json` in the artifact holds the same numbers.

| Baseline: v0.44.0, SIM 44, `4d084891` | |
| :--- | ---: |
| Duels over on turn 1 | 22 of 360 (6.1%) |
| Duels over by turn 2 | 67 of 360 (18.6%) |
| First to act wins the duel | 219 of 353 (62.0%) |
| Loser of the duel never cast | 66 of 353 (18.7%) |
| Median turns of a duel | 4 |
| Tables with someone out on turn 1 | 1 of 240 (0.4%) |
| Tables with someone out by turn 4 | 64 of 240 (26.7%) |
| First to act wins the table | 72 of 237 (30.4%) |
| Median turns at a table | 16 |
| Tables won by a book without Gunpowder | 24 of 96 (25.0%) |
| Knockouts by spell: Gunpowder alone | 363 of 553 (65.6%) |
| Knockouts by spell: Gunpowder with Lava or Acid | 96 of 553 (17.4%) |
| Knockouts by spell: Lava or Volcano | 79 of 553 (14.3%) |
| Knockouts by spell: Other | 15 of 553 (2.7%) |
| Knockouts by last hit: Blast | 195 of 553 (35.3%) |
| Knockouts by last hit: Lava | 81 of 553 (14.6%) |
| Knockouts by last hit: Hit | 74 of 553 (13.4%) |
| Knockouts by last hit: Burning | 65 of 553 (11.8%) |
| Knockouts by last hit: Slam | 45 of 553 (8.1%) |
| Knockouts by last hit: Ember | 35 of 553 (6.3%) |
| Knockouts by last hit: Fire | 18 of 553 (3.3%) |
| Knockouts by last hit: Acid | 18 of 553 (3.3%) |
| Knockouts by last hit: Fall | 15 of 553 (2.7%) |
| Knockouts by last hit: Corroding | 7 of 553 (1.3%) |

A run takes five to six minutes. The first quarter of the duels is the round itself: 7 of its 90 end on turn 1 in v0.44.0, and 18 did in v0.43.0.

- **Change** compares the same fixed matches. Shares change in percentage points (pp), medians in turns. A dash means no denominator.
  The same ten books meet repeatedly. Both orders of a duel and all four rotations of a table share a seed and map, and knockouts within a
  match are linked. These differences describe this schedule only. The table makes no significance claims across the many measures.
- **Knockouts are counted at the tables**, if a rival gets the credit. "By spell" is the kind of the spell that gets it, "by last hit" what took
  the last health. Nine of the ten books are built on Gunpowder, so its share says how the change treats these books, not how often others would pick it.
- **What it can't show:** what entrants would build for *your* rules. It finds a problem that is there, but doesn't prove that one is gone.
- **A red run that names a book** ("Points by shortcut …") means the change made that book too dear or a recipe invalid. Don't edit the book: play the
  change without the new prices, or wait for the next league round.
- The branch needs the league runner of v0.44.0 or later.

**After a release that changes the rules,** play its commit, and put its `summary.json` with the release's name as `version` in place of
`playtests/league/standing-books-baseline.json`. Update the table here. After a new league round, change the books and the rounds in
`scripts/standing-books.mjs`, and play the baseline again.

## When something is slow or red

- **Waiting for a runner:** more than 20 jobs are running or queued. `gh run list --status in_progress` shows whose.
- **"No space left on device" or a lost runner:** repeat the failed job once, then look for the cause.
- **A cold start:** every branch reads the caches of `main`, and only runs on `main` save them. After a change of
  `Cargo.lock` or the toolchain there, start the release checks once on `main` by hand.
