# Known issues: suppression and regression-watch ledger

Living document (AGENTS rule 13). QA briefings point playtesters here so known items are not
re-reported, and so recently fixed items are re-verified by a *different* seat or archetype than the
one that found them. (The "firewalled naive first-timer" archetype is deliberately **not** given this
file.) Judge everything under AGENTS rule 12. Owner: PM; QA units and fix units update it.
QA5 baseline from 2026-12-12. Refreshed 2026-12-21 (`SIM_VERSION = 35`, `PROTO_VERSION = 8`, 36 workshop cards, 5 starter books incl. `Zephyr`).

[Measurement owners](coverage-map.md#measurement-owners) lists the automated evidence for closing
an issue. Recheck with another scripted seat or agent. File a missing reproduction against
the owning track rather than requiring a player to reproduce it.

## §1 Recently fixed: re-verify with a rotated seat

**WebGL startup and recovery.** The phone case in `scripts/loading-walk.mjs` checks
the initial backing size. `node scripts/test-lifecycle.mjs` covers foreground return,
prompt restoration, the retry guard, blocked storage, editors and match modes.
The [cross-browser walk](coverage-map.md#cross-browser-walk) forces a loss in the Lab.
Simulator context loss remains open even after eliminating oversized startup targets.
Recheck a running relay game after restoration and preserve manual Reload in editors.

**Copy and save notices.** In both Anvils and the Wardrobe, copy and immediately close the share window.
Check Mirror, the last inks and the test cavern on phones. A long notice in a desktop match must clear the dock
and the first cast hint. In a six-seat Powder Mill match on a phone, look for the player behind the fifth health
reading. Numbers that move onto the bar must leave the lives visible, then return when the character moves away.

**Item Anvil.** At 640×360 with 59 px side cutouts and 16 px below, open Paint icon, clear the picture and pick the last colour.
Draw down the left edge. The canvas should stay in place as the count reaches 16. Undo once and check that the stroke disappears.
Try the seventh custom ink, the last template and Apply to draft. Repeat at 568×320 and 667×375.

**Runic Anvil on short phones.** Open Swift and drag one rune past another. The targets must stay put until release,
then Swift should close and the moved rune should be selected. Check Paint icon before and after, rename a book
without leaving the field, and read the price and wait on both cards in Try combos. Repeat with side cutouts.

**Indirect damage and replay knockouts.** A phone could show no cast damage despite 106 indirect
points in the scores. Check the log heading against the sum across players, including any indirect
hits already on cast lines. Seek back from a stolen life to before the knockout. Check All and
Highlights, then play through again. The knockout and stolen life should arrive together once.

**Try swap.** The first preview could lose a custom spell title until the next click.
`a_trial_changes_only_the_selected_element_and_put_back_preserves_an_unsaved_edit`
checks the temporary title and the draft. Recheck a full book with the last shortcut selected.

**First shots.** Check that a wall or a displaced rival retires the opening advice. The cross
belongs at the first projectile's terrain impact and the plate on the incoming side when free.
After a knockout check a phone pick in both Live modes. The suggestion must go on a tap or
a change to its footing. Keep the outline inside the safe area. It once passed the selection test without being registered in the plugin.

**First visit.** A swipe from (84, 280) to (34, 260) on a 667×375 phone opened the Wardrobe.
Check that a tap still opens it and the swipe stays in the Lab. In Quick Duel the solo player
should see Mark Ready before Start Match. In Live Trial the opening spells used to say FIRST TURN.

**Score panel.** Recheck the upper left spawn on The Powder Mill on desktop and phone.
The active row used to tint the player behind it even after the panel faded. Keep the
arrow visible and check that the glow stays off until the player clears the edge.

**Players in gas.** Fire swallowed the orange rim and Hex Ooze swallowed pink. Recheck both in
six-seat matches on The Powder Mill and Crystal Conduit with the narrow and wide rims. Look for
scattered amber grains in Gunpowder and dark crosses in Brimstone, including the spell preview.
**Keg launches.** Five of 36 powder contacts used to trap a player in fresh embers.
Recheck a fuse from both ends and a shot into a keg at the caster's feet. Look for fire after
the throw and a second change of direction from a later keg, with no second reaction hit in
the same damage tick. [Contact and spell checks](keg-launches.md).

**The watcher's final turn.** A party can clear the match just before the viewer renews.
The refusal used to dismiss a result or drop the last buffered turn. On Obsidian Spire, let
two friends play while a third watches. Reload the guest about 52 seconds after the viewer
joins and have the host concede at 56 seconds. Wait past the first minute, then open Watch
Replay. Try a slow viewer too. The repeatable browser walk is `scripts/first-player/ending.py`
on the separate `wip/watcher-film` branch.

**Six-seat Crown Hunt.** With the reason, highlight and a long cast log, the summary buttons
used to sit below the frame on desktop. Check both player and watcher on The Powder Mill.
At 667×375 with 44 px side cutouts, seek to the end and check that 100% clears Restart.

**Replay highlights.** Opening an older replay could repeat the time and caster before a recorded
line and append a second damage total in the log. Check both complete lines and short descriptions.

**Leaving a Live Trial.** A rejected reload used to leave an abandoned seat in play for
the rest of the two-minute grace. Check that a second tab cannot evict a connected player,
and that a departed player shows Out even if they still had lives. A player who missed a
split ending used to see an empty room. Check for one explanation in the Lab, no result,
no automatic invitation back into the finished room, and no second notice on reload.
Also split while a third player has only part of the log. A fatal room error used to
hide the ending. A 2–1 vote must still give the loading player the confirmed result.
This recovery needs a relay reconnect. A P2P guest still loading at the split gets a room error.
See the two optional Live Trial walks in the coverage map.

**What did my spell do?** A blast followed by a pool used to show only the last small tick in the
Workshop. Check the whole loss on a phone, then fire again into the same cavern. In the summary,
check the indirect share against Heaviest Hand. On desktop the explanation must leave the winner
visible. A self-hit in the log must read correctly even on a shared screen.

**Cooldowns and two-line names.** Steam Engine used to stay bright after a Live cast. Check its
hourglass, the seconds left, and the gap between the second line and the corner trim in both modes.

**Runic Simulator.** Returning while three friends were still in a match put the highest name under
the sign on small phones. Check the left pair at 667×375 and 844×390 with three ghosts.

**Zephyr on a phone.** The last two shortcuts used to say “Engine” and “the”. Check that both
parts of Steam Engine and the words Eye and Storm are legible, with the full title above the
selected button. Check that Shock Fog and Storm Dart point out their Live combination in
the Workshop, and that clearing either shortcut removes the hint on the other.

**Following a turn.** Swiping a map that already fit could offer Follow again while the
camera stayed still. The phone walk checks both fit and zoom. Keep watcher controls clear
of the right edge and name the player in retreat (`a_watcher_sees_whose_retreat_it_is`).

**Watch expired under a finger.** Opening the party link after 30 seconds left too little
time for a name and a tap. Watch now lasts 90 seconds on phones and 100 on desktop.
Keep the one-second grace and the press tied to that game only.

**Live Trial results.** The party could clear its current game as soon as a player reached
the summary. This gave away the ending before the viewers saw it. Check
`a_live_clear_and_an_immediate_return_to_the_lab_wait_together` and the final delayed bundle
after reconnect. The five-second delay also applies across relay moves.
On admission, remove the Joining notice before it covers Leave and suppress round zero
and the placeholder clock. See `a_live_viewer_sees_progress_and_lives_without_a_playable_seat`.

**Watching regression watch.** A spectator Hello previously admitted an invisible viewer with a
room code. Removing the last owned lobby seat could also leave a hidden connection. Keep
`a_spectator_hello_is_refused_outside_local_rooms` and
`a_player_who_gives_up_the_seat_does_not_stay` in the protocol sweep. A watcher with no seat
must never inherit a rival's casting HUD. Check `a_watcher_has_no_spell_row_no_aim_and_no_cooldowns`
and the friends walks. The Lab banner once dropped Watch even when the panel offered it.
The walks require both entry points. The phone overlay also drew an idle joystick and the
network readout covered the watcher count. Keep the `watching_on_a_phone_*` layout tests.

- **Party lobby on a narrow phone.** After joining the next room at 667×375, the Feedback
  button extended into the right cutout. Check both sides of the table with
  `a_party_lobby_keeps_feedback_and_add_bot_inside_the_phone` and the friends-phone walk.

- **Boots under the first-cast hint.** At 667×375 the hint pushed the damage number over the hazard sign. Reserve the marker’s height below the feet, covered by `phone_damage_below_the_cast_hint_clears_the_paused_boots`.
- **Mist after a gust or a freeze.** Inferring strikes from drifting gas could light a gust or miss a fast ball and old bolts. Check the sim's render records with `a_paid_line_through_real_mist_fires_the_effect_but_its_own_pulse_does_not` and `catch_up_keeps_simultaneous_strikes_once_within_the_phone_and_desktop_budgets`.
- **Heavy mists.** A gas cell holds only one heavy mist. Check that their rates have a dot and no sum in `competing_heavy_mists_have_two_rates_without_a_sustained_sum` and `the_line_under_a_spell_names_what_goes_on_hurting`.
- **Coatings in combined damage.** A wet target takes less Burn even when another stage makes it Wet. Check `mixed_rates_apply_wet_or_oiled_before_rounding_each_hit` against both the card and the comparison.
- **Stacks in a crowded Live Trial.** Standing in a hazard left several half-second totals over one player. `type_deltas_stack_by_victim_and_sim_tick_only` checks the same sprite survives repeated ticks while the signs and total reset. Recheck a moving player through a mixed cloud.
- **First cast on a phone.** The five-type strip overlapped the casting hint at 844×390 and 667×375. Keep both rectangles clear of each other and of adjacent players. Covered by `damage_keeps_the_first_cast_hint_and_adjacent_players_clear`.
- **Charged mist on spell cards.** The card multiplied the discharge by the tick rate and showed that as continuous exposure. Check passive contact against `CHARGED_MIST` with the Wet modifier and the separate discharge against `FOG_LIGHTNING`. Covered by `a_card_names_what_goes_on_hurting`.
- **Live bots picking slot zero at equal cost.** Check that either order of equally weighted slots can win, that Tactical reaches the sole usable shot after repeated misses and that the roll stays reproducible. See `live_variety`.
- **Stranded without fuel (#33ef8500).** An empty tank left no way up. Check a jump from the ground, off a ledge, on landing and in water, on every input. A tap must not burn fuel and a held press must still fly.
- **Falls that did nothing.** Two landings in five passed without a sound, dust or damage: the fall ended exactly on the ground, or the ground formed under the body between ticks. Every fall over 70 px now hurts. `a_fall_that_ends_exactly_on_the_ground_is_a_landing_too`, `ground_that_forms_under_a_falling_body_is_a_landing`.
- **Charged mist discharging itself.** The automatic pulse used to get the same damage as another cast. Check a plume alone, then a separate bolt through it. A Wet target should take 4 and 10 respectively in that tick, plus any direct hit. Covered by `even_wet_discharges_leave_time_to_escape` and `brine_conducts_lightning_and_damages_artificer_in_pool`.
- **Hit by your own Ball (#988c09aa).** A fast caster could run into the back of their own shot. Cast forwards while running, flying and being thrown, at low power too. Shots that come back must still hurt.
- **Black flash on zoom, knockout and drop-in.** Whenever the camera's scale or the window changed, the arena was black for one rendered frame with the HUD still up. New textures could be bound to a material before they existed on the GPU (`crates/client/src/render_order.rs`). `--live-pick` now samples every rendered frame and fails on a black one, or on one that still shows the old zoom. Any new `Material2d` that reads a texture made at run time needs `render_order::after_images`.
- **Missed casts and placement.** The original sender repeated identical controls for every owned bot until the room refused live messages. The client now sends changes and periodic refreshes. Keep the test with one human and two bots on one connection and the second player on another. While reconnecting, show the respawn action as soon as the arena accepts it, hide stale seconds and send the choice before replaying the backlog. Check the original deadline on Sunken Orchard after a five-second simulated outage.
- **Selected map on short phones.** On an 800 × 360 display the two-line map title and Live Trial rules could push the spawn count below the settings area. The preview now reserves the caption and any phone warning before sizing the image. `--arenas` measures the preview against the bottom of the settings column for each biome. Keep the check with side insets and the shorter height.
- **Map status on phones.** A pending map change with six seats wrapped the top status to 66 px, five pixels above the safe area at 800 × 360. A short status now fits the top row. Keep the full explanation in its tooltip. Phone Suite L checks the pending badge before advancing to Ready.
- **Live Trial results.** The first six casts can all occur in the first second. The desktop and phone checks now inspect the entire log in time order. They accept a short match at the clock check only if the real simulation has already ended and the result is on screen. Both versions of Suite L require the SD timer.
- **Rain across a large arena.** Drops spread across the sky dirtied most rows of chunks at once. Keep the two-byte texture checks and compare six seats on Sunken Orchard in the same browser with and without the Storm.
- **Storm warnings after rejoin.** The watcher walk used to reject every callout, including a current forecast. Check the warning against the delayed world tick and require both the returning player and the watcher to agree with the host through the result.
- **Storm clock.** The first phone walk said Lava rising during acid rain. Keep `storm_clock_never_promises_lava` and check the turn banner and Live countdown together.
- **Storm in sealed arenas.** Weather painted at row zero never entered several caves. The storm now starts under the ceiling. Keep `content/tests/storm.rs` for idle matches in both modes and restoration at a meteor impact. Equal heat pulses also wiped out untouched teams at once. The last barrage now follows the highest survivor.
- **Drained Live Trial.** Gallows Bridges could finish its last lava rise and leave four idle Artificers on the same fallback ledge at full health indefinitely. The old four-player browser walk and a deterministic no-input reproduction both stayed open past 450 seconds. Keep the existing browser timeout. The no-input regression checks [lethal heat](../handoff/live-trial.md#full-tide-regression-sim-35), interrupted and restored, and play with Sudden Death off. The SIM 34 countdown and score comparison are retired.
- **Blank title on Save + Duel.** A saved book could have a valid Codex title while the duel tried to use the blank draft. The room now receives the saved copy. `save_and_duel_equips_the_validated_title_even_after_clearing_the_book_name` verifies the title and the equipped book. The desktop `--replay` walk starts with an empty book title and a custom spell name.
- **Workshop header.** On an 800 × 360 viewport with 44-pixel side insets, the new spell title field initially put Save 11 pixels into the right inset. Check both name fields, the Idle dot and Save using `--runes names --mobile --size 800x360 --safe-area 0,44,16,44`. Every button keeps a 44-pixel touch target.
- **Timed clicks in practice.** Sending a second hover and waiting multiple frames on a busy software renderer could miss the 450 ms pairing window. `--trial-casts` sends the second press and release without a redundant hover. The exact interval has a separate controlled-clock test.
- **Reaction map.** On short landscape screens the selected contact could fall below the viewport. `--element-map` checks the selected cell with hit testing and exercises the direct recipe links and keyboard navigation.
- **Map capacity.** A five-seat lobby on a four-spawn map used to start and then lose the
  room. Check that Start stays disabled on Drowned Apothecary and Gallows Bridges and that
  the error suggests an arena that fits all five. Repeat in both turn-based and live modes.
  See `a_lobby_with_more_seats_than_the_map_holds_says_so_and_cannot_start`,
  `a_match_build_failure_names_the_reason`, suites B and L, and `suite_map_capacity.json` on both layouts. Also try a three-spawn custom map with two Squad players. The lobby must explain that the match needs four spawns.
- **Desktop saves.** The early desktop preview has no disk store or backup picker. Verify the session warning appears on the first visit and before an edit. Use the browser for saved work. Confirm the browser still offers backups when its storage fails.
- **Draw calls for figures.** Switching from a letter texture to a separate number sheet and back added roughly 50 calls per frame. Check `digits_review_shared_pages_in_every_face_density_and_world` and compare `frames[][3]` in `match-1.json` from `scripts/perf-match.mjs --style live --size 800x360 --slow 4 --profile 0 --max 150` with six seats.
- **Confusable figures.** At 11 px the old 2 and 8 differed by two pixels. Keep the diagonal on 2, the open shoulder on 5, the two counters on 8 and distinct strokes in S5. Check `figures_keep_their_identity_at_every_raster_size` and the 35-spell phone layout test.
- **Numbers in a phone's heading.** The narrowest figures stretched over 20 px of the heading face made "Live Trial · 5 s behind" unreadable. Check `a_number_in_a_phones_heading_keeps_the_shape_of_the_heading`.
- **Text wider than its button on narrow phones.** Check `the_workshops_buttons_hold_their_own_text_on_every_phone`, which measures the words, signs and frames of the top row, the filters and the books on 20 sizes.
- **Phone cast figures.** A long Line at 667×375 lost the price and part of Reach above the shortcuts. Check that the plate shares the row with Power and drops only whole trailing facts in `phone_cast_line_keeps_whole_facts_beside_power`.
- **Phone respawn.** Check that the spell dock, aim row and movement ring clear the way while down. A tap through a player card or the Feedback pill must reach the arena without opening a menu or casting.
- **Resuming while down.** The first relay walk treated the next observed pick as a successful rejoin even if the original timer had elapsed. Check the simulation’s placement event against the deadline at the drop. A fast HUD change alone cannot tell a click from a fallback. Try a five-second outage on Sunken Orchard both with and without a browser network-return signal. If the guest is behind, its displayed time can exceed the remaining time on the host. An input that arrives late must not replace the automatic landing.
- **Archived delivery snapshots.** Warp or Carry on a legacy Meteor Orb could leave a flight in a state that restore correctly refused. Keep the movement flag on workshop emitters only. Try both mixed recipes with `lab1_all_modules_random_custom_spellbooks_roundtrip`.
- **Power or Force comparison.** A close backstop used to stop both shots at the same position. Recheck that the target loses more health with Power and travels farther with Force. Confirm every example is reachable from the lesson title on phone and desktop.
- **Five-rune spells.** The append tile used to push the first emitter off-screen while the arrows took up two more spaces. Check Ball → Warp → On Impact → Gas → Carry on a phone, add a sixth rune, then refund it. The first and last occupied tiles and the drop target should all be visible.
- **Shared movement previews.** The generic throw used to aim the updraft example at a dummy and strand the caster. Open the link on a fresh visit. The opening shot should land on the floor and lift the caster. Re-aim at the dummy with Straight to check a blocked landing.
- **Warp on later emissions.** A second Brush used to borrow the first Brush’s freehand gesture in the guide. Compare the preview and landing with two Brushes, then Line → On Impact → Ball + Warp and a Pulse chain. A Warp after a sensor or field expiry has no reliable marker before release. Gas can bend a Ball after it leaves the cloud. Use `a_plume_can_deflect_a_warp_ball_and_the_flying_marker_follows_it` to confirm the landing marker follows it. Recheck loose and Sticky charges separately.
- **Warp on a stream.** A Water jet used to show a blocked Warp over a rival and move the caster beside them anyway. Check the final contact against the silhouette with and without Blink. A rival who moves clear before the jet finishes should leave the new tip usable.
- **Movement spells.** A fast first ray could move its rider into the muzzle of a sibling in the same tick. Try a rising three-way Split and check that all three rays survive launch. Compare Warp targets against the actual tip of Gas, including when a trigger remains in the middle of the cloud. Exercise long grapples through a restore and knock out the caster before a delayed Warp.
- **Enhancement growth (#530de106).** Recheck the first purchase above each former plateau, including a tenth Duration, a fast one-tick Ball, broad liquid and a large brush. Compare the action’s actual footprint and cost against the stepper. Unused purchases at the edge of the arena should be free.
- **Lab traversal (#9f7d830c).** Compare the walk to the exit before and after a friend joins. Check a late join, reset and return from Practice. Only the Lab gets the faster pace. A jump may reach the Anvil by itself. Check the prompt after key release, including after overshooting.
- **Rune edits (#1273aeca).** On touch, the tooltip used to disappear when down and up fell within one frame. Check a quick tap shows the first rune’s description without adding it. Inspect a selected stack after a pause. It must survive one tap, disappear on a quick pair and refund the correct price. Try immediately after a drag, a long press and a scroll.
- **Sensor reach (#d7c79f65).** Check for an outline at the outermost moving trigger points, including a bent painted stroke and a separated spill. The stitched centre alone is insufficient.
- **Lab feedback (#30977b1c, #0eff4e29, #412f22c8).** Jump away from the last aim direction, then approach each instrument. Check facing on the way up, a single nearby label and the click hint when E is rebound.
- **Earlier reports.** Recheck grounded hover recovery (#f22d2b7d) with `solo_sandbox_hover_regenerates_after_landing_and_turn_based_does_not`, plus all seven shortcuts (#45d3ff17) with `all_slots_preview_and_deliver_their_roles`. For #af23140a and #ffa98494, measure the current Caldera and Volcano recipes with `monolith_bench`, `bench_monolith_juice` and `enhancement_flood`. Keep simulation cost separate from shake and hitstop.
- **Offline playtest maps.** The runner copied only terrain, leaving default gravity and wind in effect. Its three-map stride repeated after five of the 15 arenas for a pairing. Confirm Sunken Orchard uses 65% gravity and the mirrored schedule visits the full list before repeating.
- **Reactivating Cooldown.** A one-point Range card could show a five-point total without explaining the other four. Inspect the next Range level on Ball with two Range levels and one idle Cooldown. Verify both the reactivation charge and the refund on removal.
- **Spell price and wait.** The old calculation missed the extra cost of a second emitter and stopped growing at 16 points. Compare a 12-point Geyser with one that splits before impact. Expect 20s and 25s respectively, or four and five skipped turns. Remove the Split, add four Cooldown levels, then try a fifth. The wait stays at 1.2s and the spell stays at 28 points. A separate Idle tile explains why.
- **Opening advice.** The old numerical guides were measured with archived spellbooks. With the workshop recipes on seed 620, only 14 of 44 shots damaged the target. Recheck each numeric hint from both spawn ledges. On the Powder Mill and Skyforge Aqueducts, take the suggested step before throwing the Firebomb.
- **P2P on a slow test renderer.** Waiting for several extra frames at every pointer event delayed the answer exchange until the join timed out. The walk now waits for the results of the real clipboard actions. A brief Syncing badge mid-match must clear and the P2P badge must return. On Helix Laboratory it recovered at tick 761 after appearing at tick 630. The host and guest reached the same winner, lives and last live hash at tick 10,920 with 91 checkpoints each. Check the live trail in the final summary. A turn count of zero is expected in this mode.
- **Small map cards.** Subsampling the larger image could drop one-cell cover and narrow streams from a card. Cards now sample the original document at the displayed resolution. Compare the platform edges and spawn diamonds on the card and the selected arena. Copy Helix Laboratory and check the blue backdrop in the new slot.
- **Arena selection.** The old menu showed names only. Browse from the first page into saved maps and cancel. The room must keep its previous level and Ready state. On a phone, swipe across the pictures without picking one. Switch from Mossfall Vale to Helix Laboratory at the same resolution, then Cinder Rail, Sunken Orchard and the Lab. Check the scenery and the spawn marks in each preview.
- **New map stability.** Early Helix flasks corroded their caps and an open drain emptied the Orchard pool without a player touching it. The shipped layouts must remain still for 600 ticks. Recheck the contents after deliberate damage.
- **Phone network readout.** The long "Relay … stutters" line lay over the Live Trial clock, lives and wind at 800 × 360 and 844 × 390. It now hangs below Feedback and Pause. `a_phones_network_readout_never_covers_the_rest_of_a_live_trial_hud` lays the real HUD out for nine readouts, three trial states, both sizes and a cutout. The Live Trial walks compare the rendered boxes.
- **Live Trial clock.** The model counted down while the renderer hid the timer in the shared continuous phase. Look between Live Trial and the lives count on desktop and phone. Expect a countdown, then `SD`, or `∞` when Sudden Death is off. Ordinary Practice stays untimed. The browser now checks the actual bounds. The phone also leaves the space above Swift free for aiming during Live Trial. Pass remains available in turn-based play.
- **Live Trial cooldown labels.** A player could see a cooldown in seconds on the dock but in turns on the same spell’s inspect card. Check Ember Dart before firing, while it recharges and after recovery. Its Live Trial caption should show the reduction from 5s to 1.2s under SIM 31. The turn-based version keeps the unit in turns.
- **Feedback over editor buttons.** On a phone, tapping Test Physics could open Feedback. The floating button also overlapped Reset, Eraser, Party, Resize and the party follow action. Check each with 44 px side insets. In Wardrobe, World Canvas and Maps, open and cancel Feedback, then check that the same tool or dialog is still active.
- **Eight players in a six-seat Lab.** An early connection can finish replaying the map after a later connection. The simultaneous request test now lets all guests catch up before leaving Spellcraft together. A second test runs guests at 10, 30 and 60 Hz and checks six distinct owners, two waiting guests and matching simulation checkpoints across all eight players. Room admission rules are unchanged.
- **Premature results after a reload.** A leader could publish a predicted draw after 29 confirmed turns while a reloaded guest saw a win after 30. Hold the final input echo across Resolve. The bridge and scorecard must withhold the result. Verify the last hash, tick and winner after both a delayed confirmation and a competing concession.
- **Relay test map readiness.** A guest can be Ready before the lobby shows the map title. The native reconnect, reload and rematch tests now wait for the host to open the room and both clients to acknowledge the expected map. A missing map or mismatched title still fails the test.
- **Ready and Start in mobile Quick Duel.** The browser walk could hold a tap across enough slow frames to open the inspection tooltip, then after 350 ms and now after 500 ms. Ready then stayed unselected, or Start stayed in the lobby and the walk timed out waiting for the player's turn. Check both transitions after a previous slingshot cast. Each control gets a single tap. The first Pass tap must arm confirmation without changing aim and the second must end the turn without casting. `--mobile-input gameplay` repeats this sequence on the real game clock.
- **A double-click in the Workshop was lost on a page that draws slowly.** Two clicks count as a pair within 450 ms, but a page sees a click only when it draws, so on one CPU the Trial Lab walk timed out at `placed line`. Now two clicks up to three drawn frames apart, or both in one frame, are a pair too (`RuneTaps`). To check: `taskset -c 0` before `ui-walk.mjs --trial-casts`.
- **Freehand input in the Trial Lab walk.** Ignis now has a Brush on shortcut 2. Holding still uses only the first dot of ink. The walker reads the actual spell's paint metadata, draws a bent stroke, and checks the ink gauge and single release. Use `--trial-casts` to repeat the seven casts, rebind and workshop edits in isolation.
- **Feedback in replays.** The floating Feedback button could cover part of Cast Log at 1280×720. Check both a downloaded playable match and a historical summary. Feedback must be in the same row as Cast Log or Summary and Exit, with each target reachable.
- **Phone screen cutouts in Spellcraft.** At 800×360 with 44 px side insets and a 16 px bottom inset, Save reached into the right margin and the terrain material picker had no tappable area. The rune walk checks the material and shape controls on one line, a visible Paint Icon button and a reachable Save. Repeat with a long Codex name and the largest supported insets.
- **Practice targets.** The Brush comparison used to erase empty air and the When Near lesson landed just outside detection range. Check that each Dig emitter cuts the practice slab, a superseded Dig does not add a wall, and the trap visibly releases water after arming beside the stationary dummy.
- **Long effects in practice.** A Gravity Well without a linked trigger could freeze when the six-second preview limit arrived. Try a Gravity Well and a Volcano with two Duration purchases, then a Gas with the same investment. Fields should finish their 15 seconds, the Gas should sustain its source and all three previews should eventually go to sleep.
- **Split in a narrow desktop workshop.** At 1280×720 the shape picker wrapped behind the category tabs. The rune walk now requires the shape picker and adjustment buttons to share a row, including Clear and Paint Icon on desktop. Recheck a custom-painted first slot with the long Signet Ring caption.
- **SIM 29 split beams.** Compare four rays in a Fan and Ring. The Ring must fire one ray along the aim. Verify the ray count on both sides of a timed link. On Bounce with Split at the end of the rail uses remaining bounces, independently of Split on launch.
- **Waiting charges.** Plant Sticky with two Duration purchases and a Long Fuse. Check for an 11.5-second countdown, including after a turn change. Remove a supporting tile, move the host or reuse a departed player’s seat. A detached charge must keep its clock.
- **When Near.** Draw a bend in a tripwire. Both arms must detect players. Pour a new stream next to an old lake. Only the new spill can trip that sensor. Under pressure, the marker indicates a sampled location and its radius. It cannot outline every individual liquid or gas pixel.
- **On Expire.** Trigger a payload at natural field or cloud expiry. Replacing the oldest field at capacity must cancel that release. Check that a plain Line keeps the whole dormant branch free until a persistent field is added.
- **SIM 28 workshop admission.** Confirm that a painted book with a retired gas selector converts on import, including its last shortcut. Check ordinary room entry and a late Sandbox join against the same current fallback. Verify a snapshot made with a retired book cannot introduce it to a room.
- **SIM 28 opening casts.** Try an expensive recipe as the first cast on any shortcut. Its wait begins after casting. Confirm that a second spawn on either ledge can still cut the Foundry clapper and that a stationary Ember Dart caster stays clear of its own fire trail.
- **SIM 28 paid levels.** When a purchase would exceed all its limits the plus control shows At limit. Check that a separate Pulse budget keeps Ball Range useful after the launch speed reaches 12 px/tick. A Brush painting its existing material incurs no Create Terrain cost.
- **Steam origin.** A dry player inside dense reaction steam takes the same periodic scald as a player in Gas with Water. Standing directly in Water can apply Wet and halve the burn. Match and workshop highlights use the same fluid-channel fallback.
- **Neutral Gas** — An unmodified plume used to emit purple fuel. Check that Gas stays white through a Timed Fuse and leaves a target unharmed. An Acid plume should corrode the surface without painting liquid acid. Check Fire and Lava against a second cloud of Oil vapor.
- **Gas width and liquid reach** — Size used to saturate the nozzle in the 160×120 cavern and shorten a wide jet once it hit the cell cap. Recheck Gas with one Size purchase in practice and a very long 16-pixel Liquid jet in a large arena. Check that a thin wall next to the caster blocks the stream and Dig can cut through Stone.
- **Fixed in SIM 26 — reaction vapor at the map boundary.** A restored match could diverge after one tick because the scalar buffer border survived a swap on the uninterrupted peer. Ignore gas writes into the outer wall and clear scratch before scalar advection. Keep `reaction_at_the_gas_boundary_cannot_become_miasma_after_restore` and the all-module open sandbox restore test.
- **Rune pair header on small screens** — The centered Feedback button could cover My spell. The comparison header now places it inline. Check every lesson with the focused touch walker at 800×360.
- **Terrain editor on small screens** — The Feedback button overlapped the top edge of the 8×8 drawing surface at 800×360. Check the first and last rows against both the Feedback button and any session notice. The focused touch walk covers the diagonal stroke and checks the layout.
- **Enhancement effects** — Size on an elemental Ball must increase its material volume. Buying cooldown reduction should leave direct damage alone. Empty shortcuts use the same free Ball cooldown in live play.
- **Saved workshop books** — Reopening with saved Codices selects the first valid custom book. Verify that editing and saving one spell preserves the other six. Deliberately editing a preset still copies that preset into the last selected custom slot.
- **Upward Dig preview** — Fire Ball with Dig up through a ceiling. The returning shot should drop through its newly cut hole and bounce off the floor. On reflective terrain, each fork still spends a bounce. Check the moving flash for Line with Dig in reduced-flash mode.
- **Long spell links** — The browser used to discard valid links over 256 characters. Reopen a Ball with Dig and 30 Range purchases, then copy the shared row and compare the complete fragment.
- **Full-budget Spellcraft preview** — The practice cavern used to spend six points on placeholder bolts and reject a valid 95–100 point spell. Recheck a full-price spell in shortcut seven, an empty shortcut and a separate unfinished draft. The test `a_full_price_spell_and_a_free_ball_both_preview` covers the boundary.
- **Gas streams, sim 25** — Check Zephyr 1 after retreat and Zephyr 7 on a floor impact. The fuse must ignite the drifting cloud and the triggered stream must emerge from a partly blocked floor cell. Fire into close cover and check that the jet follows the wall. Brine conducts back to the caster, especially dangerous while Wet. Watch the flame front in both Practice and a match.
- **Wave 5 relay / UI / tooling fixes** — RQA-1 (`btn.join.confirm` double-submit and duplicate `WS /ws?room=...` socket guard in `lobby.rs` and `play.rs`), RQA-2 (keep `artificers.seat.v1` alive across transient `SessionEvent::Reconnecting` and `Failure::GaveUp` during reload rejoin; clear only on definitive refusal/terminal failure or explicit leave), mobile Anvil toolbar gap so `btn.anvil.clear` no longer collides with centered `btn.feedback.open` at `844×390`/`800×360`, and F2 `pickHighGround()` roof/ceiling & hover-reach filtering in `strategy-kit.mjs`. Re-verify with a live two-tab relay join, transient mid-reload disconnect, `ui-walk.mjs --runes --mobile`, and `example-aggressive` strategy run.
- **PR #19–#30 wave** — Volcanic Monolith hitstop/pool/chain perf (PR #19), gas & fluid runes to 58 total (PR #20), feedback asset/pill/modal & hammer rework plus auto-deploy (PR #21/#22/#26/#28), `match serve` daemon + parallel bench shards + gas polish (PR #23/#24), DeepSeek QA tooling polish S-1/S-2/S-3/S-4/V-1/V-2 (PR #25), gas clouds in match observe + bot gas awareness (PR #27), solo sandbox hover recovery + F8 modifier/modal guards + Spellcraft save error tips (PR #29), and `Zephyr` 5th starter spellbook showcasing gas runes (PR #30).
- **Round 2 scoring** — Overkill Burn/Lava ticks must no longer inflate `env`/`self` damage or Heaviest Hand: a 391 Burn tick on an 81-HP target credits 81, post-KO ticks credit 0. Self-KOs and friendly-fire teammate KOs must not increment `KOs` in the stats table or Cast Log; the Post-Match Cast Log shows every cast in its scrollable panel. Check a 3v3 friendly-fire KO and a self RingOut.
- **Round 2 loadout and Anvil** — New rooms keep the Hub-equipped custom Codex instead of resetting to a seat-index preset; Save + Duel equips only its local duel lobby. Rune cards/slots and category tabs use Title Case, combos say Codex, and Save & Back disables on an invalid draft. Recheck Quick Duel after a Save + Duel preset, then a custom Codex in a new relay room.
- **Round 2 playtest harness** — Replay capture saves the full `.artreplay` download (not the truncated preview), writes `replay-info.json`, and `replay-index.mjs` flags legacy previews; duplicate seat daemons fail fast; touch feedback typing uses real touch events. Re-verify a captured `.artreplay` opens and reports Verified in the Replay Viewer.
- **Held Enter** — After accepting a name, a key repeat must leave an invited player at the prefilled form and a solo player in the Lab. The welcome walk sends a real repeated keydown across the transition on both layouts.
- **Swift selection** — At 1280×720, selecting Blink Step must change the utility without clearing the spell or opening the Anvil. C checks the click and the layout walk checks the controls for overlap.
- **Sleeping Sluice** — A click or drag over open sky in the Lab should never cast. Walk right past the globe or choose Practice. Verify one brass dial on the lower sand, a full upper reservoir and no painted duplicate. A reset should refill the real water. Return through the left entrance and check the player can use the four stations again. A missing backdrop should still leave playable terrain.
- **Practice charge after editing** — P0B once timed out on slot 0 after a timed pointer press. Synchronize the cursor over the arena and verify a real charge while held, then require one cast by the selected character. The trace distinguishes the starter and edited casts.
- **Party entry on short phones** — At 800×360 with safe insets, Join could fall below the visible form. G opens Party from the Simulator and submits both invalid and valid joins. Keep the visibility notice ahead of Create and Join.
- **Short phone roster** — The ready warning can move the last player below the clip. At 800×360 with safe insets G scrolls the list by touch before copying a claim or editing a seat. A changed team or book during a scroll fails the walk.
- **Compact rune library** — G selects Triple Cast from the fourth short row on a phone with insets. The card metrics test checks four rows and the font sizes.
- **Narrow casting bar** — Brimstone Boulder and Brimstone Mortar used to have identical clipped labels. At 800×360 check for Boulder and Mortar and a visible cooldown. Hover the first library tile after entering Spellcraft and verify that the tooltip appears only after pointer movement.
- **A tab asleep during a kick** — Check that an expired follow banner never joins a room after removal. Rejoining a valid party uses the newest membership and a single connection.
- **Shared room boundaries** — Confirm the party keeps the original book while one player previews another. A hidden tab must keep its seat through the heartbeat grace period, then release it after 30 seconds. A kick must rotate the invitation and move both hangouts to fresh rooms. Confirm the departing player can cast only in the local Lab.
- **Shared casts on slow browsers** — Catch-up can skip old sounds and particles. Every delivered cast must still increment the shared count once on every participant. Recheck with three tabs rendering in software.
- **First visit** — Verify a guest name on a fresh page and a 16-character name on a phone. The choice survives a reload if the profile is writable. A stale seat must return to the choice. A failed replacement write cannot leave an old party sign-in behind.
- **Workshop input and respawn** — Hold the mouse button through several frames in Practice and during a real turn. Only release should cast. A fall in the Lab restores the player and removes fallen dummies. An invite should use the saved name even when the Profile badge shows a storage warning.
- **Walkable home** — Check a tap at each edge of a station on a phone with safe-area insets. The tap must open that station exactly once without casting. Verify W hovers, E activates the in-range station while only the corresponding dock button lights up, closing a panel returns to the same workshop, and room or P2P links still reach their join flow.
- **Live restore** — Recheck the open session restore tests after any new motion or stamp type. Malformed fields must fail before any arithmetic that assumes a valid range.
- **Guest previews** — A failed map used to be decoded on every poll. An announced document id could also show a local map without verified bytes. Match the wire hash before a preview or aim hint. Only completed uploads can be rejected. Check that a late upload still appears and that a new selection immediately clears the old preview. Revisit a same-named map in a second room.
- **Protected save hint** — A save from another version that cannot be opened safely needs a reload hint. Denied browser access needs the backup reminder. Check both on a clean start.
- **Phone rune card type** — On 800×360 with screen insets, the last digit of an Apex weight wrapped onto the next card. Check Abyssal Drill, Worldforge Monolith and the Fork spread descriptions. Full names and captions must fit without crossing either border.
- **Phone Anvil** — With six starters, Paint icon used to fall below the last visible row. Try the four and six starter libraries, then check all three shelves with the screen insets enabled. Paint from the bottom left pixel through the bottom right. One Undo should erase the whole stroke. Cancel must discard the draft and a saved icon should reappear on the same spell after reload.
- **Anvil ink isolation** — Save one icon using black, then import a second using the same index for blue. The first used to turn blue. Verify both colours after reload and after changing a third icon. With seven distinct inks already used by other icons, a new eighth colour must leave the draft available to export or revise.
- **Session-only edits** — A cold phone run on the Large preset had an unavailable browser store. The session-only notice appeared after Save. Reload correctly found no persisted map. With storage available the same export survived a reload. The title and editor entries now warn before guests rely on a save. Check denied storage separately from grid sizes.
- **First-turn guidance** — A fixed launch angle could work in one arena and miss completely in another. Recheck the Attack card on Gallows Bridges, both low-gravity arenas and the Foundry. Never carry an angle over to a different room map just because its title matches. The aim stays manual.
- **Foundry** — The clapper originally burst without opening the bell. Check that the chamber spills from both sides, keeps quiet before a cast, and remains reachable in the second gallery row. Recordings require a viewer with this arena installed.
- **Map view** — A 256×512 map fits into 119 pixels of width on a small phone with insets. Use zoom and Pan to reach fine details. Check the projected stroke against its on-screen target and make sure history and live simulation remain untouched by navigation.
- **Canvas size** — Check the bottom edge after changing both axes. Cropping may remove spawns. Cancel must leave the draft and running preview alone. Undo after a resize must never bind the source slot. On a phone with insets the status line should not split the spawn count from its label.
- **Map import** — A 512×287 level passed all four play rules despite invalid grid alignment. The older map reader now checks dimensions, material IDs and coordinates before switching drafts. Re-test earlier exports, the new code, and profile reload together.
- **Map gallery** — Choose a saved slot to edit, then open an arena. Save must ask for a destination when the library is full. Undo and Redo must never revive the old slot binding. Recheck the Maps and Party controls at 1280×720.
- **World Canvas refresh** — Change terrain, swap equal-sum spawn positions, try Undo, Redo and Live Physics. The validator must follow the current blueprint, and a rejected save must leave the library intact.
- **Map capacity** — Eight maps used to rotate in memory on a ninth save, then the eighth map disappeared after reload. A second import inside the same session could overwrite the previous slot. Exercise all eight tiles and cancellation on a disposable profile. Replace slot 3, reload and compare all eight maps. Escape and Cancel keep the draft. The other seven slots must stay byte-identical. Check Save after Undo or Redo across an import. Each direction must clear the previous save slot.
- **Projectile origin** — Check the first frame of a fresh volley for a speck at world origin. After a rematch or replay jump, watch for a stale colour or halo on an ID used by a different projectile.
- **Elevation and power** — Check positive lobs from both sides, then aim down. Match a mouse charge and a phone pull to the cast record. Full charge brightens to gold. The readout disappears on release, cancellation or freehand painting. Treat the lobby tip as a starting angle only.
- **Lobby preview** — Select Volta, open Spellcraft, switch to another book, then use Back. Volta should still be equipped. Check the name on Ignis slot 2 (Slag Bastion) and Geoclast slot 2 (Bastion Dome) in the editor, HUD and Cast Log. They share a recipe. Switch maps, expand and collapse rules, then check the terrain and spawn markers. A remote map that is unavailable locally should never show the last arena.
- **Spell links and drafts** — From a page with extra query flags, copy a spell with a material. Expect only the origin and recipe. Compare it against Book 2 slot 7. Tapping B must never change which recipe Use A takes. Back and Escape leave the prior book and selection intact. Paste a painted book then a plain one. The first draft’s icons must not stick to the second.
- **My spell** — Aim high in a comparison, choose the other row, then return. The target, ground, aim and power should match. For a mixed drill keep the stone slab even when the second delivery drills. Wrap Prev to see a dim Idle glyph and check the wait. Undo must restore the unsaved draft, including the material on each rune.
- **Wardrobe exit** — Escape used to save on desktop, even on a visit without changes. Check cancel and Escape with a Party active, after a layout switch and after editing a previously saved look. Only an explicit save should equip it.
- **Touch Wardrobe** — A preview visit never equips a look. On the edit screen, try the custom palette, switch outfits and verify that the tab positions do not jump. Erase the robe, press Save, and check that the draft remains open. One swipe should take one Undo. Check the same artwork after a page reload and in Trial Lab.
- **Party in Spellcraft** — At 1280 × 720 the active Party pushed Save & Back past the right edge. Keep the player list, code and Copy Invite under the book selector. Click through an example, return and save. Check Cataclysm Charge and Worldforge Monolith together for text crossing into neighbouring slots.
- **Anvil items** — Painting a spell icon used to end at the Anvil door. Test a seven-icon book through Export, import to another slot, save, full reload, and bot duel. The lead glyph, earned gold and wait must remain visible. Plain codes keep working. Check the original user's unpainted swatches stay out of the painted code.
- **Editor to arena** — Make a custom book in slot 2, keep the bomb-first crystal pair and launch Save + Duel. The local player should already have the exact book, the bot still has its own, and the start button should wait for Ready. Reopen Spellcraft inside the lobby and check that no nested duel shortcut appears.
- **A loud miss** — v30 counted 164 blasts after an Ember Dart in The Powder Mill and still showed Cold Feet. Check a damage-free chain of three or more against the final log. A real damage or self-damage highlight still wins.
- **Practice art** — The old focus tip pointed down during an upward cast and a canister looked like a bolt. Recheck the visible tip on a high arc, or compare two orders of the fuse under Reduced Flash. Changing outfits should never change the dummy’s health or cause another cast.
- **Practice aim** — a screen-space sign error sent upward taps down. Check a tap near the roof, another below the caster and the default lob. Both orders of Light the fuse should leave lava. Use one while viewing a preset, then undo and confirm the previous custom draft survives.
- **Fork discoverability** — four fan cards were mixed into the modifier list and two required scrolling. Check the Fork tab after scrolling to the bottom of All, then scroll Mod and verify the recipe is unchanged.
- **Guest library** — Check an Anvil drawing and an unnamed custom spellbook across a real reload. Reopen the same book from two tabs. Each edit must remain available even when the active slots are full. A denied or malformed read must never lead to an empty overwrite. Keep the Settings warning and backup buttons readable at 800 × 360. A double tap on Replace must miss the final confirmation. The profile browser check measures both hitboxes and checks the settings path. The pixel font lacked the arrow between Settings and Profile. Keep the slash legible.
- **R1, older tab safety** — A newer format or a partial read with a different writer stamp requires raw download and Reload to update. Clean reads across versions must still open, merge and save with all items intact. Recovery is still available for same-build corruption.
- **Recovery** — A player was stranded after a damaged browser save. Verify original download, cancellation, confirmation hitbox spacing and a changed record from another tab. No recovery controls should appear on a denied read. Unknown templates should surface on the affected Anvil slot before painting.
- **Six-seat phone roster** — three humans appeared as “Art…” in the two-column lobby. Keep each seat number alongside the name and check that the matching roster row is identifiable during a shared turn. Verify team switches still change the team button immediately.
- **W1-1** — changing a hex colour once recoloured every previously painted custom pixel. Paint two separate colours, then check them after save and export. At seven colours, typing an eighth changes nothing until a swatch is explicitly chosen. Undo must restore the old swatch.
- **Map size changes** — verify a custom file smaller than the title board, then Medium's partial bottom row and Large. The arena image, actors and lighting must align. A replay restart must clear old embers and damage numbers. Check the first frame after a same-tick correction for ghost terrain.
- **Replay timing and scorecard** — in the first Powder Mill viewer trial the post-match count was 80 blasts and the replay count was 152 after an early concession. Recheck a surrender during a chain and a rejected cast. A zero-tick final pump must publish a turn hash settled during the concession. Ensure the viewer clock advances on open, pauses for export, and resumes cleanly on exit. Check that the Party pill stays out of the arena on small screens.
- **Delayed blasts** — Ignis S3 can land under the caster. Check that the wick remains readable through the glow, shrinks through the wait, disappears at detonation and survives a mid-flight restore. Its payload should fit in the touch caption.
- **Companion paths** — on v27 the HUD drew only the lead even when the simulator supplied companion paths. Watch on touch with a short lob next to a long bolt. The shorter paths must not turn into a cluster of dots at the caster's feet.
- **Idle prefix** — in a one-shot recipe with an unpaired trigger before the shot, the dock used the trigger description. The dock must describe the active shot and keep its cooldown.
- **Shipped card coverage** — the SIM 19 desktop browser report counted 48 cards visible but unactivated. The small scripted catalog overlaps only six of the 54 real rune IDs. Watch every card and restore the starter recipe after each tap, especially at scroll boundaries. When checking old replays, retain the archived SIM 18 fixture across golden re-recordings.
- **SIM 19** — saving a trigger-only rail once pointed to a different error than the editor displayed. Both crawlers now exercise the shared visible error resolver. Watch long spell names, idle ingredients and glyph stamps at 800×360.
- **Frozen previews** — compare the Geoclast sand fan with early sand deposition, the Vial stream with its aim ray and the Ignis delayed fuse with the landing point. A trajectory does not predict future terrain.
- **Wardrobe (Q5-5)** — the four original outfits replace the checker blocks. The grid and the renderer share the 39/96 composite threshold. Watch the robe directly below the hat, a fully transparent swatch and a nearly transparent swatch. Only zero alpha erases. Verify a sparse outfit recovers at exactly 39, both removal and replacement work after undo, and a remote room sees the correct crest mask without receiving an epitaph. Visiting the compact preview without editing must leave storage and lobby state alone.
- **QA5 regression checks** — Q5-1 follow the new relay admin after a host concession and confirm owned bots resume (1dd9e82, 9434a56). Q5-2 check environment, self and lava attribution against the replay (222b924). Q5-3 scroll the full All list and fire into the live cavern. Q5-4 click a suggested spawn and verify clearance, mirror safety and surface snap. Q5-5 check an edited preset in a match as well as the live preview.
- **SIM 18 presentation** — verify that an idle trigger before Runic Painter preserves drawing, a trailing Cryo leaves Spark Bolt unchanged and a forked bomb keeps its own colour. For simultaneous flasks the renderer uses the live body's material binding. Recheck the oil and water colours together.
- **SIM 18 recheck** — drag Bouncy past the last delivery and verify Idle with a playable preview. Move Twin Fork across Spark Bolt in a two-delivery spell and verify the volley changes from two shots to three.
- **Spellcraft, v22** — tapping Bouncy after Spark Bolt invalidated the spell. Watch the automatic insertion point, especially after a trigger. Explicit drag order remains literal.

| Item | Fixed in | Re-verify by |
| :--- | :--- | :--- |
| QA3 R1–R8 (move_to fall damage, event order, retreat snap, blast radius, sky expiry, fall coords, `artificers-cli host --help`) | P4 | Verified by QA4 (Neon CLI); re-check in a visual browser seat |
| No real clipboard; P2P host could not paste the answer | CLIP a54e7a8 | Browser QA runs `--p2p` with two isolated browser contexts |
| Page reload lost the relay seat | CLIP a54e7a8 | Visual seat reloads mid-match on the live deploy (passed scripted on deploy #4) |
| Mana / overcast confusion | M1 0725baf | QA5 first-timer: does cooldown-only casting read clearly? |
| Players could not tell which wizard was theirs | U1 47dd7c7 | QA5 first-timer (the original reporter's situation) |
| Q4-1 turn-1 heavy alpha strike (heavy wands start on cd 1); Q4-5 Napalm Brush self-burn (Gunpowder fan, nozzle 22 px) | Q4F 9f16044 | QA5 Mechanic/Chaos Auditor, flat ground and ledges |
| Q4-2 blink_step coords, Q4-3 airburst preview, Q4-4 cooldown wording, Q4-6 decided match ends at once, Q4-7 chain-blast grouping, Q4-8 falling powder lifting wizards | Q4F 9f16044 | QA5 CLI and visual seats |
| **P0 black world / invisible sprites on Adreno 650 WebGL2** (Firefox + Chrome on Android): Bevy 0.20.1's shared sprite quad uses compressed `Unorm16x2` UVs that unpack to 0 on that GPU | P0 fix (`sprite_fix.rs`: uncompressed sprite quad; `Mesh2d` world blit default) | The client lead owns an automated Adreno 650 capture of the normal scene and `?probe=sprites` (four crisp quadrants per square). Regression test `sprite_fix::tests::sprite_quads_get_float32x2_uvs`. **Re-check on every Bevy upgrade.** |

## §2 Known open

- **Arena damage in the match summary.** A Live Trial where nobody casts lists the tide's lava as self-damage and can
  award "Own Worst Enemy" (same walk). Planned for the SIM 36 batch.
- **`intscale` in the address is ignored** unless `fx` is also given, because the saved setting overwrites it.
- **Desktop held controls at a low frame rate.** The native client sends at most once per frame, so a slow frame rate
  stretches the 50 ms refresh. The browser client has a timer between frames.
- **New run-time textures.** Any new `Material2d` that reads a texture made while the game runs needs
  `render_order::after_images`, or the one-frame black arena can return. `--live-pick` checks for it.
- **Live Trial gaps (2026-12-20, [live-trial.md](../handoff/live-trial.md))**:
  - P2P host input delay is not built.
  - The Live Trial builder owns Android emulation with LTE/3G. The client lead owns automated device tick and frame measurements.

- **RQA-3 (relay QA follow-up)** — Tracked from relay QA Wave 5 alongside RQA-1 and RQA-2 (fixed on `fix/relay-rqa-anvil-kit-docs`). Verify end-to-end against live relay once deployed.
- **Gas cloud longevity (F3)** — Playtest observation that gas clouds persist longer than expected in some matches; tune after live post-Zephyr rounds.
- **`bot:tactical` `vial`/`zephyr` pass-stalling (F4)** — Tactical bot sometimes stalls by passing with `Vial` or `Zephyr` ready spellbooks instead of firing gas/fluid setups.
- **`match new` map gravity/wind (F5)** — CLI `match new` does not consistently reflect per-map gravity/wind settings when initializing matches.
- **Relay `statics.rs` RSS** — Static asset serving memory footprint tracked for backend perf follow-up.

- **Party kick retires shared Lab/Practice hangouts (Round 2)** — Kicking a member rotates the
  party code and intentionally retires both hangout slots (`PartyCore::kick` clears `lab` and
  `practice`); open sessions admit players by room code, so remaining members reallocate fresh
  rooms and the Practice dummy state resets. The Round 2 report recommends keeping local Practice
  state across rotation; doing that safely needs server-side hangout rebinding plus evicting the
  kicked member from the old room (party/relay security design decision), not a client-only
  follow change. Until that decision, expect a fresh Practice room after a kick.

- **Feedback after a network failure** — A timeout may mean the store accepted a note but
  the reply never arrived. The form makes no automatic retry. Choosing Try again may create
  a second report. Check storage and avoid blindly resending real reports.

- <a id="lab-parallax"></a>**Lab movement and parallax** — A player reported odd background
  clipping while moving in the Lab. Recheck on the `da46aa8` release. In the workshop footage,
  follow the walk from the portal to the anvil at 12–14 s on desktop or 9–11 s on the phone.
  Repeat in both directions and watch the skyline against the window arches and outer edges.
  In `crates/client/src/hub.rs`, `present` translates a 512 × 288 sky by up to five whole
  cells while the window frame stays fixed. Check the crop and rounding separately. The cause
  is unconfirmed. This report concerns movement in the Lab only.
- **Guest saves** — The browser profile survives reloads. Denied or failed storage falls back to a session with a notice. When the IndexedDB revision entry itself is missing or ill-typed, the raw recovery controls can be unavailable.
- **Reload catch-up is slow**: 17.8 s after a mid-match reload on the live deploy (wasm download + replay).
- **P2P on phones**: a backgrounded phone guest is out after 10 s; a backgrounded phone *host* ends the room
  (Fable mobile ruling §2: P2P cannot reconnect). Compact layout will warn on "Host P2P".
- **Firefox/Safari** P2P and client untested; **relay/P2P rematch** missing; `?room=` deep link only partial.
- **Bots think in slices** (was: Tactical planning froze the page for 0.4 to 3.7 s). Watch for a hitch at the start of a bot's
  turn, a bot that stands still for more than about six seconds, and a client that plans a bot it does not own: a plan may
  depend on the speed of the computer, so only the seat's owner may make it.
  On an emulated phone at a quarter of the speed the first four seconds of a match have frames of up to 0.44 s with a thinking
  bot, and up to 0.29 s without.
- **QA5 follow-ups** from the [original report](qa-report-5.md) include small floating debris acting as footing, roster suffix truncation on phones and the touch keyboard Done button. Keep checking the sudden-death banner and the intro timer after 222b924. Verify status-tick totals and remote conceding during damage over time.
- **Party relay at the per-address cap (Party-1-Hardening, Fable review 2026-12-14):** an address at its cap on one
  Machine (96 sockets or 16 parties per IPv4 address) gets `429` before the sibling-Machine replay check, even when
  its party lives on the other Machine; the slot is released on return, nothing leaks. A revive that ends in a
  replay also costs one unit of the 15-per-minute create budget. Accepted; revisit only if real users hit the cap.
- **Party-2 duplicate tabs (Fable review, 2026-12-14):** when two tabs share one party session and both pump slower
  than once per 3 s (both hidden, throttled timers), neither is judged "rapid", so they swap the slot indefinitely
  (~10 dials/min combined, under the relay's 60/min per address) until the 5-minute hidden disconnect ends it.
  `ReplacedByAnotherTab` is a heuristic: three drops within 3 s of a welcome end the session without retry, also on a
  very bad network. If a duplicated tab follows an invite link, its `Leave` removes the member the original tab still
  uses, and the original tab drops out of the old party with `BadToken`. All rare; watch, no fix planned.

## December playtest triage, SIM 33

The 36 older reports combine several observations apiece. Each row tracks one topic, so
the same receipt can appear in more than one row. A resolved topic does not close the
unrelated parts of a report. Keep the raw messages and the seen list private.

### Resolved or superseded

| Topic | Decision | Receipts |
| --- | --- | --- |
| Budget and runes | Apex promotion, first-turn locks, bare price numbers and internal card IDs referred to the retired workshop. Seven equal shortcuts now share 100 points. Paid steps and Idle explanations have compiler and browser tests. | #0d232420 #12730e9c #31e70821 #39cf95b4 #99842496 #fbef5a06 #0e41558e #d04a5cc7 #458f602e #0582c60b #3fded7dc #10afe607 |
| Book selection and invalid drafts | Restoring the equipped Codex, displaying the correct destination and rejecting invalid saves have dedicated tests. A concurrent host edit is a separate case below. | #12730e9c #60e8054f #c607a610 #99842496 #97c1152e #3a668c56 #0e41558e #d04a5cc7 #458f602e #33130582 #0582c60b |
| Damage and history | Scoring now stops at remaining health and excludes self and teammate knockouts. The full scrollable cast history and material-name deduplication have regression tests. | #0d232420 #12730e9c #60e8054f #c607a610 #964e3164 #e072931f #39cf95b4 #0e41558e #458f602e #6f051c93 |
| Map capacity | Starter previews show spawn counts. In the five-seat walk the host must see a compatible alternative before launching. The protocol follow-up remains in the backlog. | #a0587cf9 #e59e462f #712d7ee3 #e63bc54f #10afe607 |
| Feedback text entry | The old phone driver missed text input. The 844×390 Chromium touch walk passed typing, cancel, failure, retry and receipt using a local fixture. Android keyboard coverage remains with the Live Trial builder. | #8331e9ba #6c3a9a91 #99842496 #a8130908 |
| Lab and practice | The Lab now identifies nearby stations. The practice cavern has a real dummy and damage feedback. A party kick retiring its old Practice room is intentional. See the party rotation entry below. | #6c3a9a91 #31e70821 #964e3164 #458f602e #10afe607 |

Rerun `workshop_matrix`, `workshop_spells_open_ready_on_every_key_and_recover_after_casting`,
`new_room_equips_the_players_codex_and_leaves_bots_and_peers_alone`,
`overkill_and_post_ko_damage_credit_only_remaining_hp`, `self_and_teammate_kos_are_not_credited`,
`cast_log_knockouts_count_only_opponents` and `post_match_cast_log_shows_every_entry_including_early_highlights`.
The [coverage map](coverage-map.md) has the five-seat lobby walk and the shared recipe checks.
Use `node scripts/ui-walk.mjs --feedback --mobile --size 844x390` with a local build
for the form. That walk uses synthetic input and a local endpoint.

### Follow-ups

These are reports to test or design choices to review. Follow the
[measurement rules](coverage-map.md#measurement-owners) before treating an observation
as a result. No balance or naming changes follow automatically from this list.

| Owner | Next check | Receipts |
| --- | --- | --- |
| Client lead | Check team identifiers and the winner summary in 3v3 and three pairs. Rotate seats and verify allies and winners are identifiable without colour. | #0d232420 #8331e9ba #12730e9c #60e8054f #6c3a9a91 #31e70821 #964e3164 #e072931f #39cf95b4 #99842496 #97c1152e #a8130908 #6f051c93 #ec407c94 #21dbb3e7 #ba34354a |
| Client lead | Check for stale status and danger icons after elimination, overlapping stains, self-hit callouts, spectator hover and usable screen area. Compare an active player and spectator with six seats. Respawn picking is a separate state. | #8331e9ba #c607a610 #6c3a9a91 #31e70821 #964e3164 #39cf95b4 #99842496 #97c1152e #3a668c56 #a8130908 #ec407c94 #712d7ee3 #e63bc54f #3fded7dc #10afe607 |
| Client lead | Exercise first-visit hints, joining, movement and aim, Pass spacing, practice paint, the Anvil toolbar and results controls at 844×390 and 800×360. Include the short roster and full cast log. | #0d232420 #8331e9ba #6c3a9a91 #31e70821 #99842496 #a8130908 #712d7ee3 #10afe607 |
| Client lead | Run a host and two followers through replacement rooms, rematch, rejoin after start, sit-out, stale presence and map sync. Check the room, host, book and Ready state after each transition. | #0d232420 #8331e9ba #12730e9c #60e8054f #e072931f #39cf95b4 #f4a4ed25 #97c1152e #a0587cf9 #dbc98acc #3a668c56 #a82ded9b #8ad63eac #219e102e #ce147c9b #e59e462f #6f051c93 #ec407c94 #712d7ee3 #0582c60b #e63bc54f #3fded7dc #10afe607 |
| Live Trial builder and client lead | Compare a relay host reload during a duel with a guest reload. Check duplicate-tab detection, absence, catch-up and forfeit notices. Passing guest tests leave the host case open. | #dbc98acc #a82ded9b #fbef5a06 #8ad63eac |
| Client lead | Script invalid and successful map saves and reloads, wardrobe swatches and tools, editing during a party, and a lobby map change. Check feedback, validation bounds, selected documents, presence and epitaph visibility. | #c607a610 #39cf95b4 #219e102e #0e41558e #d04a5cc7 #ce147c9b #e59e462f |
| Client lead | Exercise replay speed, highlights and exit, history, health, Swift details, copying a build and scorecard wording. Check retained books and a forfeit ending. | #dbc98acc #a82ded9b #8ad63eac #219e102e #0e41558e |
| Project lead | Compare duel capacity, party entry, difficulty, default selection, team setup, turn order, elevations and opening tips across two, four and six players. Changes to match rules require a design decision. | #12730e9c #60e8054f #31e70821 #964e3164 #e072931f #39cf95b4 #99842496 #a0587cf9 #fbef5a06 #dbc98acc #3a668c56 #a82ded9b #219e102e #6f051c93 #ec407c94 #21dbb3e7 #ba34354a #10afe607 |
| Project lead | Record hazard ticks while aiming and at respawn, different retreat and turn timers, gravity cues, timeouts and the first lava tick on seeded maps. Pacing suggestions conflict. Keep the current timing until review. | #0d232420 #8331e9ba #60e8054f #c607a610 #6c3a9a91 #99842496 #97c1152e #a0587cf9 #fbef5a06 #dbc98acc #3a668c56 #a82ded9b #d04a5cc7 #6f051c93 #ec407c94 #21dbb3e7 #ba34354a #0582c60b #e63bc54f #3fded7dc #8ad63eac #964e3164 |

### Workshop review, SIM 34

The Workshop items from #0d232420 #c607a610 #31e70821 #e072931f #f4a4ed25 #219e102e #0e41558e #458f602e #33130582 #ec407c94 #21dbb3e7 #ba34354a and #3fded7dc have regression coverage in [the coverage map](coverage-map.md). The separate questions about hazard timing, team setup and spawn order remain in the table above. The world continues to run during actions.

Two independent reads of the display text and file handling found two release risks. The advisor rechecked and cleared both in `0676301c`.

* **R1.** A previously permitted invisible name could hide a stored spellbook. The old readers now repair the title, keep the pixels and recipe, and flag the rewrite once. The game keeps a repaired book in its active slot.
* **R2.** Maximum roster tests cover six books, each with 148 material-bearing entries, seven full labels, full names and the largest configuration encodings. Welcome takes 7,408 bytes, LobbyState 7,381, Start 6,946 and OpenStart 6,951. The limit stays at 8,192 bytes with at least 128 bytes of test margin. Ordinary input frames stay at 4,096.
* **S1, S2 and S5.** Shared validation rejects invisible-only names, direction overrides and empty wire book names. Visible joined characters remain usable in spell names. Party handles have extra restrictions.
* **S3.** The old replay reader handles both kinds of seat join under the allocation budget. The turn viewer explains that it cannot play a recording with live bundles.
* **S4.** A late snapshot join and a new client reconnecting with a saved seat both recover titles through room metadata. The title bytes stay outside the simulation hash.

## §3 Accepted by design (do not report)

- **Big burst KOs, runaway chain reactions, seat-1 win skew** in soaks: rule 12 (wildly OP party balance). Report
  only if a match becomes unreadable or unfun (e.g. a player loses before acting at all: see Q4-1).
- Local and P2P matches do not survive a page reload or a lost WebGL context; only relay matches rejoin.
- World Canvas and Wardrobe open on phones only after an explicit choice. Check that Back and cancelling Maps preserve unsaved work and leave no active paint stroke.
- **Party duplicate-tab guard (`ReplacedByAnotherTab`) is a heuristic:** three non-draining drops in a row within 3 s of `Welcome` end the party session without retry (a very bad network can trip it and require a manual rejoin).

## §4 Out of scope for current QA

- Accounts, cloud sync and the Community Gallery (not built yet; Prof-2 and Gallery get their own critical
  security reviews).
- AI moderation (deferred backlog).
- Music (model pick pending).
