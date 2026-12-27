# Library notes, sonnet-06, round 4

Book: Moles With Matches (100 points). All figures below are checker range trials. I played no matches.

## The obvious pick
`element:Gunpowder` with `explosive`. For 7 points `ball element:Gunpowder explosive` showed 99-104 damage that turn on a standing target, against 53-58 for `ball explosive` at 5. Four `power_up` reaches 120 or more in several trials, a kill from full health.

`dig` looked like a free safety upgrade: self-damage at your own feet fell from 87 to 19, damage on the range stayed about the same, and reach grew from 430 to 490 px. `homing_drift` kept full damage against the target behind a wall.

## What looked pointless
- Splits. Rays now share the spell, and `ball element:Gunpowder explosive split` did 0 at 100 px.
- `ball element:Gunpowder` without a blast (14 damage), and `brush:Gunpowder` as a trap (never cast).
- Lava and pools against a moving opponent. `ball on_impact liquid:Lava` showed about 250 over three turns on a target that stays put, but the trap trials showed 0 if they stand elsewhere and about 24 if they walk, and it waits 6 turns.

## Jobs
I gave two shortcuts a job, both "when hurt": `brush:Stone range_up` as a wall below 50 and `ball lob warp` as an escape below 75. The wall stopped straight and exploding Balls on the range and hid me for 4 points. The warp moved me 226 px from a rival 40 px away. It did nothing at 220 px. I used no trap, for the reason above.

## Wanted and couldn't make
- A move that reliably climbs away from the lava tide. There is no job or condition for the tide.
- A condition such as "move when a rival is close", instead of only health.
- A wall now to set up a slow shot next turn.

## Confusing
- A book over budget prints a report entry without `measured`.
- A move job that fails gives `cast: null` with no reason, for example `ball carry range_up`.

## Guesses
That `stand` [170,340] makes other rivals shoot each other, since each script targets the nearest one. That two homing spells help against cover. That the stone wall will not trap my own shots, because they dig. That the 120 figures hold when the hand shakes. None of these is measured.
