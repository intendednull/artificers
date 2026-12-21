# Library notes, sonnet-10, round 1

## Seen in the card text and checker
- **Split looks like the obvious pick.** 1 point per extra ray, each at full Power, up to five rays. Six of my seven spells use it four times. Power_up costs 2 for +20% of one ray. I could not find a reason to build a single-ray attack above the cheapest tier.
- **The checker hides the difference.** Ball + Explode and a five-ray version both report peak_hit 14, peak_blast 18. A "total if all rays land" figure would help.
- **Cooldown cliff.** Price 4 skips no turns; price 5 ("ball explosive") skips one. From 15 to 20 points the skip stays about 6 turns, so I padded spells with power_up.
- **Trigger errors are clear.** "Place this trigger between two emitters" told me what to fix. It was less clear that Volcano is a modifier, so "on_impact volcano" fails.

## Could not tell how to
- **Aim.** I found nothing that says what lift is measured from, how far a given power flies, how wide a Split fan is, or how terrain sits between spawns. My lifts and powers are guesses spread apart on purpose, so that some spell should connect. This was the biggest gap by far.
- **Conditions.** I wanted to choose by height, wind or blocked line of fire. Only distance is available.
- **Pulse.** I wanted a Straight Ball carpet-bombing its path ("ball straight pulse ball lob explosive", 21 points). I couldn't tell whether the first release at 40 px would hit me, or whether "up to 3" leaves a 250 px flight uncovered, so I dropped it.

## Cards that seemed weak or confusing (guesses, not tested)
- **Liquid, Gas, Line:** reach of about 105 to 160 px against spawns about 200 to 310 px apart, so a script cannot open with them without walking or luck. Gas shows peak_hit 5.
- **Black Hole, Repulsion, Volcano:** 6 points, and the checker gives no damage figure for the field itself.

## Most excited to try
"Falling Crown": Airburst into a homing ring of five explosive Balls. It should forgive distance error, if the apex lands anywhere near the target. Second is "Mole Volley" (Straight + Dig + Split) for maps where rock blocks flat shots. I don't know whether a digging Ball still explodes usefully; it only compiles.
