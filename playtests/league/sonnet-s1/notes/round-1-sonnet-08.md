# sonnet-08, round 1: library notes (Splinterstorm Eight)

I ran no matches. "Checker" means check.sh showed it; "guess" is my own reading.

## What I couldn't tell how to do
- **Aim.** I could not tell whether `lift` is measured from the line to the opponent or from the horizontal, or how far a given `power` carries. With fixed lift and power per slot this is the biggest decision in the script, and nothing in my folder answers it. I hedged with Straight and Line spells and a different arc for each lobbed one (guess).
- **Reach** of Line, Brush and streams in pixels. The checker gives blast radius, not length or spread.
- **Liquid damage.** A lava payload shows no number (checker: ball reports blast 0), so I can't value Volcano or Lava against Explosive.

## Obvious picks
- **Split.** 1 point for another full-power ray, against 2 points for +20% from Power or Size (checker: one Power Up took blast 18 to 21). I put it on most spells. This looks like the clearest balance outlier, although the price also raises cooldown.
- **Explosive** (3 points) is on every one of my spells. I found no other direct damage I could price.
- **Cooldown.** With seven slots and at most one cast a turn, any cooldown up to 6 turns never leaves me with nothing to cast if I rotate. So Cooldown Up (4 points) looked pointless for this script.

## Confusing or weak-looking
- `catalog.json` lists `short_fuse` as the card for both `timed_fuse` and `short_fuse`, and `straight` as the card for `lob`.
- Liquid needs `liquid:Lava`; the rune's `materials` list does not say the syntax (the brief's example does), and the error message doesn't show it.
- The over-budget error gives only the total, not per-slot prices, so trimming is guesswork until it compiles.
- Airburst at the top of an arc seemed hard to use with a fixed-power script (guess).

## Most excited to try
**Crown of Ruin:** `ball homing_drift on_impact ball explosive split_ring` ×4. A seeking carrier that opens into a five-ball ring of bombs where it lands. I don't know whether the ring stacks on the target or scatters. Second: **Slag Gift**, an explosion followed by a lava pour, to make the landing spot stay dangerous.

## Wanted
A `check.sh` preview that prints each slot's landing distance on flat ground and a self-damage warning at close range.
