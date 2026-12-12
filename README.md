# Brimstroke

A free, turn-based 2D browser PvP party sandbox: a reactive falling-sand world, move/aim/cast
turns with a short live retreat window, and wizards with modular wands. Look and sound: occult noir.

*Brimstroke* is a provisional title; crate and folder names (`spellpaint`) stay title-neutral.

## Building

The toolchain comes from the Nix flake:

```sh
nix develop            # full toolchain (client, web)
nix develop .#headless # sim, harness, relay only
cargo nextest run -p sim
```

Design and architecture live in `docs/` (start with `docs/tech-architecture.md` and
`docs/creative-design.md`).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or <http://www.apache.org/licenses/LICENSE-2.0>)
- MIT license ([LICENSE-MIT](LICENSE-MIT) or <http://opensource.org/licenses/MIT>)

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in
the work by you, as defined in the Apache-2.0 license, shall be dual licensed as above, without any
additional terms or conditions.

### Third-party assets

- `content/fonts/`: Jacquard 12 and Pixelify Sans, both under the SIL Open Font License 1.1
  (license texts beside the fonts; see `content/fonts/README.md`). The OFL, not the license
  above, covers these font files.
- Audio is synthesised procedurally at runtime; the repository bundles no recorded or generated
  music or sound files.
- Cargo dependencies keep their own licenses (all permissive: MIT, Apache-2.0, BSD, Zlib, ISC,
  Unicode-3.0, BSL-1.0, and similar).
