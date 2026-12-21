# sonnet-06, round 1: library notes

Book: **Shardstorm Sexton**, mostly five-ray explosive fans in a rotation. Everything below comes from `check.sh` prices and card text. I ran no matches, so claims about play are guesses.

## Wanted but couldn't, or couldn't tell how
- **Choose an aim that hits.** This was the biggest gap. I couldn't tell what lift and power do at 100 or 300 px, how wide a Fan is, or what 65% gravity and gusts change. I spread my aims across keys and hoped.
- **Range-banded aim.** There is `min_distance` but no maximum, and one aim per key. A close and a far version of a spell costs two slots and their points.
- **Know what a combination does.** The checker reports peak per ray, not rays landing together, self-damage or how long a hazard lasts. Liquid and gas show a hit of 5 and no exposure damage, so I couldn't price Lava or fire fog against a blast and left them out.

## Obvious picks
- **Split.** 1 point per extra full-Power ray. `ball explosive` is 5 and the five-ray version 9. Nothing else I priced looked close, and all seven of my keys use it. This is probably the first thing to test.
- **Explode** (3 points, adds an 18 blast) is on almost everything with damage.
- **Power** then **Size** were where my leftover points went.

## Confusing or looked pointless
- **Cooldown Up** (4 points for up to 5s): between 5 and 17 points, dropping just 2 points of other runes saves the same turn for free, so I never bought it.
- **Second stages** are steep. Airburst into a five-ray fan is 20, against about 15 for a stronger single-stage fan. I kept one for the spectacle.
- `on_impact volcano` looks natural to write but needs an emitter between them. The warnings say so, but per rune.
- `liquid Lava` errors. The `liquid:Lava` colon form is only shown by one example.
- **Black Hole** at 8 points total looked cheap and fun, but with a scripted aim I couldn't tell how to set up a follow-up into it.
- **Warp and Carry**: a fixed aim can't pick a safe destination, so I skipped movement.

## Most excited to try
**Skyburst** (`ball airburst ball split×4 explosive power_up`): a cluster shell that opens at the top of its arc. I don't know whether the fan rains down or sails over the target.

I also wanted a `split×4 transmute:Lava` fan to turn the ground under the enemy into lava. It is only 10 points, but I couldn't judge its payoff without a match.
