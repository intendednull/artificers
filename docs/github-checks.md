# Checks and simulations on GitHub

Three workflows run on GitHub's standard runners, which cost nothing for a public repository. None has secrets or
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

## When something is slow or red

- **Waiting for a runner:** more than 20 jobs are running or queued. `gh run list --status in_progress` shows whose.
- **"No space left on device" or a lost runner:** repeat the failed job once, then look for the cause.
- **A cold start:** every branch reads the caches of `main`, and only runs on `main` save them. After a change of
  `Cargo.lock` or the toolchain there, start the release checks once on `main` by hand.
