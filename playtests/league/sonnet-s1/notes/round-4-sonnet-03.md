# Library notes: Powder Under Foot (sonnet-03, round 4)

**Obvious pick.** Three things stood out on the range, all against a target that doesn't move:
- `transmute:Gunpowder`, then an explosive Ball on impact: about 106-131 on the turn it is cast, against 120 health.
- `ball volcano` (8 points) or `ball create_terrain:Lava` (8): about 70 that turn and about 250 if they stayed three turns.
- `ball explosive` with one `cooldown_up`: cheap, and ready almost every turn.

**Looked pointless.**
- Split, now that rays share the spell. My last book was built on it and I dropped it.
- Extra Volcano duration or size. The 3-turn trial showed no gain for the points.
- Gas clouds on a damage budget: much lower than lava for more points.

**Wanted and couldn't.** A warp that reliably gets me out. `ball warp` moved 425 px in one trial row and cast nothing in the other two. A trap that hurts someone who stands still and is cheap; most traps only cost a walker.

**Jobs.** One: `line carry` as a move when below 40 health, to leave a fight and place better. I gave no wall or trap job. Walls stopped straight shots in the trial, but my guess is that most rivals lob, and a turn spent walling is a turn not hitting.

**Confused me.**
- A move job was declined at 220 px once `stand` was set. I believe the distance band was already satisfied, but the report doesn't say.
- "Skipped turns" (the packet table) and `cooldowns` (the checker) round the same ticks, and it took a moment to see that one `cooldown_up` makes a cheap spell nearly free of waiting.

**Checker showed:** prices, waits and range damage above. **Guessed:** that rivals walk out of lava, so the 3-turn figures overstate it; that standing 130-300 px away helps in a four-player table; and the order of the priority lists. I played no matches.
