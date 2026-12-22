# Library notes: Six Magma Letters (sonnet-08, round 2)

**Obvious pick: Lava.** Checker: Liquid, Brush, Create Terrain and Volcano Lava each did about 150–181 damage in the first turn to a standing target (120 health), and about 260–280 over three turns. The 3-point `brush:Lava` is enough. The six-turn floor slows one spell, but six different Lava spells cover six turns.

**Looked pointless:** `transmute:Lava` (12–38 damage) and `line liquid:Lava split split` (no safe cast at either distance). The five-ray explosive fan did 62 against 220 if every ray lands.

**Wanted and couldn't:** a way to test a book on real maps (cover, wind, slopes) or at gaps under 100 px. A way to tell the guided script "open with this, then hold that one back".

**Confusing:** a modifier in the wrong place drops `measured` for the whole book. `brush:Lava` with or without Range Up reports 0 self-damage at your feet, but 165 once `size_up` is added; I did not find out why. `ball when_near ... sticky` showed 0 damage that turn and 120 later.

**Most want to see:** how many round 2 duels end on the first Lava cast, and whether seat order decides them. If it does, a shared wait across all Lava shortcuts is worth trying.

**Measured by the checker:** points, waits, damage on level stone at 100 and 220 px.

**Guessed:** that the aim search finds lava shots over real terrain; that dig helps through cover; that keeping 130–250 px (`stand`) avoids my own pools; the priority order; that the explosive fan is useful between Lava casts.
