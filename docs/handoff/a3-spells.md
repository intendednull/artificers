# Handoff: A3 spells, statuses, swift utilities (branch `a3-spells`)

Author: A3 implementer (Opus). `SIM_VERSION = 4`.

## What exists
- **`sim/src/sim/spell.rs`: compiler and runtime.** `compile(tables, wand)` turns a wand into
  up to three `Node`s (`Cast := Modifier* Delivery (Trigger Cast)?`). Each node has its own stat
  modifiers (`Copies`, `Spread`, `DamagePct`, `ImpulsePct`, `GravityPct`, `CraterPct`, `Bounces`,
  `CellsPct`) and behaviours (`Trail`, `Cryo`, `Dig`, `Homing`), plus the trigger that fires the
  next node. A body carries its own node and `(book, wand, stage)`. When a trigger fires, the
  next node is recompiled from the spellbook.
  - All eight deliveries work: Bolt, Lob (bomb, canister), Flask, Brush, Arc, Saw, Drill, Mine.
    So do all three triggers: OnImpact, Timer, Apex.
  - `Sim::advance(&self, body, writes) -> Step` moves one flying body one tick against a
    read-only world. The grid writes it wants (dig, ignite, trail) go to `writes`; the pipeline
    applies them and the preview discards them.
- **`Sim::preview_shot`**, per Fable's ruling. It runs the same launch code and `advance` as the
  pipeline. The contract types `ShotPreview`, `PreviewImpact` and `PreviewHit` were sent to the PM
  as standalone commit `a3-contract-preview` @ 76e0094.
- **`sim/src/sim/status.rs`.**
  - A status is active while its gauge is at or above its row's `threshold`.
  - `DamageTakenPct` applies to all damage (`status::hurt`).
  - `StartOfTurnDamage` ticks at the start of the wizard's own turn, then each gauge decays by
    `ceil(100 / duration_turns)`. This replaces A2's flat 50.
  - Wet washes off Burning, Oiled, Corroding and Slimed, and keeps Burning from rising.
  - Inferno: see decision 3.
  - `StatusApplied` is emitted on the threshold crossing.
- **`sim/src/sim/swift.rs`:** Blink Step, Painter's Bridge (Wood and Ice rows), Vine Grapple
  (straight reel-in, via `Wizard.reel*`), Gust Wave and Cleanse Splash.
- **Golden replay corpus.**
  - `tests/replays/*.json` holds three bot matches on the starter maps with the shipped books,
    Lava Tide from round 3.
  - `artificers-cli replay trail | verify | record-corpus` drive it, and `harness::replay` is the library
    side.
  - `ci.sh` INV-2 now also compares native and wasm on every corpus file, and checks native
    against the stored trails.
  - **Re-record after any `SIM_VERSION` bump:** `target/debug/artificers-cli replay record-corpus tests/replays`.
- **Tests:**
  - `crates/content/tests/a3_spells.rs` covers every Ignis, Volta and Vial wand and swift against
    its CD §3.4 signature play, plus mines, saw, drill, homing, grapple, bridge, the trigger-chain
    bound (27 bodies), Inferno, and the preview-equals-flight property over every shipped wand.
  - Unit tests in `spell.rs` (grammar, soft cap, fan symmetry) and `status.rs` (DoTs, decay,
    Wet ×2 shock and ½ burn, Inferno, washing).
  - `harness` replays the corpus with INV-3/4/5/6/8 checked every tick and snapshot round trips
    while spells are in flight.

## Decisions to review (TUNE(neon) unless noted)
1. **Casting.**
   - Direct-hit soft cap: 45 per cast, split across copies (`45 / copies` per body).
   - A trigger fires its payload at 60 % of the payload's module speed.
   - Airburst fires at the apex or at 72 ticks.
2. **Trigger directions.**
   - OnImpact on terrain fires away from the surface. The direction is the inverse of the summed
     solid offsets in a 5×5 box.
   - OnImpact on a wizard fires straight up.
   - Apex fires straight down.
   - Timer fires along the velocity, or away from the surface if the body is resting.
   - A body with a pending Timed Fuse comes to rest instead of detonating on impact.
   - Instant deliveries (Arc, Drill) and spent brushes leave a marker that waits out a fuse.
3. **Statuses.**
   - Inferno happens when an active Oiled wizard touches fire or takes a spark-bolt hit. It
     deals a 12 burst (doubled by Oiled to 24), sets Oiled to 0 and Burning to 100. Wet wizards
     never catch. A4: no burst on a wizard already Burning, and fire contact keeps oil from
     coating a dry wizard that tick (see `a4-sim-fixes.md`).
   - Cryo sets the Chilled gauge to 100. Chilled is inert in Phase 1 because it has no status row.
   - Overcast Burning is still set to 100.
