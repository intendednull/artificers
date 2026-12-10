# Brimstroke rules primer (for LLM players)

Turn-based 1v1 wizard duel in a falling-sand world. Knock the other wizard to 0 HP or into the
abyss. The map size is in the observation; **x right, y DOWN** (y=0 is the top). Positions are
hitbox centres. **Angles: 0° = right, 90° = up, 180° = left** (so up-and-left is 135°). 60 ticks
= 1 s.

**A turn:** Intro (1 s) → **Action** (20 s: move, at most one swift, one primary cast) →
**Retreat** (3 s, the shot is live; your `retreat` policy moves you) → Chaos (the world
settles) → Resolve (damage, deaths, next wizard). You plan the whole Action phase in one JSON
plan; the game runs it, then the opponent's turn, then asks you again. Where your steps "ended"
is not where you stand next turn: Retreat and Chaos can still move you (falls, knockback). After
`act`, the line **"after your turn:"** (and `T<n> settled …` in the events) gives every wizard's
real position and HP once the turn resolved.

**Economy:** mana 100 max, +25 at your turn start (+10 more if you passed). Mana above 100 is
lost: passing at the cap wastes the income. Each wand costs mana and may have a cooldown in
turns. **Overcast:** up to 20 mana short you may cast with `"overcast": true`: mana → 0, 10
self-damage, Burning, ±15° aim wobble. Hover fuel refills to 100 every turn (+30 burst in
Retreat); a full gauge is about 2 s of thrust.

**Aiming:** a shot leaves at the wand's `speed` × `power` px/tick (`power` 0–1). Lobbed shots
fall at `g_px_per_tick2` (in the observation; about 0.19 px/tick² at normal gravity) × the wand's
`gravity_pct` / 100, and drift with **wind** (`wind` −1..1, positive blows right; scaled by the
wand's `wind_pct`). Instant deliveries (ray/arc/brush) trace their whole path at once. `sp match
preview` shows where a shot goes: 0.6 s by default (what a human sees as the aim arc), up to
`--ticks 180` (3 s) to see whether a lob clears a wall. Give it your plan (`--plan` /
`--plan-file`) and it rehearses your moves on a copy and previews from where they really end,
warning if you end airborne over a drop. `rel.bearing_deg` is the straight line to a wizard;
lobs need a higher angle, and `los.clear` tells you if a straight line is open.

**Hazards and statuses:** the **bottom edge is the abyss: falling into it = instant KO
(ring-out)**. The left and right map edges are solid walls for wizards (no ring-out there).
Drops over ~70 px hurt (8–20). Lava/fire burn (**Burning**: damage at turn start); touching
Fire or Ember (burning wood) deals at most 20 HP per wizard per turn, Lava is uncapped; acid
corrodes; smoke/toxic gas chokes. **Wet**: half fire damage but double electricity. **Oiled**:
any fire ignites an Inferno burst. Water + lava → stone; oil floats on water and burns;
gunpowder and gas explode from fire or sparks (events report these as chain explosions);
electricity spreads through water and metal. Explosions knock wizards back: blasting someone off
a ledge or into lava often beats raw damage. From round 8 (sudden death) a lava tide rises from
the bottom every round. The match is a draw after 30 rounds. Damage lines name the cause and who
did it: `W1 took 30 Burn (touching Lava)`, `Impact (fall)`, `Blast (blast, by seat 2)`. A wizard's
`danger` field (e.g. `"burning Wood 0 px"`, `"Lava 6 px"`, `"low hp"`) means hot terrain within
8 px or HP at or below 25 %: move away before ending the turn.

**Plan JSON** (`sp match act DIR --plan '<json>'`): `{"steps": [ ... ]}`, 1–16 steps, a `cast`
or `end_turn` only as the last step, at most one `swift`. If the plan ends without either, you
pass. Steps:

- `{"walk": {"dir": "left", "px": 40}}` (stops at walls over 3 px)
- `{"hover": {"dir": "right", "ticks": 30}}` (`dir` left|right|up; uses fuel)
- `{"move_to": {"x": 140, "y": 160, "max_ticks": 240}}` (walks and hovers; refuses drops over
  60 px, the abyss and hazards, but hovers across a gap when it can see footing on the far side
  within its fuel's reach)
- `{"wait": {"ticks": 30}}`
- `{"swift": {"aim_deg": 45, "power": 0.6}}` (the utility spell; does not end the turn)
- `{"cast": {"wand": 2, "aim_deg": 38.0, "power": 0.75, "overcast": false, "retreat": "flee"}}`
  — `retreat`: `flee` (away from the shot), `left`, `right`, `hover_left`, `hover_right`,
  `stay`, or `{"to": [x, y]}`. Every policy, `stay` included, first hovers towards footing if
  you are airborne over a drop of more than 60 px (the same rule as `move_to`).
  Two safety options: `"only_if_arrived"` (default **true**: if an earlier move step was
  blocked, partial or refused, the cast is skipped and you pass rather than fire from the wrong
  spot; set false to cast from wherever you end up) and `"allow_self_blast"` (default
  **false**: a shot that would land inside its own blast reach of you is refused and you pass).
- `"end_turn"` or `{"end_turn": null}` (pass)

**Step results:** each step reports `ok`, `PARTIAL` (did some of it: blocked sideways, fuel ran
out, stopped short) or `FAILED`, with the reason, where it ended and how far it moved
(`moved [dx, dy]`, y down). A partial or failed move says why (wall, drop, map edge, fuel).

Examples: `{"steps":[{"cast":{"wand":1,"aim_deg":30,"power":0.8}}]}` — fire now.
`{"steps":[{"walk":{"dir":"right","px":30}},{"cast":{"wand":3,"aim_deg":150,"power":0.6,"retreat":"left"}}]}`
— step forward, lob left, then run left. An illegal plan (cooldown, mana, wrong turn) is
rejected with a reason and nothing happens; fix it and send again.

If you only write plan files (no shell), the coordinator runs `observe --driver file` and you
are not shown commands; ask the coordinator for a preview instead.
