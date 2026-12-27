# Library notes: sonnet-02, round 4 (Kegs for Four, 98 points)

**Obvious pick.** `transmute:Gunpowder` with `explosive`. The Split nerf does not touch it, because it never needed Split. On the range, `ball straight transmute:Gunpowder explosive` (11 points) read 92 to 93 at 100 and 220 px, and `ball lob transmute:Gunpowder on_impact ball explosive` (19) read 124 at 220 px. At cheap prices and waits of 4 turns, five kegs mean one is nearly always ready.

**What looked pointless.**
- Split, now that the rays share the spell. I did not test it beyond one keg, so this is mostly a guess. That keg read lower than its unsplit version (81 and 80 against 108 and 109).
- A second `explosive` on one emitter. It is charged for and then only warned about.
- `power_up` on a keg, since reaction blasts keep their own damage. I read this from the catalog and did not isolate it.

**Wanted and couldn't.**
- An escape that works at any range. In the job rows, `ball warp` moved me at a 40 px gap but returned a null cast at 220 px.
- A wall I trust against kegs. The wall report tests plain and exploding balls, not a transmuting one. I guess a keg would turn my wall into powder.
- A trap. My one try (`ball create_terrain:Lava size_up`) cost a walking target only 24 and me 24, so I dropped it.

**Jobs.** Two: Warp Ball as `move` when below 45 health, because falling last is what scores, and a Stone Brush as `wall` only when there is no shot, so it never replaces a keg.

**Confusing.**
- The checker's over-budget entry has `index` and `error` but no `name`, unlike the other entries.
- "against_a_standing_target" at 100 px sometimes reads lower than at 220 px for the same spell. I assume it is where the powder forms, but the report does not say.
- The brief does not say how `stand` behaves with four players. I assume it measures from the nearest rival.

**Shown against guessed.** The checker showed the damage, prices, waits, self-damage and job results above, all on a level range. No match was played. How the book does at a four-player table, on real terrain, with `stand` set to 120 to 320 px and in that priority order is all guesswork.
