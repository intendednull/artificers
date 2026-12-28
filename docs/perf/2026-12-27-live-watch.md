# Watching a Live Trial from Start

Room protocol 9 keeps its 180-second log. A fresh viewer never asks a player for state.
The party offers Watch during the first 90 seconds on touch layouts and 100 seconds on
desktop. The first five seconds of play are still behind the delay. This leaves up to
85 or 95 seconds respectively to replay on entry, plus time spent joining.

## How long the game lasts

SIM 44, base `a08d6a44`, six Tactical seats with normal health and Sudden Death. Each of
the 13 arenas with six spawns appears five times in each group (seeds 5200–5264).
The league group uses the ten round-four books with Live bots. The scored league
itself uses turns. Exclude the five additional recordings with two late players.

| Books | Trials | Median | Reached Sudden Death | Past 180 s | Longest |
| --- | ---: | ---: | ---: | ---: | ---: |
| League | 65 | 61.0 s | 9 | 2 | 222.0 s |
| Starters | 65 | 67.5 s | 3 | 2 | 228.5 s |

The four long trials were on Belltower Foundry. The median for small arenas was 61.3 s,
medium 92.2 s and large 94.7 s. A different SIM 43 sample (`dee6751a`, seeds 2000–2239
with TTTTTT, PTTTTT, BEEEEE and PEEETT) gave 82.1 s median, 64 of 960 past 180 s and a
246.5 s maximum. A cutoff based on a typical 150-second match would be too late.

## Cost of catching up

Chromium 147, web-profile Wasm, rustc 1.97.1 (8bab26f4f 2026-07-14). The replay driver
decodes canonical bundles and advances Lockstep without a seat, at most 128 ticks
per animation frame within the client's catch-up slice. The moving target advances
at 60 ticks/s. Ranges below are wall seconds across real recordings long enough for
each prefix. The 4× rate is Chromium CPU throttling. It models a slower processor.
This excludes transfers, the scorecard, rendering and audio. It is a sizing estimate,
not a physical phone benchmark or a promise of catch-up on every device.

| History | Samples | Desktop fixed | Desktop moving | Quarter speed fixed | Quarter speed moving |
| --- | ---: | ---: | ---: | ---: | ---: |
| 15 s | 7 | 0.52–1.35 | 0.54–1.53 | 2.13–5.18 | 2.46–9.88 |
| 30 s | 7 | 0.93–3.09 | 0.96–3.53 | 4.07–12.00 | 4.88–23.31 |
| 60 s | 5 | 2.19–6.61 | 2.26–7.20 | 8.19–20.23 | 8.98–25.71 |
| 120 s | 4 | 2.75–9.74 | 2.77–10.65 | 10.28–31.11 | 10.51–55.78 |
| 180 s | 2 | 6.52–16.28 | 6.61–18.63 | 24.47–57.56 | 26.81 or too late |

All 24 replays matched their native final hash. On the seven short-prefix runs, catching
a moving 40-second backlog at quarter speed took up to 28.6 seconds. The longer offer
keeps a chance to see the end of a close match, even where more than a third of the
viewing time goes to replay. A viewer who has received the whole log can finish offline.
The page leaves the last three seconds for normal playback.

## Ring memory

Six rooms in a fresh Linux process per data point. Increase in resident KiB per
room with six streams of repeated inputs versus six changing every tick. This
includes allocator overhead. The ordinary socket and file pools are separate.

| History | Bundles | Repeated | Changing |
| --- | ---: | ---: | ---: |
| 180 s | 5,400 | 4,554 | 6,580 |
| 260 s | 7,800 | 6,579 | 9,505 |
| 300 s | 9,000 | 7,594 | 10,969 |

Six busy 260 s rings would add about 17 MiB compared with today. Keep the existing
ring and share it among viewers. This does not establish a bound on aggregate ring
memory across all rooms. The additional release clock has at most 101 live buckets.

## Player input echo

`cargo test --locked -p relay --test watching live_input_echo_with_zero_and_eight_watchers -- --ignored --nocapture`
on six real loopback player sockets. Each step sends one input from every seat and waits for all
six pages to receive the first seat's marker. The viewers renew socket liveness but leave
their gameplay unread by the application. The native WebSocket transport can still buffer it.
Each leg has 180 warm-up bundles so the delayed stream is active, then 120 observations.

| Watchers in run order | Median ms | p95 ms | p99 ms |
| ---: | ---: | ---: | ---: |
| 0 | 33.165 | 35.240 | 35.279 |
| 8 | 33.314 | 35.337 | 35.410 |
| 8 | 33.276 | 35.310 | 35.409 |
| 0 | 33.160 | 35.259 | 35.310 |

All differences are smaller than the 2 ms poll interval. The test measures relay scheduling
and fan-out. It cannot establish internet latency or player frame times. The separate
zero-capacity test checks that eight stopped deliveries leave the ring moving.

## Reproduce

Use the measurement branch at `53de1570`, `docs/perf/live-replay-probe.md`.
The [native recordings](https://github.com/intendednull/artificers/actions/runs/52138734441)
were generated at `f7a1fec7`. The two runs of `scripts/watch-replay.mjs` used
`starters-5221 league-5221 league-5212 league-5263 league-5242` for the long histories
and `starters-5221 league-5221 league-5212 starters-5264 league-5242 starters-5200 league-5201`
for short ones. Each ran unthrottled then throttled. Both used 240 warm-up ticks.
