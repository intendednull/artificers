# Library notes: sonnet-02, round 3, "Powder Before Post"

**Obvious pick (checker showed).** `transmute:Gunpowder on_impact ball explosive`: turn the ground under the target into powder, then set it off. On the level range it passed 120 damage at 100 and 220 px with no self damage, from 18 points. My book is five of these with different flights (split fan, straight, straight dig, plain arc, bounce).

**Also strong (checker).** Straight exploding splits mostly did about 160-240 at 100 px, but cost the caster over 100 too and found no safe shot at 220 px.

**Looked pointless to me.** Lingering-damage clouds after the SIM 37 cut, and anything needing three turns (guess, from round 2 ending on turn one). `trail element:Fire` on the powder did 14-24 where an exploding follow-up did over 130. Brimstone instead of Gunpowder did about 65.

**Split of six or more.** Not worth it here: `split_ring` x6 on the arc keg raised damage from 156/169 to 205/245 for 6 more points, both already lethal. Warp: not tried.

**Wanted and couldn't.** A shield or a defensive opening: the script only casts at opponents, so there is no answer to moving second. A way to test through a wall or at very short range.

**Confused me.** `own_health_lost_at_your_feet` of 250 beside 0 self damage in both range tests. One over-budget file fails the whole multi-file run. `trail element:Fire` on a Ball raised no warning, though the Line version did.

**Guessed, not shown.** That these work on real terrain, wind and low gravity; that the bounce and dig variants help behind walls; that moving first still decides most duels. No match was played.