4. **Deliveries.**
   - **Spark Bolt** sets at most 3 flammable liquid or gas cells alight in flight, and 3 cells
     around a terrain impact (burnable cells first). A Cryo bolt never ignites.
   - **Bounces:** any surface with `bounce > 0` gives a free bounce. A bolt keeps full speed off
     it, which makes Crystal a mirror.
   - **Brush** paints a two-cell-thick line, `cells / 2` px long, over 42 ticks. A root stream
     follows the caster's live aim and starts 7 px out. Power is ignored.
   - **Saw** chews `Soft` solids, bounces off the rest, and may hit its caster after the first
     bounce.
   - **Drill** bores a 14 px tunnel through hardness ≤ 120 (Stone yes, Metal no). It hurts other
     wizards in the bore and never its caster.
   - **Mine:**
     - Flies through wizards and sticks on its first terrain contact.
     - Arms once the casting turn is over (60 ticks in Sandbox), and falls again if its support
       is blasted away.
     - A stuck mine does not block quiescence.
   - **Arc:**
     - Stops at the first wizard or terrain.
     - Chains through Wet wizards to the nearest wizard within 60 px, up to 2 hops.
     - Starts a `Conduct` flood at the first conductive cell on its path and near its end, and
       leaves an Electricity cell at its end.
     - Knockback is 3 px/tick, ×1.5 on a Wet target.
   - Arc and Drill have no body. They emit a `BodySpawned` + `Impact` pair under a fresh id.
5. **Modifiers.**
   - Homing steers at 0.16 px/tick² toward the nearest standing wizard within its radius,
     including the caster once the body has cleared it.
   - Trail lays at most 4 cells per tick and 160 per body, starting once clear of the caster.
   - Cryo affects radius 10 or the crater, whichever is larger. Its freeze mapping is derived
     from the reaction table: Water → Ice (the solid that melts into it) and Lava → Stone (what
     water turns it into). It also puts out flames.
6. **Swift.**
   - Allowed in `Action` and Sandbox; `Retreat` rejects it with `CannotCast`. Sandbox has no
     once-per-turn limit.
   - A fizzle (Blink into rock, a grapple that hits nothing) still spends its mana and cooldown.
   - The swift cooldown skips its tick at the end of the turn it was used, like wands do.
   - **Blink** reach is `range × power %` (at least 8). It backs off up to 8 px to fit the hitbox.
   - **Bridge** starts 6 px from the caster's centre and never paints inside a wizard.
   - **Grapple** reels at 6 px/tick for up to 60 ticks with gravity off. It ends within 10 px of
     the anchor, when blocked, or when blasted.
   - **Gust Wave:**
     - A 60° cone with 5 px/tick knockback, falling off with distance.
     - Clears every gas in the cone.
     - Fans up to 200 flames 2–4 px downwind and pushes up to 600 liquid cells 3 px.
   - **Cleanse:** its water is the material that stains Wet. It leaves Wet at 60 at least.
7. **INV-6 (changes A2 code):** the stuck counter now counts only `Solid`-phase overlap. The
   corpus found Embers raining through a hitbox for over 30 ticks. Powder still blocks movement,
   and the lift-out logic is unchanged.
8. **Preview semantics.**
   - Brush is also `instant` (the painted line).
   - An unknown wizard returns `BadTarget`.
   - When a trigger consumes the carrier (apex, spent fuse), the path ends with `impact: None`.
   - For a resting fuse body or a stuck mine, `impact` is the resting point.
9. **Property test location:** the preview property test lives in `content/tests`, not `sim`.
   `sim` cannot dev-depend on `content` without a dependency cycle and a `Cargo.lock` change.

## Open (backlog)
- **Tombstones** (CD §1.3) need a contract change:
  - a tombstone material in `Tables`, because the sim may not pick one by name;
  - for a falling prop, a `BodyKind::Tombstone` view.

  Masks already reach `SeatInit`; `State` would keep them per seat.
- **Lava Tide on Ice/Metal maps (Acid):** needs B2's `tide` level metadata and a second material
  on `CalamityProps::LavaTide` (a contract change).
- **Other calamities:** Alchemical Storm, Ceiling Collapse, Arcane Meltdown.
- **Status behaviours not built:** Burning sheds sparks; Slimed, Choking, Shocked and Polymorph
  behaviours (Phase 2).
- **E1:** delete the `agent` mirror of `Shot::compile` and the projectile integration; call
  `Sim::preview_shot`.
- **G2:** `SimEvent::Cast` does not carry the delivery kind. Render and audio can tell bodies
  apart by `BodyKind::Projectile { module }`.
- **Perf:** no bench yet of spell-heavy scenes (27 bodies with trails, gust over a full cone).
  Every path is capped, but it is unmeasured.
