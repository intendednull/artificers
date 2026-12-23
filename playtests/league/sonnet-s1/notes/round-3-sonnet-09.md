# Library notes: sonnet-09, "Return Address"

**Obvious pick (measured).** A carrier Ball, On Impact, then an exploding Ball with Splits. The fan opens at the landing point, so
the blasts stack there. At 19–22 points it measured well over 120 damage at 220 px with no self-damage. My book is five of
these with different routes: straight, normal arc, drill, lob and homing. The other two slots are free Balls.

**Looked pointless for this script (measured).**
- Splitting the first Ball: 8 rays listed 352 damage, but the test cast cost its caster 200, and at 220 px no safe shot was found.
- Line as a carrier: its reach is short (105 px base). With enough Range Up to reach far, it was dear or did little.
- Power Up stacked on one Ball: ten levels reached about 90 damage for 27 points.
- Lava: still about 150 over three turns, but roughly 100 on the first turn, and the target can leave it (guessed).

**Wanted and couldn't.**
- A defensive or setup spell. The script only aims at opponents, so a shield or an escape would never be cast on purpose.
- Trap books (When Near, Transmute to Gunpowder and wait). A first-turn kill leaves no time for them (guessed).

**Warp and big Splits.** I priced one Warp recipe (`ball warp on_impact gas carry`, 19) and did not pursue it, since it only did a
Ball's 14 damage. Splits of six or more on a later stage were strong (273 listed for 24 points) but more than needed. Three or four are enough.

**Confusing.**
- `damage_if_every_ray_lands` is sometimes lower than the measured damage, presumably because falls and statuses are not counted in it.
- `farthest_px` is null for some straight fans and 882 for others, which I read as leaving the map.

**Shown and guessed.** Damage, prices and self-damage come from the checker on level ground. That the different routes help against
real terrain, wind and cover is a guess: I played no match and could not test any map.
