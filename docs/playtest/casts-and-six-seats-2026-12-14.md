# Play notes after the rune redesign

Four follow-up recordings use real Chromium input on SIM 19. The multiplayer trials are local matches with three human-controlled seats driven by the test script, two Easy bots and one Tactical bot. The phone layouts use touch emulation. For follow-up automated hardware runs, see the [client lead’s measurement scope](coverage-map.md#measurement-owners).

## What worked

- **Acid Catacombs, 1280×720.** Around 28 seconds the Tactical bot lands a blast under the left player. At 33 seconds the fire is still spilling down as control passes to the other side. At 38 seconds a player puts up a tall ice pillar beside the hole. Each person inherited something the previous player did. This is the strongest reason to keep the scale of terrain changes.
- **Skyforge Aqueducts, 844×390.** A lance punches through the middle at 14 seconds. At 35 seconds the next builder makes a dome near the right bridge. All six seats cast during the first six turns. The banner identified the next human, but the lobby reduced three names to the same four characters.
- **The Powder Mill, 800×360.** A Fire trail lights a suspended powder deposit. Replaying the seconds before the chain at a lower speed makes the source legible. An early build reported 80 blasts after a concession while the recording contained 152. A room correction had changed the simulated turn without replacing its display totals. A separate trial after the fix agreed at 156 on both views. These are explosions during that turn, including environmental reactions.
- **Glassworks, 800×360.** Three generated recordings load a compact 256×160 arena, the 768×432 preset and 1024×576 in sequence. All three reached the end with matching hashes. The earlier two-row controls covered players' feet. The one-row dock leaves the compact arena visible. An archived SIM 18 file shows its results and spellbooks with no playback controls.

## Calls

Keep the long fuses, falling hazards, catastrophic self-hits and strong defenses. Give viewers a short lead-in to a highlight and leave the right side of the arena visible until they open the cast log. Keep an unambiguous seat number on both the compact lobby and the health roster. Future party trials should include real remote teams, different device classes and scripted seat rotation.

The cast and terrain guides are predictions of the opening flight. The fuse indicator follows live ticks. A player moving into a falling wall after launch can invalidate a prediction. Source-by-source explosion attribution still needs event IDs if casts can overlap in real-time play.
