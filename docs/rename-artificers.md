# Artificers rename inventory

Planning only. No name, domain, infrastructure or storage changes in this pass.

- **Title and logo** — Check the title treatment in `crates/client/src/ui_view/view.rs`, browser title and loading screen in `web/index.html`, both favicon files, and the native window title in `crates/client/src/camera.rs`.
- **App name and domain** — Coordinate the public URL, Fly app and app-scoped deployment access. Review `deploy/fly.toml`, `deploy/deploy.sh`, relay defaults, invite links, release scripts and smoke targets together. Check that old party, room and `#spell=` links still reach the right screen. New spell links derive their host from the active page.
- **Saved data and integrations** — Inventory browser keys for seats, parties, audio, keybinds, touch controls and profiles. The guest library uses IndexedDB database `artificer-workshop`, store `kv`, keys `profile.v1` and `profile.rev`. Moving origins changes access to local storage. Offer a backup on the old origin and retain the existing file extension reader. Keep JS bridge names, clipboard formats and browser test selectors coordinated.
- **Documentation** — Review README, AGENTS, specs, help, release notes, credits and historical names in handoffs. Distinguish the game title from the in-world player role.
- **Packaging** — Review `flake.nix`, workspace and crate manifests, release workflow, native archive and executable names. Prefer keeping existing neutral crate names such as `client`, `sim` and `relay`.
