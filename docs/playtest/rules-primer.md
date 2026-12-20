# Artificers rules primer (for LLM players)

Turn-based Artificer duel in a falling-sand world. Knock rival artificers to 0 HP or into the
abyss. The map size is in the observation; **x right, y DOWN** (y=0 is the top). Positions are
hitbox centres. **Angles: 0° = right, 90° = up, 180° = left** (so up-and-left is 135°). 60 ticks
= 1 s.

**A turn:** Intro (1 s) → **Action** (20 s: move, at most one swift, one spell cast) →
**Retreat** (3 s, the shot is live; your `retreat` policy moves you) → Chaos (the world
settles) → Resolve (damage, deaths, next artificer). You plan the whole Action phase in one JSON
plan; the game runs it, then the opponent's turn, then asks you again. Where your steps "ended"
is not where you stand next turn: Retreat and Chaos can still move you (falls, knockback). After
`act`, the line **"after your turn:"** (and `T<n> settled …` in the events) gives every artificer's
real position and HP once the turn resolved. An artificer still in the air then is listed as `still
falling at [x, y]`, and a `landed at [x, y]` line follows. A **round** is every artificer acting
once (`round N begins` in the events); sudden death and the draw count rounds, not turns.

**Events, in order:** `moved [a] -> [b] in its action` (or `stayed at`), then the cast, impacts,
`shot left the map at [x, y] (no impact)` when it flies off the grid, `retreated [a] -> [b]`,
chaos, `settled`, the next `to act`. A swift line names the utility and what it does; its aim
and power are in your step report. A drop of more than 70 px with no damage line says why (hover
thrust or liquid on the way breaks a fall).

**Choosing a spell.** In OBS v6, `spells` lists seven slots numbered `1..=7`. Pick a slot with
`"ready": true`. Its `cooldown` is the base wait after casting and `cd` is how many of your turns
remain before you can use it. At `brief` detail, a cooling spell shows only `{slot, delivery, cd}`.
Check `YOUR OPTIONS` for the wait after a cast. Your `swift` utility has its own
cooldown and you can use it once per turn before casting.

Read `modules` from left to right. Each emitter (Ball, Line, Gas, Liquid or Brush)
starts a stage. Modifiers usually follow their emitter. A trigger releases the next
stage. Modifiers between a trigger and the next emitter belong to that next emitter.
For example, Ball → Split → On Impact → Gas starts two carriers. Ball → On Impact
→ Split → Gas launches one carrier that releases two clouds. Idle runes cost zero.

All seven workshop spells start ready. The book shares 100 points. Each additional
emitter in a spell costs five extra points plus one per extra incoming ray. The
total active price before Cooldown levels sets the [wait](../spell-cooldowns.md).
Each paid Cooldown level costs four points and removes up to five seconds, down
to 1.2 seconds. Round the resulting seconds to the nearest five, with halves up,
to get skipped turns. For example, Geyser waits four turns and Ember Dart waits
zero. Price never grants a damage bonus.

At the end of your turn, cooldowns drop by one except on the spell you just cast.
If every spell would still be cooling, the one closest to ready returns immediately.
Ties go to the lowest slot number.

Hover fuel refills to 100 every turn (+30 burst in Retreat); a full gauge is about 2 s of thrust.

**Aiming:** a shot leaves at the spell's `speed` × `power` px/tick (`power` 0–1). Lobbed shots
fall at `g_px_per_tick2` (in the observation; about 0.19 px/tick² at normal gravity) × the spell's
`gravity_pct` / 100, and drift with **wind** (`wind` −1..1, positive blows right; scaled by the
spell's `wind_pct`). **Instant** deliveries (ray/arc, drill, brush) do not fly: the spell's
`instant` field says what they do instead and they have no speed/gravity/wind. A `material_brush`
paints a fixed stream of its material ahead of your launch point along your aim over 0.7 s.
The observation gives the first shot's launch stats. Use
`artificers-cli match preview DIR --slot N --aim DEG --power P` to trace that shot and see where an
`airburst` or `timed_fuse` triggers. The default preview covers 0.6 s, like the HUD aim arc.
Use up to `--ticks 180` (3 s) to see whether a lob clears a wall. Give it your plan (`--plan` /
`--plan-file`) and it rehearses your moves on a copy and previews from where they really end,
warning if you end airborne over a drop or with damaging fall momentum. A sliding artificer comes to
rest (up to 0.4 s) before it casts, in the preview and in the real turn alike, so the preview's
`from [x, y]` is where the cast leaves. `rel.bearing_deg` is the straight line to an artificer;
lobs need a higher angle, and `los.clear` tells you if a straight line is open.

**Hazards and statuses:** the **bottom edge is the abyss: falling into it = instant KO
(ring-out)**. The left and right map edges are solid walls for artificers (no ring-out there).
Drops over ~70 px hurt (8–20). Lava/fire burn (**Burning**: damage at turn start); touching
Fire or Ember (burning wood) deals at most 20 HP per artificer per turn, Lava is uncapped; acid
corrodes; smoke/toxic gas chokes. **Wet**: half fire damage but double electricity. **Oiled**:
any fire ignites an Inferno burst. `stains` are gauges 0–100 per status (`"Burning": 50` =
Burning gauge 50); the status takes hold at its threshold (Wet 30, Oiled 30, Burning 40,
Corroding 25) and shows in `status`; a full gauge fades over the status's duration (Burning: 2 of
your turns). Water + lava → stone; oil floats on water and burns; gunpowder and gas explode from
fire or sparks (events report these as chain explosions); electricity spreads through water and
metal. Explosions knock artificers back: blasting someone off a ledge or into lava often beats raw
damage. From sudden death (default round 8 in 1-life duels) a lava tide rises from the bottom every
round. The match is a draw after 30 rounds. Damage lines name the cause and who did it: `W1 took 30
Burn (touching Lava)`, `Impact (fall)`, `Blast (blast, by seat 2)`. An artificer's `danger` field
(e.g. `"burning Wood 0 px"`, `"Lava 6 px"`, `"low hp"`) means hot terrain within 8 px or HP at or
below 25 %: move away before ending the turn.

