# Library notes, sonnet-07, round 2: "The Tinder Almanac" (99 points)

**The obvious pick: lava.** *Checker:* `ball volcano` (8 points) measured 172-174 damage that turn and 274-276 over three turns
against a standing target; `ball on_impact liquid:Lava` (12) and `ball straight on_impact brush:Lava` (14) were about the same.
Player health is 120. *Guess:* a guided defender steps out, so real damage is well below this. No match was played.

**Also strong.** Transmute to Gunpowder, then an exploding split Ball: 132-187 damage in one turn for 19-22 points (checker).
`ball airburst ball explosive` with five rays measured 180 and 143 for 20.

**Looked pointless.** *Checker:* `ball homing_drift explosive split split` and `ball explosive split split power_up` did 0 to a
standing target with my preferred aim (lift 20, power 70); the aim may be the cause. `ball straight pulse explosive` is
mostly Idle. Buying 8 points of volcano seemed to make dearer lava recipes hard to justify.

**What I wanted and couldn't.** A spell the script uses on purpose to set up the next one (lay oil or gunpowder now, light it
later). Guided scripts aim only at opponents and never plan a turn ahead. I also wanted a `when_near` trap: it measured 0 on the
first turn and 194-208 over three, but I could not tell whether an opponent who moves would ever set it off.

**Confusing.** `damage_that_turn` for lava assumes the target never moves. I could not see how quickly the guided script
escapes. The checker tests 100 and 220 px only, so my close-range list is a guess.

**Most want to see.** Per-spell results from guided matches: casts, damage, and how much lava damage was actually taken. Also a
checker case against a target that moves out of hazards.
