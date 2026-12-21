# sonnet-05, round 1: library notes

**Book:** Gravedigger Hail. Seven explosive-heavy slots: a drill volley, straight and homing five-ray volleys, a lobbed volley, a short Line fan, a long Line, and one Volcano.

## What the checker showed
- Split costs 1 point per level and each ray keeps full Power. `ball straight explosive` is 7 points (18 blast, 14 hit per ray); four Splits add 4 points for five such rays. `power_up` costs 2 per level for much less. Split looked like the obvious pick every time, and it is in six of my seven slots.
- Price drives cooldown steeply (7 points: 2 turns; 13: 5 turns), but with seven slots and one cast per turn I expect (not tested) that long cooldowns rarely leave me with nothing to cast. That makes `cooldown_up` at 4 points look weak. I bought one only because I had points left.
- `sticky` + `on_impact` gave a clear, useful warning ("releases the Ball before it can stick"). Good.
- Volcano, liquid and gas spells report `ball_radius`, hit 14, blast 0, so I could not compare them with explosive spells at all.

## What I couldn't tell how to do
- **Aiming.** Nothing reports flight distance, speed or arc, so lift and power for my homing and lobbed spells are pure guesses.
- **Fan width.** No card or stat says how far Split rays spread, or whether a Fan fired level from the ground hits the caster's own feet. I added `phase_step` to one volley on that guess.
- **Line reach.** Base reach (116 px) is well short of the spawn gaps (197 to 308 px across the catalog maps), so a long Line costs about seven `range_up`.
- **Dig distance** is not reported, so I don't know whether my drill clears a given ridge.

## Cards that confused me
- `short_fuse` and `timed_fuse` share one card name in the catalog.
- `lob` and `weightless` are listed under the card `straight`; `repulsion` under `black_hole`.
- `element` is a rune, but `liquid:Lava` attaches the material to the emitter directly. I wasn't sure which form was right where.

## Most exciting, not built
Ball › Gas (Oil) followed by an Electricity spark, or a Slime pool hit by ArcaneFlux. The reaction table makes these look great, but they need two or three emitters (surcharges), cooldowns of 6+ turns and timing I can't check, while a five-ray explosive is cheaper and certain. A preview of combo damage would get me to try them.
