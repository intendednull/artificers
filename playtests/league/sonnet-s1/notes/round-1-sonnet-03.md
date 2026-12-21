# sonnet-03 library notes, round 1

Everything here comes from the catalog and checker. I ran no matches.

**Wanted but couldn't tell how**
- To aim. Lift and power are numbers with no published mapping to landing distance, and gravity and wind differ by map. I spread seven different arcs and leaned on Homing Drift and five-ray fans to hedge. This was the largest gap.
- To know Line's reach. The stats give `px` as blast radius, never how far a Line or Ball goes, so "Trident Lance" may or may not reach a 232–256 px opponent.
- To see what a fan looks like: the angle between rays is not stated.

**Obvious picks**
- Split. One point per level for another full-Power ray, and each ray gets the emitter's Explode. Four Splits plus Explode cost me 9 points in all, so I put fans on every spell. It made Power Up (2 points for +20%) and Size Up look poor.
- Explode. I never found a reason for a plain hit.

**Looked pointless or unclear (guesses)**
- Cooldown Up at 4 points: with seven slots, rotating through them looked better than buying recovery.
- Split Ring for a duel: most rays point away from the target.
- Create Terrain, Shatter and Transmute: at 3–6 points and with no damage figure, I couldn't judge what they would win.
- `on_bounce`, `when_near` and `on_expire`: I couldn't estimate how often they would fire under a fixed script.
- `lob` shares the `straight` card in the catalog, and so does `weightless`; `timed_fuse` shares `short_fuse`. Fine in a UI, confusing in JSON.

**Checker**
- "BookOverBudget { pts: 106 }" gives no per-spell prices, so I trimmed by hand arithmetic. Printing prices on failure would help.
- A repeated Explode warns usefully, and so does a trigger with no second emitter.

**Most excited to try**
"Molten Rain": `ball split split split split homing_drift explosive on_impact liquid:Lava` (25 points). Five homing blasts, each leaving a lava stream. The extra-emitter fee counts all five incoming rays, which was clear from the brief. I'd like to see whether the lava hurts the caster on a bad arc.
