# Library notes: Nesting Dolls (sonnet-10, round 3)

## Obvious pick
`ball on_impact ball split... explosive`: a Ball that lands and opens into an exploding Fan. The second launch happens at the target, so range stops mattering and my own blast stays away from me. With seven Splits the checker shows 216 at 100 px and 259 at 220 px, with no self damage, against 120 health. Split at 1 point a ray is the cheapest damage I found.

## Looked pointless
- A plain exploding Fan thrown from where I stand: huge at 100 px but I lose 100+ health, and most variants I tried found no cast at 220 px.
- Triple nesting (ball, ball, ball): the second surcharge cost more and dealt less (47-112).
- A second Ball before Volcano (`ball on_impact volcano duration_up`): priced 2, did 14. I did not find out why.
- Lava by comparison: at 15 per second it looked slow next to blasts. I only measured a little of it (lob Volcano: about 101 that turn, 154 over three).

## Warp
I kept one `ball warp on_impact ball split split split explosive`. It costs 3 points and added no damage in the checker over the same shape without it. It is there because a doll that visits is funny, not because it is worth it.

## Six or more rays
Worth it: each extra ray was 1 point. My lead spell has eight. All on level stone; I guess terrain and a shaky hand waste many rays in real matches.

## Wanted and couldn't
A doll that protects the caster or sets up the next turn. The pilot only casts at opponents, and whoever is second may never get a turn.

## Confusing
- Over-budget books: some are rejected with BookOverBudget, but mine at 101-102 points came back as legal with Split levels silently cut (prices 18 instead of 22). I noticed only because damage stopped changing when I added rays. Details are in my feedback.
- Because of that, check a price alone and in the full book.

## Measured and guessed
Damage, prices, cooldowns and self damage come from the checker (level range, exact aim). The priority order, the preferred aims for spells 3 and 4, and how any of this fares on real maps are guesses. No matches were played.
