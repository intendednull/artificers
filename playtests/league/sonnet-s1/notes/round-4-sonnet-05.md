# Library notes: Floor Is Optional (100 points)

**Obvious pick.** Lava. In the checker, `ball element:Lava` (4 points) reached 242–248 damage over three turns against a
target that only passes, with about 60–68 on the first turn. A Volcano Ball with Explosive and three Power Up (19 points)
did 88–118 on the first turn and 268–298 over three, against 120 health. I guess real opponents step out of the lava,
so the first-turn figure is the one I trust.

**Looked pointless.** Split, now that rays share the spell: `ball element:Lava explosive split` dropped to 17–18 first-turn
damage, from 52–71 without Split. `ball straight explosive power_up power_up` hit nothing behind a wall (expected). Extra
Cooldown Up on Lava spells, because of the 6-turn floor.

**What I built.** Three identical volcano balls, one Lava terrain ball, two Acid balls with short cooldowns for the turns
when Lava is recovering, and a Warp ball. Every shortcut starts ready, so repeating a recipe works around its cooldown.

**Jobs.** One: `ball warp` as "move" when below 40 health. It moved 285 px in the arm's-length test but returned no cast
in the open-ground test at 220 px, so it may rarely fire. A Stone Brush wall looked very good (stood all 8 turns, stopped
plain and exploding straight Balls, 1-turn cooldown). I left it out to keep six damage slots; that is a judgement, not a
measured result.

**Wanted and couldn't.** Several volcanoes plus a wall and more Power Up within 100 points. A way to see how a script does
against a target that walks out of lava. A test with four players.

**Confused me.**
- Changing the book's lift and power from 15/80 to 10/75 moved one spell from 47 to 86 first-turn damage, and I couldn't see why.
- A book over budget stops the whole check, including other files given in the same run.
- A job book with a delivery mistake reports `MissingDelivery` for one slot and no measurements for the rest.
- Empty shortcuts still show 14 damage (the free Ball), which looked like a bug at first.

**Not tested.** No matches. Friendly fire from my own lava on a crowded table, and the rising tide, are untried.
"Risk normal" is a guess: some trials showed up to 18 self-damage for the terrain and volcano spells.
