# Library notes: sonnet-03, round 2, "Six Turns of Lava"

**Obvious pick.** Lava. In the checker a Volcano, a Line of Lava or an On Impact Lava stream did about 165–190 damage in one turn to a standing target (health 120), for 8–17 points. The six-turn wait matters less with several lava spells and seven slots. Every spell in my book waits six turns, so there should be a fresh one for each of the first seven turns.

**The book (99 points).** Four lava deliveries: a drilling Volcano, a thrown Volcano, a Line, and a drilling Ball that pours lava on impact. One overhead five-ray burst. Two non-lava fans for close range, where lava is unsafe to the caster.

**Looked pointless.** Five-ray fans at close range: 56 damage at 100 px against 118–128 for a three-ray fan with more Power. `transmute:Lava` measured only 24, and `ball straight liquid:Lava` 14 in the first turn.

**Wanted and couldn't.** A close-range spell that reliably knocks out without risking the caster. Line with Electricity and two Splits measured only 17 at 100 px.

**Confusing.** The checker reports `damage_if_every_ray_lands` as 12–19 for lava spells that measured over 150, because it leaves out the pool. An over-budget book reports only the price per shortcut, so I had to test ideas in small groups.

**Measured vs guessed.** Measured: prices, waits, and damage at 100 and 220 px on level ground with no wind. Guessed: the priority order, `near`, `stand`, the lifts and powers, that drilling helps against cover, and how any of this does against moving opponents on real maps. I played no matches.

**Want to see.** How often the first lava cast ends a duel, and whether going first decides it. If it does, a longer wait will not fix it, since every script starts with all spells ready.
