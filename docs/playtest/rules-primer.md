# Brimstroke rules primer (for LLM players)

Turn-based 1v1 wizard duel in a falling-sand world. Knock the other wizard to 0 HP or into the
abyss. Map 512×288 px; **x right, y DOWN** (y=0 is the top). Positions are hitbox centres.
**Angles: 0° = right, 90° = up, 180° = left** (so up-and-left is 135°). 60 ticks = 1 s.

**A turn:** Intro (1 s) → **Action** (20 s: move, at most one swift, one primary cast) →
**Retreat** (3 s, the shot is live; your `retreat` policy moves you) → Chaos (the world
settles) → Resolve (damage, deaths, next wizard). You plan the whole Action phase in one JSON
plan; the game runs it, then the opponent's turn, then asks you again.

**Economy:** mana 100 max, +25 at your turn start (+10 more if you passed). Each wand costs mana
and may have a cooldown in turns. **Overcast:** up to 20 mana short you may cast with
`"overcast": true`: mana → 0, 10 self-damage, Burning, ±15° aim wobble. Hover fuel refills to 100
every turn (+30 burst in Retreat).

**Aiming:** `power` 0–1 scales launch speed. Lobbed shots fall with gravity (`gravity_pct`) and
drift with **wind** (`wind` −1..1, positive blows right; scaled by the wand's `wind_pct`).
Instant deliveries (ray/arc/brush) fly straight. Use `sp match preview` to see the first 0.6 s of
a shot (what a human sees as the aim arc) before committing. `rel.bearing_deg` is the straight
line to a wizard; lobs need a higher angle, and `los.clear` tells you if a straight line is open.

**Hazards and statuses:** falling into the abyss (bottom) = instant KO (ring-out). Drops over
~70 px hurt. Lava/fire burn (**Burning**: damage at turn start); acid corrodes; smoke/toxic gas
chokes. **Wet**: half fire damage but double electricity. **Oiled**: any fire ignites an Inferno
burst. Water + lava → stone; oil floats on water and burns; gunpowder and gas explode from fire
or sparks; electricity spreads through water and metal. Explosions knock wizards back: blasting
someone off a ledge or into lava often beats raw damage. From round 8 (sudden death) a lava tide
rises from the bottom every round. The match is a draw after 30 rounds.

**Plan JSON** (`sp match act DIR --plan '<json>'`): `{"steps": [ ... ]}`, 1–16 steps, a `cast`
or `end_turn` only as the last step, at most one `swift`. If the plan ends without either, you
pass. Steps:

- `{"walk": {"dir": "left", "px": 40}}` (stops at walls it cannot step up)
- `{"hover": {"dir": "right", "ticks": 30}}` (`dir` left|right|up; uses fuel)
- `{"move_to": {"x": 140, "y": 160, "max_ticks": 240}}` (walks and hovers; refuses unsafe drops)
- `{"wait": {"ticks": 30}}`
- `{"swift": {"aim_deg": 45, "power": 0.6}}` (the utility spell; does not end the turn)
- `{"cast": {"wand": 2, "aim_deg": 38.0, "power": 0.75, "overcast": false, "retreat": "flee"}}`
  — `retreat`: `flee` (away from the shot), `left`, `right`, `hover_left`, `hover_right`,
  `stay`, or `{"to": [x, y]}`.
- `"end_turn"` or `{"end_turn": null}` (pass)

Examples: `{"steps":[{"cast":{"wand":1,"aim_deg":30,"power":0.8}}]}` — fire now.
`{"steps":[{"walk":{"dir":"right","px":30}},{"cast":{"wand":3,"aim_deg":150,"power":0.6,"retreat":"left"}}]}`
— step forward, lob left, then run left. An illegal plan (cooldown, mana, wrong turn) is
rejected with a reason and nothing happens; fix it and send again.
