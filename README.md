# Artificers

Artificers is a free, turn-based game of spellcraft and falling sand. Duel a friend, set oil
on fire, or tunnel through the floor to escape your own chain reaction.

Choose a display name or keep the guest name, then enter the Artificer Lab. Pick **Quick Duel**
to face a bot, or open the **Runic Simulator** to practice, create a room or join friends.
At the **Runic Anvil**, combine runes into a book of seven spells.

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

- **Soundtrack:** Generated with **[ACE Music](https://acemusic.ai)** (`ACE-Music-V1-Flash`) and
  bundled in `web/music/`. See [`web/music/CREDITS.md`](web/music/CREDITS.md) for per-track
  provenance, prompts, and ACE Music v1 Flash Community License output terms.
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

### Third-party assets

- [Jacquard 12 and Pixelify Sans](content/fonts/README.md) and the embedded Fira Mono
  subset use the SIL Open Font License 1.1.
- `web/music/`: Streamed `.m4a` soundtrack tracks generated with **[ACE Music](https://acemusic.ai)**
  (`ACE-Music-V1-Flash`). These bundled audio tracks are subject to the ACE Music v1 Flash
  Community License output terms (not the MIT / Apache-2.0 code license above); see
  [`web/music/CREDITS.md`](web/music/CREDITS.md) for full details.
- Cargo dependencies keep their own licenses. See the [third-party notices](THIRD_PARTY_NOTICES.md)
  for the full dependency and asset inventory.
