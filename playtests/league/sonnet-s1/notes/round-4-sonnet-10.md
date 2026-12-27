# Library notes: sonnet-10, "Light Fuse, Leave"

**Obvious pick.** `ball element:Gunpowder explosive`: 7 points, 2 turns, and the checker read 93 to 152 damage against 120 health.
`ball lob element:Gunpowder on_impact ball element:Lava` (16 points) read 130 at 100 and 220 px, a kill in one cast.

**Looked pointless.** Split: rays now share the spell, and the split recipes I tried read far lower than one Ball
(14 to 44 on the turn). `ball sticky short_fuse element:Gunpowder explosive` read only 14. `create_terrain:Gunpowder` as a trap
returned no cast. My old nested-split book no longer makes sense.

**Wanted and couldn't make.** A move that always means "get away from them". The job prefers the `stand` band, so with
`stand` [180,420] the warp refused to fire at 220 px. I also wanted one shortcut with two jobs ("opening" and "hurt").

**Confusing.** A null job row gives no `no_cast_because`. Lava trap rows show `from_them_px` null while
`damage_if_they_walk` is above 0. Damage does not rise steadily with `power_up` or range (one Gunpowder shot read lower at
100 px with more power_up), presumably because of where the cells settle.

**Jobs.** One: `ball lob warp` as "move" when below 60 health, because only placing counts at a table. No wall: the walls
measured were low (11 to 23 px) and cost a turn. No trap: the lava ones only hurt a rival who walks.

**Shown by the checker:** prices, cooldowns, damage against a passive target, self damage at my feet (about 90 for
Gunpowder), and how far the warp moved.
**Guessed:** that last-standing play rewards distance, that real rivals will escape much of the lava damage, that the
[300,600] band will not often walk me into trouble, and that "normal" risk beats "careful". None of this was tested in a match.
