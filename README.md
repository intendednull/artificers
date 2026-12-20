# Artificers

[Play Artificers](https://artificers.fly.dev/) in a browser. It’s a free, turn-based game of spellcraft and falling sand. Duel a friend, set oil
on fire, or tunnel through the floor to escape your own chain reaction.

Choose a display name or keep the guest name, then enter the Artificer Lab.
Follow the tree’s glowing sap to the **Runic Simulator** for **Quick Duel** or Practice.
You can also create a room or join friends.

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
Use the + and − controls on an enhancement to spend or refund points. See the
[Spellcraft guide](docs/emitter-spellcraft.md) for more combinations.
Your custom icons appear on the casting bar, where an hourglass counts turns until a spell is ready.

Guest saves belong to this site on this device. Use **Lab options → Profile** to download a backup.
A fresh browser starts with the built-in books and maps. Party members can share a Lab or enter
Practice independently.

## Share feedback

Open **Lab options**, **Pause** or the match summary and choose **Feedback**.
On a keyboard, press **F8** to write a note while editing or playing. You
can also [use the private form](https://artificers.fly.dev/feedback/index.html).
No player account is required. You choose whether to include the screen,
layout and build. [How feedback is filed, stored and read](docs/handoff/feedback.md).

## Run locally

Use the repository's Nix flake to serve the browser client.

```sh
nix develop --command trunk serve
```

To run the simulation tests without a graphical client, use the headless shell.

```sh
nix develop .#headless --command cargo nextest run -p sim
```

See the [game design](docs/creative-design.md), [technical architecture](docs/tech-architecture.md)
and [native release guide](docs/handoff/native-spec.md).

## Credits & Audio

- The Lab, engraved controls and Spellcraft bench use original pixel art drawn in Rust.
  The source modules record the authors and the dual license.
- The dry Sleeping Sluice backdrop was created with OpenAI Image Generation using the
  original Lab as reference. The game draws the moving actors, water and sand.
- A co-developer composed five original pieces for Artificers. The Lab plays
  *Moonlit Tower*, the editors play *Spellcraft Workshop*, and rooms play
  *Match Lobby Tension*. *Ancient Ruin Triumph* plays once on victory,
  and *Hollow Brass Dusk* plays once on a loss or draw.
- Other web tracks use [ACE Music](https://acemusic.ai) (`ACE-Music-V1-Flash`).
  See the [soundtrack credits](web/music/CREDITS.md) for track origins and terms.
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
- The co-developer who composed the five Ogg Opus tracks authorized their use in
  Artificers and distribution with the game and its public repository.
- The remaining `.m4a` tracks were generated with **[ACE Music](https://acemusic.ai)**
  (`ACE-Music-V1-Flash`). These bundled audio tracks are subject to the ACE Music v1 Flash
  Community License output terms (not the MIT / Apache-2.0 code license above); see
  [`web/music/CREDITS.md`](web/music/CREDITS.md) for full details.
- Cargo dependencies keep their own licenses. See the [third-party notices](THIRD_PARTY_NOTICES.md)
  for the full dependency and asset inventory.
