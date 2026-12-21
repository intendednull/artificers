# sonnet-02, round 1: Bellfall Volley (100/100)

"Checker" means check.sh showed it. "Guess" means I did not verify it: I ran no matches.

**The obvious pick**
- Checker: Split costs 1 per extra ray at full Power. `ball straight explosive split×4 power_up` is 13 points, 5-turn cooldown, peak hit 16 and blast 21 per ray. The same Ball with three `power_up` and no split is also 13 points, for 22 and 28 on one ray.
- Guess: five rays beat one bigger ray nearly every time. Split went into five of my six spells.
- Guess: `straight` is close to mandatory for a script that cannot see terrain or solve arcs.

**Couldn't make, or couldn't tell how**
- I wanted a volcano on a second stage. `ball lob explosive on_impact volcano` warns that On Impact must sit between two emitters. Volcano and Black Hole read like things that are launched, but they need an emitter first.
- I wanted a timed bomb, `ball straight explosive sticky short_fuse`. The checker says Short must sit between emitters, although the card reads as a delay on the Ball itself.
- I couldn't tell how wide a Fan spreads, how many rays can hit one player, what HP is relative to these peaks, or how lift and power map to distance. So my one arcing spell (lift 35, power 70) is a pure guess.
- Black Hole and Volcano show "peak_hit 14, ball radius 3". That is the Ball, and says nothing about the field's strength, radius or length.

**Confusing or pointless**
- Gas and Liquid show peak_hit 5 and no blast. Without a material number they looked weak beside an 11-point explosive fan, so I skipped them.
- `lob`, `weightless` and `boomerang`: I saw no reason to take them in a scripted duel (guess).
- `timed_fuse` and `short_fuse` share one card name, as do `split`/`split_ring`, `straight`/`lob`/`weightless` and `black_hole`/`repulsion`. In the JSON that reads like a mistake.
- Slime + Electricity "Slime burst" looks great, but needs two deliveries landing on the same spot, which I couldn't aim with confidence.

**Most excited to try**
Grave Bell: `ball straight black_hole duration_up on_expire ball explosive split_ring×4`. The idea is to drag the opponent to one spot, then ring it with five blasts. I haven't seen it run; the blasts may miss if the ring flies outward before landing. Second is Ring of Moles, a digging ball that bursts into five explosive balls.

**Tooling**
- Over budget returns only `BookOverBudget{pts:103}`, without per-spell prices.
- An empty slot being a free 14-damage Ball with no cooldown makes it a strong seventh pick.
