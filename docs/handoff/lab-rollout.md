# Artificer Lab implementation plan

The first frame is a small workshop, with your saved Artificer standing beside the Simulator.
You can play immediately, walk over to another station, or tap a station across the room.
The room fits on a phone in landscape. A new player can type a display name or keep
the suggested guest name. Returning players with a name go straight into the Lab.

## 1. Open the doors

Build on the current game and its editors. Reuse the station coordinates and interaction
ideas from the earlier local Lab prototype. Keep the level separate from the match map
catalogue. Give it six legal spawn points, a solid floor, four animated stations and a dummy
in a sand basin. Local play starts without a network request.

| Where | What opens |
| --- | --- |
| Arcane Mirror | Wardrobe and the path to Profile |
| Runic Anvil | Spellcraft, including icon painting and comparing recipes |
| Runic Simulator | Quick Duel, Practice, Create Room, Join Room and the existing match setup |
| World Table | World Canvas, its map shelf and access to replays |

Walk with the movement keys or thumb pad. Nearby stations light their matching dock
button. On desktop that button shows the E shortcut. The scene keeps the art free
of floating labels. Stations also work as direct targets from anywhere, with at least
56 CSS pixels on each axis.
A small dock keeps one-tap Quick Duel and shortcuts available. Escape opens a keyboard
accessible list. These paths work even if the scene fails to draw. Settings, sound and
the global party remain available. The title recedes once you move.

Test the desktop and both phone layouts, safe areas, every station by all three routes,
returning from editors and matches, saved guest data, invites and independent practice
links. Verify the fallback without world rendering. Check the compressed release size
early and run the normal game, reconnect and party checks before deploying.

## 2. Share the workshop

The existing party layer and open sessions already support separate Lab, Practice and
game rooms. Reuse the compatible snapshot and seat code from the parked shared Lab work
after a separate review. The old driver was never connected to the rendered app.
Keep the ordinary match client and its replay records intact.

Join a shared Lab in the background while the local workshop remains usable. Only a
committed book and the same visible outfit data as a normal match can be equipped.
Never send an unsaved recipe, private map, backup or epitaph. A panel stays open if the
avatar takes a hit. A player who is away appears at the portal. The party remains global.
Six people can occupy bodies at once. Additional party members can watch until a seat opens.

## 3. Step into Practice and come back

Practice is inside the Simulator. Party members can enter and leave independently,
without a ready check. Editing in Practice steps your character out and brings it back
at a safe spot. Reset, dummy, material paint and cooldown controls use the existing
sandbox. A real match has its own setup, and returning from it takes the player home.

Release a hidden player's shared seat after 30 seconds. Disconnect the idle party and
shared room after five minutes. Simulation and remote activity do not reset the timer.
Restore on return without disclosing room codes to unrelated parties. Keep regular
match reconnect and forfeit rules separate.

## 4. Prove the shared version

Use three browser clients. Verify a shared terrain change, late entry from a snapshot,
matching hashes, two trips to Practice, book changes, a match launch and return,
a full room, a kick, reconnect and idle cleanup. Test empty and six-seat resets.
Measure join time, memory and frame times. Apply an independent critical review to
snapshot handling and party data before shipping. Every release has a green gate,
a recorded rollback image and desktop and mobile smoke checks against the deployed files.

The [Lab contract](hub-spec.md) sets the rules. The shared Lab and drop-in Practice
are both part of the first complete version. Browser checks now exercise a named late
arrival, a player leaving Practice while two others stay, and the return from a match.
The party walk checks the five-minute defaults and uses shorter test deadlines to
exercise both hidden and foreground idling.
