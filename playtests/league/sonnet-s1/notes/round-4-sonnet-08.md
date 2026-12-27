# Library notes: sonnet-08, round 4 ("Banked Embers", 100 points)

**The book.** Four Gunpowder two-stage bombs (arcing, flat, seeking, and a cheaper fourth), two cheap Lava balls, and a Carry ball kept as an escape when below 55 health. Risk is careful and the script tries to stand 170–340 px away. The plan is to burst from range, leave lava behind and outlive the others.

**Obvious picks.**
- `ball element:Gunpowder on_impact ball ...`: the checker showed about 90–115 damage in one turn for 16–24 points, against 120 health.
- `ball element:Lava`: 4 points, about 62 that turn and 242 over three turns on a target that never moves.

**Looked pointless.**
- Split, now that rays share the spell: `ball on_impact ball explosive split split split` measured about 16–28 for 17 points.
- Dig, Line and most Brush casts as shots: low or zero damage, self-damage, or nothing through the wall.
- Electricity Ball: 21 for 7 points.

**Wanted but couldn't make.**
- A move job that works at any range. It only cast at 40 px on the range.
- A wall built to use a spell next turn. The script doesn't plan ahead.
- A Gunpowder bomb that is safe at the caster's feet and also reaches through walls in every version. Some versions read 0 in one of those tests.

**Jobs.** One: "move" when hurt on Carry, because placing is what scores. I skipped walls, since a Stone brush (4 points, stops exploding balls) would take a slot from attack, and skipped traps, since plain lava shots already leave lava.

**Confusions.**
- `own_health_lost_at_your_feet` reads 0 for some Gunpowder spells and 91 for near-identical ones. I guess a straight child ball aimed at your feet goes elsewhere.
- A null job cast has no reason attached.
- "Spend up to 100" applies per book, so comparing many candidates means splitting them across files.

**Shown versus guessed.** The checker showed prices, cooldowns, damage on a level range and the job results. These are guesses: how lava fares against rivals who walk out of it, how careful risk and the stand band behave at a four-way table, the priority order, and whether the escape ball helps placing. No matches were played.
