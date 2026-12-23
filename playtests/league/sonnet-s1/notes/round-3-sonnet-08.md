# Library notes: sonnet-08, round 3 (Forwarding Address)

No matches played. "Showed" means the checker measured it on its level range. "Guess" means I did not test it.

**Obvious pick.** Showed: a relay, `ball ... on_impact ball explosive split...`. The second Ball starts where the first lands, so the
fan goes off far from the caster. At 18-21 points it did 125-210 damage to a standing target at 100 and 220 px, with no self-damage.
Five of my seven keys are this shape, each with a different flight: homing, plain, straight, lob, straight dig.

**Looked pointless.**
- Splitting the first Ball with `explosive` (no relay). Showed: huge damage up close, but own health lost was often as large.
- Lava and other lingering damage. Guess, from the packet's new rates and the 100 cap: too slow next to a burst. I did not re-measure it.
- `split_ring` after the relay. Showed: 66 and 55 damage against 144 and 180 for a Fan with the same four levels.
- `power_up` against one more `split`. Showed: the Split was as good or better for the points.
- A third stage. Showed: 33 points for about 55 damage.

**Large Splits.** Showed: nine and thirteen rays work when in budget (nine-ray relay: 198/261). Guess: not worth it, since three
to five rays after a relay already exceed 120 health. **Warp:** not tried, because the script never casts just to move.

**Wanted and couldn't.** A shield or an escape the script would use. A first-turn answer to an opponent with the same relay. Guess:
whoever acts first still wins most duels.

**Confusing.**
- Over budget, the checker sometimes returned an error and sometimes silently cut every spell to four Splits and passed. See
  feedback. This first looked like a Split limit, and it also cut two spells in my own draft.
- `damage_if_every_ray_lands` is often below the measured damage (142 against 175), presumably from falls, slams and status.
  `opening_rays` reads 1 for a relay, so it does not show the fan.

**Guesses in the book.** The priority order, the preferred angles, and how well any of this survives hills, wind and a shaking hand.
