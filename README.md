# Artificers

[Play Artificers](https://artificers.fly.dev/) in a browser. It’s a free game of spellcraft and falling sand with turn-based duels and real-time Live Trials. Duel a friend, set oil
on fire, or tunnel through the floor to escape your own chain reaction.

Choose a display name or keep the guest name, then enter the Artificer Lab.
Follow the tree’s glowing sap to the **Runic Simulator** for **Quick Duel** or Practice.
You can also create a room or join friends.

Open **Map** in Match Setup to compare terrain, size and starting positions across
15 arenas and your saved maps. Tap a preview to choose it. Swipe sideways or use
**Next** to browse, or move with the arrow keys and press **Enter**. **Back**
or **Esc** leaves the current arena in place.

Try draining the pond in **Mossfall Vale**, breaking the crystal vessels in
**Helix Laboratory**, or igniting a freight car on **Cinder Rail**. For more room, jump between the branches in **Sunken Orchard**, a large, low-gravity arena.

The workshop is a quiet space. **Walk right past the World Table** to enter the
Sleeping Sluice, or choose Practice in the Simulator. Try a spell on the brass
target, disturb the sand or freeze the pool below the wheel. Reset Arena brings
back the first pour of water. Walk left through the entrance or use Return to Lab
to go home. Friends can stay behind and keep practicing.

**Lab options** lives inside the Simulator.
Pressing **Esc** also opens it.
Walk up to the **Runic Anvil** and press **E**, or tap it from across the room. Combine
runes across seven shortcuts with a shared budget of 100 points. Start with Ball, Line,
Gas, Liquid or Brush. Drag Dig onto a Ball to bore through a wall, or try it on a Line
to cut a tunnel instantly. Try Ball → On Impact → Liquid to spray water where the ball lands.
Click or tap once to inspect a rune, then again within 450 ms to add it. Use the same
gesture to remove a rune from the rail. Dragging adds or moves a rune in one step.
Use the + and − controls on an enhancement to spend or refund points.

Try [Ball + Warp → On Impact → Gas + Carry](https://artificers.fly.dev/#spell=1.ball.warp.on_impact.gas.carry).
Aim at clear ground. You’ll land where the Ball hits, then ride the updraft from the cloud.
A crossed rune warns you when a landing is blocked. In **Try combos**, select the lesson
title to jump to any of 27 comparisons, including a rocket jump and the difference between Power
and Force. See the [Spellcraft guide](docs/emitter-spellcraft.md) for more combinations.

The workshop shows both [wait times](docs/spell-cooldowns.md) while you build.
A 12-point Geyser takes 20 seconds to recharge in Live Trial and skips four of
your turns in a duel. Spend four more points on Cooldown to cut that to 15 seconds
or three turns. Once you reach 1.2 seconds, further levels are free and idle.

Try [Verdigris](https://artificers.fly.dev/#spell=2.566572646967726973.ball.on_impact.gas.element-Acid).
The Ball releases an acid cloud when it hits. Swap Acid for Water to make steam.
The [reaction map](https://artificers.fly.dev/element-map.html#Acid/Metal) shows what happens
when the same elements meet in the arena.

Every spell gets a name from its runes. Type your own above the recipe to keep it
with a shared spell or book. Clear the name to let it follow the recipe again.
Your custom icons appear on the casting bar, which shows remaining turns or live seconds.
Hover over a spell there to compare damage, reach and both wait times.
Press **Q** to aim Swift, then cast it without spending your action.
A “may hit you” warning lets you decide whether to take the risk.

Guest saves belong to this site on this device. Use **Lab options → Profile** to download a backup.
A fresh browser starts with the built-in books and maps. Party members can share a Lab or enter
Practice independently.

## Share feedback

Open **Lab options**, **Pause** or the match summary and choose **Feedback**.
On a keyboard, press **F8** to write a note while editing or playing. You
can also [use the private form](https://artificers.fly.dev/feedback/index.html).
No player account is required. You choose whether to include the screen,
layout and build. [How feedback is filed, stored and read](docs/handoff/feedback.md).

## Desktop preview

[Download an early-access build](https://github.com/intendednull/artificers/releases) for Linux,
macOS or Windows to try Spellcraft, local matches and bots. **Desktop edits last until you quit.**
For saved books, backup files and online rooms, use [the browser game](https://artificers.fly.dev/).

## Run locally

Use the repository's Nix flake to serve the browser client.

```sh
nix develop --command trunk serve
```

To run the simulation tests without a graphical client, use the headless shell.

```sh
nix develop .#headless --command cargo nextest run -p sim
```

To explore the workshop offline, generate a [guide from the game](docs/playtest/coverage-map.md#rebuild-the-spellcraft-guide).
It plays the two sides of each comparison together and shows what each rune costs on each emitter.
Open `tests/out/spellcraft/library.html` after the check passes.

```sh
nix develop --command node scripts/spellcraft-guide.mjs
```

See the [game design](docs/creative-design.md), [technical architecture](docs/tech-architecture.md)
and [native release guide](docs/handoff/native-spec.md).

## Credits & Audio

- The Lab, engraved controls, Spellcraft bench and arena skies use original pixel art drawn in Rust. The four newest arena layouts and their scenery were authored by GPT-6 under MIT OR Apache-2.0.
  The source modules record the authors and the dual license.
- The dry Sleeping Sluice backdrop was created with OpenAI Image Generation using the
  original Lab as reference. The game draws the moving actors, water and sand.
- A co-developer composed nine original pieces for Artificers. The Lab plays
  *Moonlit Tower*, the editors play *Spellcraft Workshop*, and rooms play
  *Match Lobby Tension*. Practice plays *Sandbox Practice Zone*. Battles play *Whispering Lake Canopy*, which changes with your turn and health.
  *Crucible of the Ancients* does the same on Volcanic Forge, and *Bell Tower Foundry* on
  The Belltower Foundry.
  *Ancient Ruin Triumph* plays once on victory,
  and *Hollow Brass Dusk* plays once on a loss or draw.
- Other web tracks use [ACE Music](https://acemusic.ai) (`ACE-Music-V1-Flash`).
  See the [soundtrack credits](web/music/CREDITS.md) for track origins and terms, and the
  [music guide](docs/music-guide.md) to add music or give a map its own.
- **Sound effects:** Combat, alchemy, and UI sound effects (as well as offline fallback audio) are
  synthesised procedurally at runtime via WebAudio.

## License

The source code in this repository is licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any
additional terms or conditions.

### Asset credits

- [Jacquard 12 and Pixelify Sans](content/fonts/README.md) and the embedded Fira Mono
  subset use the SIL Open Font License 1.1.
- The co-developer who composed the original Ogg Opus tracks authorized their use in
  Artificers and distribution with the game and its public repository.
- The remaining `.m4a` tracks were generated with **[ACE Music](https://acemusic.ai)**
  (`ACE-Music-V1-Flash`). These bundled audio tracks are subject to the ACE Music v1 Flash
  Community License output terms (not the MIT / Apache-2.0 code license above); see
  [`web/music/CREDITS.md`](web/music/CREDITS.md) for full details.
- Cargo dependencies keep their own licenses. See the [third-party notices](THIRD_PARTY_NOTICES.md)
  for the full dependency and asset inventory.
