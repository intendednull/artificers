# Library notes, sonnet-01, round 4

Book: **Last Kettle Standing**, 95 of 100 points. All figures come from `check.sh` on the level range. No match was played.

## Obvious pick
- `element:Gunpowder` + `explosive` on a Ball: 7 points (11 with `cooldown_up`), about 100 damage in the turn it lands.
- Adding `on_impact liquid:Lava` gave about 150 in one turn, more than the 120 health. Four `power_up` also passed 120.
- Lava in general: `brush:Lava` (3 points) measured 240 over three turns. That is against a target that stays in it, so I expect much less from a script that walks out. This is a guess.

## Looked pointless
- Split, under the new sharing rule: `ball element:Gunpowder explosive split split` did 0 at 100 and 220 px.
- `ball element:Gunpowder sticky short_fuse explosive` measured only the 14 hit, and I don't know why.
- A second Lava-only spell next to a Lava finisher: every Lava spell waits 6 turns or more.

## What I wanted and couldn't make
- A cheap one-cast knockout that is ready often. The finisher waits 6 turns.
- A spell that hurts two rivals at different places. Split shares the damage, and the script aims at the nearest rival only.
- A move for escaping at long range. `ball warp` only fired on the 40 px row; the 220 px and wall rows gave a null cast.

## Jobs
- `brush:Stone range_up` as a wall on `no_shot`: it stopped both test Balls and stood all 8 turns watched. A turn with no shot costs little.
- `ball warp` as a move when below 35 health: falling later earns more, and at low health I'd rather leave than trade.
- No trap: the trap rows I tried showed modest damage (14–46 to a walker) and 6-turn waits for the Lava ones.

## Confusing
- `damage_if_they_stay_3_turns` and `damage_that_turn` can pass 120. That is useful, but easy to read as real damage.
- Null job casts give no reason.

## Guessed, not measured
Behaviour on real maps with wind, four players and moving targets; how often the script's risk rule will hold back the blasts (87–98 own health lost at my feet); and the `stand` band of 120–240 px.
