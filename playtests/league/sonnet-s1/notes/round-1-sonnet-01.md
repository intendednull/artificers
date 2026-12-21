# Library notes (sonnet-01, round 1)

Book: Hailstorm Ledger, 100/100 points, compiles with no warnings. I ran no matches, so anything about how spells behave in play is a guess.

## Wanted but couldn't, or couldn't tell how
- **Aim with confidence.** The checker prices and compiles but says nothing about arcs, range or landing points. Lift and power were guesses, so I spread trajectories (flat, medium, mortar) to hedge. A landing-distance table would change my design more than any new card.
- **Range-aware scripting.** `min_distance` exists but there is no max. Short-reach spells (Spark Lance) can only be managed by ordering the near and far lists.
- **A lava or volcano zone-control book.** I couldn't tell what damage a pool or volcano does; the checker shows 0 blast and only the Ball's hit. I skipped it for lack of evidence, not because I think it is weak.

## Obvious pick
- **Split.** 1 point per extra full-power ray (checker: a 5-ray explosive Ball costs 9, a single one 5). Nearly every slot of mine uses it. It makes Power look poor: 2 points for +20% on one stat, against 1 point for another whole ray. Cooldown is the only visible brake, and it is mild.
- **Pebble** (`ball homing_drift`, 4 points, no cooldown) is an easy filler: it hits for 14 and is always ready.

## Confusing or weak-looking
- `cooldown_up` costs 4 to remove one turn, and on a cheap spell the fee can exceed the spell. I bought none.
- `volcano`, `black_hole` and `repulsion` read like emitters but must follow one. My first `ball on_impact volcano` made three Idle warnings; "Place this rune after an emitter" did not say the trigger needed an emitter between.
- The `card` field for `lob` and `weightless` is `straight`, and for `repulsion` it is `black_hole`. That suggests variants of one card, but the rune list alone doesn't explain it.
- `peak_hit` and `peak_blast` are separate, and I don't know whether one ray can deal both, or how a 5-ray spell adds up on one target. A "best-case total" number would help most.
- Emitter surcharge: the brief's "plus one per extra incoming ray" matters a lot for split-then-trigger chains. The checker shows only the final price, not the surcharge.

## Most excited to try
Hail Bloom: a homing Ball that splits at the top of its arc into five explosive Balls (`airburst`). I am guessing it carpets the enemy; I don't know the fan angle or whether it fires at all if the Ball hits a roof first. Second: Aftershock Ring (impact, then a five-way ring), which might also hit me if thrown short.
