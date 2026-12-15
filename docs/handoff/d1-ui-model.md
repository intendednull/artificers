# Handoff: D1 UI model + headless walker (merged e1ba6d9, 2026-12-10)

Author: D1 implementer (Opus), transcribed by the PM from its final report.

## What exists
- **`ui::model::UiModel`**: every UA Part III screen and modal (title, create/join, P2P host/join, lobby
  room, spellforge, world canvas, wardrobe, HUD with all 5 phases + sandbox bar, pause, settings,
  confirm forfeit/discard, share/import, post-match). `update()` is pure; `view()` emits only registered
  ids. A rejected action records the `err.*`/`badge.*` it surfaced (`last_rejection`, for UI-3).
- **Editors** minimal but functional: Spellforge validates via `sim::validate_spellbook` and uses
  `sim::wand_cooldown`; level painter has tools, stamps, mirror, undo, live physics + reset, the CD §4.2
  validator; wardrobe has layers, presets, core-fill check. Strokes leave as `UiEffect::Painted`.
- **`ui::shell::HeadlessShell`** over `RoomService` / `Storage` / `SimService` traits with stubs:
  `LoopbackRooms` (scripted relay + P2P error paths), `MemStorage`, `ScriptedSim` (scripted turn machine).
- **`ui::walk`**: typed suite format (`tests/ui/README.md`), interpreter, UI-2 coverage report, seeded
  crawler checking panics, UI-3, UI-4 (title reachable within 6 actions), UI-5. Lives in `ui` (not
  harness) so the wasm bridge's `coverage()` can reuse it. CLI: `artificers-cli ui walk`, `artificers-cli ui crawl --seed N --steps N`.
- **Results:** suites A–F pass headless; coverage visible 321/321, activated 225/225, 28 exempt (asserted
  by a test). Crawler seeds 1–3 × 3000 steps: 0 violations. Mutation-checked.
- While a modal is open, the snapshot carries only the modal's nodes (+ toasts). Select options are
  exposed via `UiModel::options()`, not the snapshot.

## Exemptions (28, reasons in `walk::EXEMPT`)
toast.lobby.host_left, badge.lobby.peer_dropped (need transport events); hud.wizard.N.stain/danger
(need A2 facts); palette.canvas.mat.17–27 (stub has 16 materials); btn.lobby.kick.0 (can't kick self);
err.lobby.invalid_spellbook (lobby only offers valid books); err.forge.trigger_depth_exceeded
(**unreachable**: 5 modules can't hold a 3rd trigger; Fable to drop the id or confirm MAX_TRIGGERS).

## Open
1. Swap `Catalog::stub` for B1's compiled content (presets, arenas, skins).
2. Replace `ScriptedSim` with the real sim via `sim::view`; `LoopbackRooms` with F1 RoomCore / F2 Session.
3. No blob-upload effect: `SetLevel` sends only a hash.
4. `UiNode` has no `options` field: the browser crawler can't discover select options (bridge or node).
5. No ids for key rebinding (settings Controls tab), wardrobe eyedropper / erase tool.
6. Neon: fold 10 D1-added ids into UA (btn.share.copy, readout.share.code, toast.share.copied,
   btn.share.close, input.import.code, btn.import.confirm, btn.import.cancel, btn.discard.confirm,
   btn.discard.cancel, err.forge.bad_order). Stub overcast/cooldown numbers are placeholders.
7. Interim byte formats (postcard + RLE docs, `<prefix>.<hex>` share codes): swap to B2's codecs.
