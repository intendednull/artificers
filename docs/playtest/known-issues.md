# Known issues: suppression and regression-watch ledger

Living document (AGENTS rule 13). QA briefings point playtesters here so known items are not
re-reported, and so recently fixed items are re-verified by a *different* seat or archetype than the
one that found them. (The "firewalled naive first-timer" archetype is deliberately **not** given this
file.) Judge everything under AGENTS rule 12. Owner: PM; QA units and fix units update it.
State as of main `5c21a63` (2026-12-12).

## §1 Recently fixed: re-verify with a rotated seat
- **Delayed blasts** — Ignis S3 can land under the caster. Check that the wick remains readable through the glow, shrinks through the wait, disappears at detonation and survives a mid-flight restore. Its payload should fit in the touch caption.
- **Companion paths** — on v27 the HUD drew only the lead even when the simulator supplied companion paths. Watch on touch with a short lob next to a long bolt. The shorter paths must not turn into a cluster of dots at the caster's feet.
- **Idle prefix** — in a one-shot recipe with an unpaired trigger before the shot, the dock used the trigger description. The dock must describe the active shot and keep its cooldown.
- **Shipped card coverage** — the SIM 19 desktop browser report counted 48 cards visible but unactivated. The small scripted catalog overlaps only six of the 54 real rune IDs. Watch every card and restore the starter recipe after each tap, especially at scroll boundaries. When checking old replays, retain the archived SIM 18 fixture across golden re-recordings.
- **SIM 19** — saving a trigger-only rail once pointed to a different error than the editor displayed. Both crawlers now exercise the shared visible error resolver. Watch long spell names, idle ingredients and glyph stamps at 800×360.
- **Frozen previews** — compare the Geoclast sand fan with early sand deposition, the Vial stream with its aim ray and the Ignis delayed fuse with the landing point. A trajectory does not predict future terrain.
- **Wardrobe** — saved sparse robes can still fall back to stock art when they fail the network core coverage rule. Nonzero alpha becomes opaque in the RGB room format. Check other players’ artwork after reconnect.
- **SIM 18 presentation** — verify that an idle trigger before Runic Painter preserves drawing, a trailing Cryo leaves Spark Bolt unchanged and a forked bomb keeps its own colour. For simultaneous flasks the renderer uses the live body's material binding. Recheck the oil and water colours together.
- **SIM 18 recheck** — drag Bouncy past the last delivery and verify Idle with a playable preview. Move Twin Fork across Spark Bolt in a two-delivery spell and verify the volley changes from two shots to three.
- **Spellcraft, v22** — tapping Bouncy after Spark Bolt invalidated the spell. Watch the automatic insertion point, especially after a trigger. Explicit drag order remains literal.

| Item | Fixed in | Re-verify by |
| :--- | :--- | :--- |
| QA3 R1–R8 (move_to fall damage, event order, retreat snap, blast radius, sky expiry, fall coords, `sp host --help`) | P4 | Verified by QA4 (Neon CLI); re-check in a visual browser seat |
| No real clipboard; P2P host could not paste the answer | CLIP a54e7a8 | A human or visual-seat P2P host on a second browser |
| Page reload lost the relay seat | CLIP a54e7a8 | Visual seat reloads mid-match on the live deploy (passed scripted on deploy #4) |
| Mana / overcast confusion | M1 0725baf | QA5 first-timer: does cooldown-only casting read clearly? |
| Players could not tell which wizard was theirs | U1 47dd7c7 | QA5 first-timer (the original reporter's situation) |
| Q4-1 turn-1 heavy alpha strike (heavy wands start on cd 1); Q4-5 Napalm Brush self-burn (Gunpowder fan, nozzle 22 px) | Q4F 9f16044 | QA5 Mechanic/Chaos Auditor, flat ground and ledges |
| Q4-2 blink_step coords, Q4-3 airburst preview, Q4-4 cooldown wording, Q4-6 decided match ends at once, Q4-7 chain-blast grouping, Q4-8 falling powder lifting wizards | Q4F 9f16044 | QA5 CLI and visual seats |
| **P0 black world / invisible sprites on Adreno 650 WebGL2** (Firefox + Chrome on Android): Bevy 0.20.1's shared sprite quad uses compressed `Unorm16x2` UVs that unpack to 0 on that GPU | P0 fix (`sprite_fix.rs`: uncompressed sprite quad; `Mesh2d` world blit default) | Operator's phone on plain runebreak.fly.dev and `?probe=sprites` (four crisp quadrants per square). Regression test `sprite_fix::tests::sprite_quads_get_float32x2_uvs`. **Re-check on every Bevy upgrade.** |

## §2 Known open

- **Player creations live in memory only** (`MemStorage`): custom spellbooks, skins, maps and settings are lost on
  reload. Fixed by Prof-1 (after the Artificer refactor).
- **Reload catch-up is slow**: 17.8 s after a mid-match reload on the live deploy (wasm download + replay).
- **P2P on phones**: a backgrounded phone guest is out after 10 s; a backgrounded phone *host* ends the room
  (Fable mobile ruling §2: P2P cannot reconnect). Compact layout will warn on "Host P2P".
- **Firefox/Safari** P2P and client untested; **relay/P2P rematch** missing; `?room=` deep link only partial.
- **Tactical bot planning is synchronous** in a frame (wasm hitch risk).
- **QA5 P1 findings (2026-12-12, `docs/playtest/qa-report-5.md`):** Q5-1 a host that forfeits or leaves mid-match in
  a 4-player relay room with bots freezes the bots into 1 s no-op turns (bot AI doesn't migrate to the new room
  admin) and drops the departing host to the title after ~10 s with no post-match modal or toast; Q5-2 confirms the
  post-match stats gap below (alchemical, self and Lava Tide damage read 0); Q5-3 desktop Spellforge clips row 5 of
  the `All` module cards past y = 720 and the testbox was a static mock (v22 confirmed, watch real preview and reset via ui_view::testbox); Q5-4
  World Canvas spawn pedestals have a 1 CSS px vertical sweet spot (needs surface snap + headroom ghost); Q5-5
  Wardrobe presets render as 4×3 checkerboards and saved Wardrobe edits don't reach live matches (the
  missing live preview part is fixed by `canvas.wardrobe.preview`, Suite E + G; presets and in-match skins
  remain open). P2s Q5-6…Q5-11
  in the report (floating 1×1 debris holding a wizard mid-air, no Sudden Death HUD banner, mobile roster clips
  "(You)", unlimited timer flashing crimson `1s` during intro/resolve).
- **QA-Driver findings (2026-12-12), for QA5 to confirm:** at 844×390 the roster label `Morgana (You)` truncates to
  `Morgana (...`, clipping "(You)"; post-match `list.post.stats` showed `dealt 0, env 0, self 12` for both players
  although both took Burning/Corroding damage (status-tick damage accounting?); `#brimstroke-kb-done` closes only
  on a DOM `click`, so a raw touch sequence doesn't close it (the seat uses a tap gesture); `hud.timer.turn` reads
  the 1 s intro countdown during `turn_intro` before showing the action timer.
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
- World Canvas and Pixel Wardrobe are desktop-only on phones (Play-First editor gate), by the mobile spec.
- **Party duplicate-tab guard (`ReplacedByAnotherTab`) is a heuristic:** three non-draining drops in a row within 3 s of `Welcome` end the party session without retry (a very bad network can trip it and require a manual rejoin).

## §4 Out of scope for current QA

- Accounts, cloud sync and the Community Gallery (not built yet; Prof-2 and Gallery get their own critical
  security reviews).
- AI moderation (deferred backlog).
- Music (model pick pending).
