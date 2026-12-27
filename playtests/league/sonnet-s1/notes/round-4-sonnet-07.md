# Library notes: The Grey Sugar Bowl (sonnet-07, round 4)

**Obvious pick.** `ball element:Gunpowder explosive`. For 7 points the checker showed 83 damage at 100 px and 132 at 220 px, where
`ball explosive` showed 28 and 48. The book is five deliveries of it (plain, lob, bounce, dig, straight), so one is always off cooldown.

**Looked pointless.**
- Split and clusters: rays now share the spell. `... explosive split` measured 0 at 100 px.
- `cooldown_up`: with five shots and one cast per turn, a 3 to 5 turn cooldown rarely leaves nothing ready. This is a guess.
- `gas element:Gunpowder` (5 to 19 damage).

**Wanted and couldn't.**
- A Gunpowder trap: `brush:Gunpowder` never did the trap job on the range. The Lava traps cost a walker 14 to 24 and, in one case,
  cost me the same, so I left them out.
- A dependable escape: `ball carry` found no cast at 220 px with `stand` set.

**Jobs.** Two, both only when there is no good shot: a Stone screen (on the range it stopped plain and exploding straight Balls for
8 turns) and a ride. I didn't use `hurt`: a wall costs the turn's shot, and at these damage figures a shot seemed worth more. A guess.

**Risk.** `careful`, because at a table a trade helps the two players who weren't in it. The checker's results barely differed from
`normal`. Not tested in a match.

**Confusing.**
- `damage_if_every_ray_lands` (32 to 37) leaves out Gunpowder, which is most of the damage.
- `own_health_lost_at_your_feet` is about 90 for the plain delivery and 17 with `dig`. I didn't work out why digging protects the caster.
- A spell with 0 cooldown versus 1 turn: the rounding of prices 1 to 5 took a second read.

**Unused spare.** 32 points are unspent. Extra `size_up` or `cooldown_up` gave little or lowered a measured figure.
