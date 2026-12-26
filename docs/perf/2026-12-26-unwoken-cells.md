# Cells that nothing woke · 26 December 2026

The automaton no longer visits cells that nothing woke. **In V8 it takes 23% less time over three
six-player Live Trials** (9%, 10% and 42% by map), with identical results. No `SIM_VERSION` change.

## What was counted

Nine whole Live Trials with six bots (Sunken Orchard, Volcanic Forge, Alchemist's Cistern; three
seeds), 39,181 ticks, without the first 10 s of each match. Per tick:

| | |
| --- | ---: |
| Cells in the scanned rectangles | 20,476 |
| of them woken | 6,742 |
| Cells updated | 7,109 |
| of them never woken: none ever changed anything | 3,422 (48%) |
| Cells changed | 2,738 |
| Chunks scanned / chunks where nothing changed | 54.7 / 3.3 |

A chunk wakes as one rectangle, so two busy corners wake all that lies between them.

## What changed (`crates/sim/src/sim/ca.rs`)

Every wake also sets one bit per woken cell, beside the chunk's rectangle. The scan visits only cells
with a bit from before or from this scan, and looks up materials only between the first and the last
of them in a row. The rectangles, the Live Trial's cell budget and `MOVED` work as before. The bits
are not state. A restored sim (someone who joins late or recovers from a desync) visits whole rectangles for
the rest of the match, as before: a damaged snapshot can hold a sleeping cell that ought to fall, which a
real match never has, and all who restore it must agree. `lab1_restore_mutation_fuzzer_50000` found that.

`Sim::ca_scan` says why a visit left out changes nothing. Random bits depend on seed, tick and position
only, so leaving a visit out shifts no other one's.

## Times

Whole matches, seed 5, the same match in both builds; each tick's median of three runs, taken in turn on
one CPU of the development host (busy with other work). Automaton per tick, mean / p95 in µs:

| | Native before | Native after | V8 before | V8 after |
| --- | ---: | ---: | ---: | ---: |
| Alchemist's Cistern | 147 / 202 | 142 / 257 | 174 / 246 | 157 / 251 |
| Sunken Orchard | 305 / 545 | 286 / 534 | 351 / 666 | 319 / 584 |
| Volcanic Forge | 292 / 401 | 164 / 231 | 361 / 465 | 209 / 303 |

A whole tick in V8: 525 → 515, 589 → 553 and 672 → 528 µs. Where most woken cells really move, keeping
the bits costs a good part of what they save.

## Parity evidence

- `match_trails`: 120 whole bot matches (15 maps, Live Trial and turns, four seeds) with a hash of every
  event and of the state twice a second. Before, after, and after in V8: the same.
- `crates/content/tests/unwoken_cells.rs` runs every visit left out and compares with a restored twin.
  Waking one row too few, ignoring wakes of the running scan, or a waiting cell that does not mark itself
  fails all six tests.
