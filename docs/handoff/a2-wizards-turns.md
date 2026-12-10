# Handoff: A2 wizards, bodies, turn machine (branch `a2-wizards-turns`)

Author: A2 implementer (Opus).

## What exists
- **`sim/src/sim/actors.rs`**: wizards and projectile bodies. Wizards are 8×14 boxes swept a
  pixel at a time against Solid and Powder cells (liquids give drag and stains, never block).
  Off-grid is open (the abyss, the sky); leaving left/right/bottom is a ring-out. Explosions
  (from casts and from reactions) hurt and launch wizards within crater radius + 8 px.
- **`sim/src/sim/turn.rs`**: the five phases, Sandbox mode, casting (one delivery + stat
  modifiers), overcast, sandbox tools, sudden-death trigger and Lava Tide rise, win check.
- **`sim/src/trig.rs`**: Q14 quarter-wave sine table built by integer Taylor series at compile
  time (golden test), `isqrt`.
- **Read API**: `Sim::wizards()`, `bodies()`, `turn()`, `check_actors()` (INV-5/6/8).
- **Tests**: `crates/sim/tests/scenarios.rs`, `crates/content/tests/a2_scenarios.rs`.

## Decisions to review (TUNE(neon) unless noted)
1. Physics constants are code (`actors.rs` top): walk 1 px/tick, gravity 0.19 px/tick², hover
   thrust net 0.16 px/tick² up, max climb 2 px/tick, gauge ≈ 2 s of thrust, air control,
   liquid drag (7/8 per tick, 1.5 px/tick cap, 60 % walk), rest speed 0.25 px/tick. A
   `physics` table in content would make them data (contract change).
2. Fall damage 8 + (drop − 70)/5, cap 20; drop is from the highest point since last support,
   reset while hovering or in liquid (running out of fuel high up still hurts). Wall slam at
   ≥ 6 px/tick.
3. Blast damage = blast.damage × (reach − d)/reach, impulse likewise plus a third as lift.
   Gunpowder chains stack per-cell damage (no cap, per CD §3.2.4).
4. Cooldowns tick at the end of the wizard's own turn, skipping the wand cast that turn, so
   "1 turn" skips exactly one turn. Mana/cooldowns are per wizard.
5. Stains decay 50 at the start of their wizard's own turn; status damage ticks are A3.
6. Wind per round: Calm ±10 cap 30, Gusty ±25 cap 100, Gale ±40 cap 100 (percent).
7. EndTurn in Retreat ends it early (→ Chaos). Swift is rejected (`CannotCast`) until A3.
8. Sandbox dummies have no seat and team 255; sandbox cap 16 wizards.
9. Knockouts happen at TurnResolve (Sandbox: same tick); no tombstone prop yet (A3).

## Open (A3 / backlog)
- Spell compiler (triggers, payloads, Flask/Brush/Arc/Saw/Drill/Mine behaviours), swift
  utilities, status effects and their damage, tombstone props, other calamities.
- Golden replay corpus for INV-2 now that the match has real turns.
