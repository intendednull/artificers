# Artificers play assessment · 14 December 2026

**Keep the dangerous scenery. Make building a spell feel as immediate as drawing a wall.** My favourite moment was a miss. An Ember Dart lit a shelf overhead. The opponent built a crystal bridge, caught fire, then got pitched down into the water as the shelf went up. Both players had reasons to care about where the next shot would land. That delayed punchline is the game I want to build around.

## What I watched

I recorded muted Chromium sessions on Fly v22, commit 2c21b15, client-325e4e7452ec60f5, SIM 17 / PROTO 6. Inputs came through real pointer and synthetic touch gestures on the live client. I reviewed time samples of the recordings alongside cast events. Times below refer to the private review clips. No player footage, audio judgment, hardware performance claim, or win-rate inference. These were short local matches on one arena with bots and controlled seats, not online games. Desktop capture cropped the bottom 143 px of the 1280×720 viewport. The 844×390 capture includes the whole dock.

| Clip | What happened | Design consequence |
| --- | --- | --- |
| Phone, 0–7 s | Codex 1 → Mod → Bouncy. A legal 4/10 budget, a red third slot and a lecture about order. The strip had told me to tap to add. Even the first screen offers dimmed Apex cards ahead of usable choices. | Make that tap modify Spark Bolt. Let the player move it deliberately, and show the resulting shot. |
| Phone, 12–27 s | Fire trickled down for several seconds before the bridge broke. Burning changed to Wet on landing. The gold Self-Own callout was easier to read than the cause. | Preserve the delay and particles. Keep the ignition source and advancing fire visible. Put the status change beside the falling player. |
| Phone, 28–32 s | The dotted arc, cancel target and gold launch flash read well. Volcanic Monolith left the upper right and the Ultimate banner hung over a quiet board. | Give a boundary miss a brief directional cue. Keep the reduced-motion and flash settings. Show the full selected spell and effect above abbreviated dock names. |
| Desktop, 5–25 s | Three seats, four casts including the next round. A point-blank self-hit, a crystal crossing and a shroom ring down in the gap all read differently. The second local seat also got “Your Turn”. | Show the incoming name and colour during a pass. Shorten quiet resolution only when it cannot swallow a delayed reaction. |
| Editors, 2–24 s | A thin stroke on the large dark Canvas barely registered. Wardrobe showed blocky swatches enlarged into a robe. Anvil showed my orange edit on a ring at three scales immediately. | Copy Anvil's instant feedback. Name the active material, ghost a valid spawn, and render the painted skin in matches before adding cosmetics. |

The title makes Quick Duel obvious. The lobby immediately flags the new player red for being unready. A neutral Ready prompt would teach better. Spellcraft asks for book, spell, slot, category, material, two budgets and a cooldown before it demonstrates the result. On this build the testbox uses a static cavern and stub readout (client play.rs and ui_view/canvas.rs). The parked UX-2 branch already has a real sandbox. Reuse it and measure it.

## Starter audit

I checked the four shipped RON books. All have two or more zero-cooldown standards. See the [follow-up range trials](playtest/starter-review-2026-12-14.md) for measured results. This is a role audit. Only the opening casts above got live coverage.

| Book | Create / remove | Fight and next experiment |
| --- | --- | --- |
| Ignis, 25/35 | Stone dome and brimstone drop / Magma Lance | Best opener. Fire plus oil makes a delayed trap. Show the line cut by the lance. |
| Volta, 29/35 | Crystal bridge and ice pillar / Thunder Cleaver | Excellent mobility. Teach wet conduction by showing the water payload before the arc. |
| Vial, 27/35 | Shroom dome / acid geyser and Mole Acid | The ring is legible. Demonstrate corrosion over time so the first hit doesn't undersell it. |
| Geoclast, 28/35 | Stone painter and dome / Mole Shatter and Forge Lance | Strongest builder. First two slots are construction. Try moving a clear attack earlier and show how the lance bores the near wall and converts a far wall to Metal. It cannot fill air. |

Keep large material volumes, durable fortresses, chain KOs and ridiculous self-hits. Compare time to first useful shot, whether a wall changes a route, and whether players can explain a collapse. Recheck all four books for build, breach, direct attack and recovery after every rune pass.

## Order of work

1. Finish the PM's perf, paint, focus and reconnect gates. Fix the observed one-tap modifier trap now. A modifier dropped by hand stays where placed. A tap can fit it before the final delivery. A trigger can join two adjacent shots. Keep this first change editor-only.
2. Bring forward UX-2's live testbox and clear controls. Fire on change, keep manual aim and reset, show the spell as a short sentence. Compare a shot before and after moving one rune. Watch for tiny duplicated controls, double wheel handling, auto-fire cost and stale catalog text. Pull QA-Harness-1 creator checks alongside this.
3. Replace the rigid grammar with one bounded left-to-right interpreter for preview and play. Adjacent deliveries fire in sequence. A modifier travels forward to the next delivery. A fork groups the next shots, a trigger attaches the next group to the preceding shot. For example, split a dart and a flask together, then move the split after an impact trigger to burst them from a crater instead. Show unmatched runes as dormant with the missing partner highlighted. Preview the emitted group count and cooldown. Limit total spawned work deterministically. Keep the five standard and two Ultimate choices. No migration project. Bump SIM, assess PROTO and OBS with PM, run INV-2, deliberately refresh goldens, test old-tab reload and review all starters before release.
4. UX-1 and UX-3 next for selected spell, handoff, lobby and editor feedback. Fold in Items-3 and in-match skins once readable at actual scale. Use F9 on the new build before further perf work. Prioritize rollback-safe grid invalidation, then projectile glow batching if measured. Defer opt-level and snapshot changes until profiled. No report uploads without security review.
5. Keep Replay-2 for reviewing causes. Stage Prof-1 and Share-1 after the new format settles, with security review for player data. Hub-1 follows a good quick experiment loop. Keep Hub-2, native online, Lives, Live-3, Map-1 and profile feats parked. Revisit camera cues before full camera motion, and test respawns separately from new spell mechanics.

Next recordings should compare the same edit and trajectory on both layouts, change maps and seats, include relay and P2P, and run a real phone pass. Require desktop and mobile smoke and a recorded rollback image for each deployment.