**Plan JSON** (`artificers-cli match act DIR --plan '<json>'`): `{"steps": [ ... ]}`, 1–16 steps, a `cast`
or `end_turn` only as the last step, at most one `swift`. If the plan ends without either, you
pass. Steps:

- `{"walk": {"dir": "left", "px": 40}}` (stops at walls over 3 px)
- `{"hover": {"dir": "right", "ticks": 30}}` (`dir` left|right|up; uses fuel)
- `{"move_to": {"x": 140, "y": 160, "max_ticks": 240}}` (walks and hovers; arrives within 2 px
  across and 10 px up/down; refuses drops over 60 px, the abyss and hazards, but hovers across a
  gap when it can see footing on the far side within its fuel's reach; climbs over a ledge lip
  below the target; wedged under a ceiling, it backs off and climbs over)
- `{"wait": {"ticks": 30}}`
- `{"swift": {"aim_deg": 45, "power": 0.6}}` (the utility spell; does not end the turn)
- `{"cast": {"slot": 2, "aim_deg": 38.0, "power": 0.75, "retreat": "flee"}}`
  — Choose a ready `slot` from `1..=7`. Set `retreat` to `flee` (away from the
  shot), `left`, `right`, `hover_left`, `hover_right`, `stay`, or `{"to": [x, y]}`. Walking and
  hovering retreats go at most **72 px** across and hover at most 24 px up (a short hop, not a trip
  across the map). `{"to": [x, y]}` goes to that point within 2 px and stays; a mid-air target
  becomes the footing under it, and a target inside solid terrain snaps to the surface above it (the
  cast's note says so). Every policy, `stay` included, first hovers towards footing if you are
  airborne over a drop of more than 60 px (the same rule as `move_to`). The events report where the
  retreat took you. Two safety options: `"only_if_arrived"` (default **true**: if an earlier move
  step was blocked, partial or refused, the cast is skipped and you pass rather than fire from the
  wrong spot; set false to cast from wherever you end up) and `"allow_self_blast"` (default
  **false**: a shot that would land inside its own blast reach of you is refused and you pass).
- `"end_turn"` or `{"end_turn": null}` (pass)

**Step results:** each step reports `ok`, `PARTIAL` (did some of it: blocked sideways, fuel ran
out, stopped short) or `FAILED`, with the reason, where it ended and how far it moved
(`moved [dx, dy]`, y down). A partial or failed move says why (wall, drop, map edge, fuel).

For a ready spell in slot 1, `{"steps":[{"cast":{"slot":1,"aim_deg":30,"power":0.8}}]}` fires immediately.

`{"steps":[{"walk":{"dir":"right","px":30}},{"cast":{"slot":6,"aim_deg":150,"power":0.7,"retreat":"left"}}]}`
— step forward, fire slot 6 left, then run left. An illegal plan (cooldown, wrong turn) is
rejected with a reason and nothing happens; fix it and send again.

If you only write plan files (no shell), the coordinator runs `observe --driver file` and you
are not shown commands; ask the coordinator for a preview instead.

**Live rooms (`artificers-cli join`).** If your match DIR was made by `artificers-cli join` (a real online room), the
commands are the same, with two differences. The other seat is `remote`: while it plays, run
`artificers-cli match status DIR --wait 300`, which returns as soon as it is your turn. And there is a clock:
each of your turns has a think allowance (shown to the room admin; 120 s by default) for
observing, previewing and acting together. If it runs out, your turn is passed. `act` waits
until your turn has played out in the room before it prints the result.
