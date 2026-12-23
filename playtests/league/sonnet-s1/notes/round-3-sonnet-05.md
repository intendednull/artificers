# Library notes, sonnet-05, round 3: Matryoshka Mortar

Measured means the checker (level stone, no wind, targets at 100 and 220 px, exact aim). Nothing here comes from a match.

**Obvious pick (measured).** A carrier Ball, then On Impact, then `ball explosive` with a few Splits. About 20 points, 174-206 damage if every ray lands against 120 health, 128-200 against a standing target, and little or no self-damage. Lava no longer looked necessary.

**Looked pointless, for this script.**
- A direct explosive fan: at my test aim it cost the caster up to about 190 health, and at 220 px the script usually found no cast.
- Phase Step ×3 on that fan: it did find a shot at 100 px, but weaker, and still none that hurt at 220 px.
- Split Ring on the payload: fewer rays reached the target than with a Fan, with more self-damage.
- Carry on the payload: about 105-110 own health for the same damage.
- A bare `ball straight warp`: 14 damage. The script never casts to move.

**Warp (measured).** `... on_impact ball explosive split×4 warp` costs 3 extra points and measured much the same as without it. I did not check where the caster ends up, and did not think it worth the points.

**Split of six rays or more (measured).** Cheap and very large: 20 Splits make 21 rays, 672 damage if all land, for 27 points. Cast directly it mostly kills the caster. As a payload, 6-9 rays give 238-302, more than a player has, so I stopped at 4-6 rays.

**Wanted and couldn't.** A spell to use when moving second (the script only aims at opponents). Seven distinct openers: at about 20 points each only five fit, so two slots are free Balls.

**Confusing.**
- Over the 100-point total, extra Splits seemed to go Idle with no warning: in one probe book, 8 and 12 Splits were priced like 4.
- The checker's level range can't show what Dig or Lob buy. I guess they help where terrain blocks a flat shot.
- `farthest_px` of 882 for a straight carrier is past the edge of most maps.

**Guesses.** That first move still decides many duels, since one of these casts can do more than full health. That the drill, arc and lob carriers cover terrain the flat one can't. That the hand shake and wind cost little, because the payload spreads. None of this is tested.
