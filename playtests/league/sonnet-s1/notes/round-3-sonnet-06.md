# Library notes (sonnet-06, round 3, "Unlicensed Fireworks")

Measured means the checker's standing target on level ground. I played no matches.

**Obvious pick:** a Ball that launches a second Ball split many ways, with Explode. Each split costs 1 point. A Black Hole on the first Ball (25 points, 5 splits) measured 226/225 damage at 100/220 px with no self-damage. Airburst (19 points) measured 161/154. Health is 120, so whoever gets a good shot first probably wins. That is a guess from these numbers.

**Looked pointless:** `ball straight dig split...` and `ball straight phase_step split...` did little or nothing on the test range. Lingering elements are slow now, and next to a split blast they looked weak.

**Wanted and couldn't:** a fireworks finale with a split before the airburst as well as after. It measured 0 damage and 200 own health lost at my feet. A bouncing squib that splits on each bounce and still explodes: Explode after a terminal `on_bounce split` is Idle.

**Confusing:**
- `ball airburst volcano` was priced at 2 points and measured like a plain ball, with no warning that I saw. I guess the payload is Idle.
- `ball lob bounce bounce on_bounce split split split explosive` warns "Place this rune after an emitter". The rune is after one; the real reason seems to be that the trailing split ends the chain.
- `farthest_px` can be null.

**Big splits:** 5 rays after a trigger were worth their points. I tried up to 6 split levels, and a Split Ring of 7 measured worse than a 5-split Fan at 100 px (101 against 161) after an Airburst. I did not try Warp as a movement tool in real terrain; `ball warp on_impact ball split_ring x7` measured 182/144, at 24 points.
