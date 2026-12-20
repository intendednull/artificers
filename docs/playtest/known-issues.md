# Known issues: suppression and regression-watch ledger

Living document (AGENTS rule 13). QA briefings point playtesters here so known items are not
re-reported, and so recently fixed items are re-verified by a *different* seat or archetype than the
one that found them. (The "firewalled naive first-timer" archetype is deliberately **not** given this
file.) Judge everything under AGENTS rule 12. Owner: PM; QA units and fix units update it.
QA5 baseline from 2026-12-12. Refreshed 2026-12-20 (`SIM_VERSION = 29`, `PROTO_VERSION = 6`, 34 workshop cards, 5 starter books incl. `Zephyr`).

## §1 Recently fixed: re-verify with a rotated seat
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
| No real clipboard; P2P host could not paste the answer | CLIP a54e7a8 | A human or visual-seat P2P host on a second browser |
| Page reload lost the relay seat | CLIP a54e7a8 | Visual seat reloads mid-match on the live deploy (passed scripted on deploy #4) |
| Mana / overcast confusion | M1 0725baf | QA5 first-timer: does cooldown-only casting read clearly? |
| Players could not tell which wizard was theirs | U1 47dd7c7 | QA5 first-timer (the original reporter's situation) |
| Q4-1 turn-1 heavy alpha strike (heavy wands start on cd 1); Q4-5 Napalm Brush self-burn (Gunpowder fan, nozzle 22 px) | Q4F 9f16044 | QA5 Mechanic/Chaos Auditor, flat ground and ledges |
| Q4-2 blink_step coords, Q4-3 airburst preview, Q4-4 cooldown wording, Q4-6 decided match ends at once, Q4-7 chain-blast grouping, Q4-8 falling powder lifting wizards | Q4F 9f16044 | QA5 CLI and visual seats |
| **P0 black world / invisible sprites on Adreno 650 WebGL2** (Firefox + Chrome on Android): Bevy 0.20.1's shared sprite quad uses compressed `Unorm16x2` UVs that unpack to 0 on that GPU | P0 fix (`sprite_fix.rs`: uncompressed sprite quad; `Mesh2d` world blit default) | Operator's phone on plain artificers.fly.dev and `?probe=sprites` (four crisp quadrants per square). Regression test `sprite_fix::tests::sprite_quads_get_float32x2_uvs`. **Re-check on every Bevy upgrade.** |

## §2 Known open

- **Live Trial gaps (2026-12-20, [live-trial.md](../handoff/live-trial.md))**:
  - The post-match cast log stamps every Live cast 0:00, because it groups by turn.
  - Pick-anywhere respawn waits on operator approval of `Act::Respawn`.
  - P2P host input delay is not built.
  - Phone tick cost is unmeasured on a real device.
- **Flake watch: `hub_session::tests::six_seats_full_guests_wait_for_vacancies_and_survive_reset_and_admin_exit`**
  failed once in a parallel `cargo nextest run -p client` on 2026-12-20 under load. It passed 6 of 6 alone and in
  the earlier full run. No Lab code changed. Re-run before treating a failure as a regression.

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
- **Tactical bot planning is synchronous** in a frame (wasm hitch risk).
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
