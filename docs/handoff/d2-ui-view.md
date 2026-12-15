# Handoff: D2 `bevy_ui` view, occult-noir theme, browser bridge + walker (branch `d2-ui-view`)

Author: D2 implementer (Opus).

## Shape (tech §10.1)

```
real pointer / keys ──► ui_view::input (hit-test own rects) ──► UiAction ──┐
window.__artificers_ui.act/cmd ──────────────────────────────────────────┤
                                                                         ▼
                         ui_view::core::Core { HeadlessShell (stub services), coverage, bounds }
                                                                         │ snapshot()
       ui_view::view (generic by Role) + ui_view::layout (region table) ◄┘  → bevy_ui tree
```

- **`crates/client/src/ui_view/`** behind `UiViewPlugin` (one line in `main.rs`; not added for
  `headless`/`bench` runs).
  - `core.rs`: the `ui` crate's `HeadlessShell` with its stubs (`LoopbackRooms`, `MemStorage`,
    `ScriptedSim`) behind a process-wide mutex, so the JS bridge can call it synchronously. Holds
    the walker-visible facts: node `bounds` (viewport CSS px), option rects (dropdown rows,
    slider segments), canvas sizes, coverage (UI-2, counted from real input), the model clock
    switch, and the UI sound cue queue.
  - `layout.rs`: per-screen regions (percent of a 1280×720 design root) and ordered id rules
    (`btn.title.` → `rail` …), from the UA Part III "Visual Layout" lines. Data only; a test walks
    every state reachable in three clicks and fails if any node falls through to `misc`.
    Sibling order is registry (UA) order, then numeric-aware id order.
  - `view.rs`: one renderer by `Role` (button, toggle, tab, slot/card, swatch, tool, text input,
    select + dropdown, segmented slider, canvas, meter, readout/badge/HUD, error, toast,
    list/panel). Rebuilds the tree only when the structure changes (screen, modals, node set,
    enabled/selected/error, focus, open dropdown); labels, values and meter fills update in place,
    so HUD timers don't respawn the tree. Under a modal the last modal-free screen is drawn
    dimmed and inert behind a scrim.
  - `input.rs`: hit-tests the rects measured after layout (topmost layer wins: world < screen <
    modal < dropdown). Click on press+release over the same node; card/slot → slot drag is
    `Drag`; canvas press → `ClickAt`, Shift+click → `Paint`, held stroke → `DragPath`, all in the
    canvas's own pixels. Text inputs focus on click and edit key by key (`Type` with the full
    text); Enter/Escape go to the model; Tab blurs. Unfocused keys go to the model as DOM codes
    (`KeyQ`, `Digit1`, `Ctrl+KeyZ`, `Shift+KeyR`). Writes C2's `input::InputGate` in `PreUpdate`:
    outside `screen.match_hud`, or with a modal open, the world gets nothing; in a match the
    pointer passes through only over `canvas.hud.world`.
  - `canvas.rs`: images for the World Canvas blueprint (materials by `materials.ron` mid tone,
    16-px drafting grid, brass pedestals), the wardrobe layer grid and a testbox backdrop; redrawn
    only when the document changes.
  - `theme.rs`: `theme.ron` tokens via `content::load_presentation`, the two OFL fonts embedded
    with `include_bytes!`. Neon's type guardrails are encoded: Jacquard 12 only at 24/36/48 px
    (snapped), Pixelify Sans at 16 px, 12 px caption floor. Scale: `UiScale` = window / 1280×720
    in quarter steps (1.0 at 1280×720, 1.5 at 1920×1080).
- **Audio (G2):** the view writes `AudioCue(Cue::Ui(..))` (`ui_click` on an activating click,
  `ui_hover` on hover change, `ui_page` on a screen change, `ui_error` on a rejected action),
  `Cue::Menu` when entering a non-match screen, and keeps `AudioSettings` equal to the model's
  settings.

## Bridge: `window.__artificers_ui` (tech §5.6, installed by wasm-bindgen `inline_js`)

| Call | Returns |
| :--- | :--- |
| `snapshot()` | `UiSnapshot` JSON with `bounds` filled (viewport px) |
| `view()` | `{frame, synced, settled, manual_clock, open_select, focus, canvas_sizes, clipboard}` |
| `act(action)` | applies a serde `UiAction` (`{"Click":"btn.title.settings"}`); for debugging and pointer-less agents |
| `check(expect)` | the suite `Expect` through `ui::walk::check` → `{ok}` / `{ok:false, error}` |
| `settled()` | shell settled (model + services) |
| `options(id)` | `[{label, enabled, rect}]` for a select (rows while open) or slider (segments) |
| `coverage()` | UI-2 report: counts, `unseen`, `unactivated` |
| `cmd(c)` | `{reset:{relay_down}}`, `{reload:true}`, `{manual_clock:bool}`, `{advance:ms}`, `{reset_coverage:true}` |

The global name is one constant (`ui_view::core::BRIDGE_GLOBAL`).

## Browser walker: `scripts/ui-walk.mjs`

Dependency-free CDP driver (same approach as `web-bench.mjs`). Runs `tests/ui/suite_*.json` with
real mouse/keyboard events at node rects, `check` for every `expect`, model clock for `tick`/`wait`.
Reports pass/fail, UI-2 coverage, UI-8 layout findings, UI-10 console errors; `--shots DIR`
saves one PNG per distinct screen / modal / tab / error state. See `tests/ui/README.md`.

```sh
nix develop --command bash -c 'trunk build && node scripts/ui-walk.mjs --shots tests/out/ui'
nix develop --command node scripts/ui-walk.mjs --size 1920x1080 --shots tests/out/ui
```

## Open / backlog

1. **Real services** (integration): swap the stub shell for real `RoomCore`/relay/P2P, the real
   sim (`scene::WorldSource` → `HudFacts`, `CameraRig::screen_to_cell` for `canvas.hud.world`
   clicks; today world clicks map to the default 512×288 space), `localStorage` storage and the
   clipboard (`web-sys` features: a dependency change). Then `reload` can be a real page reload
   (UI-9) and Suites B/F run against real transports.
2. **UI-7** (browser snapshot == headless snapshot for the same sequence) is not checked yet: the
   walker could replay its action log through the headless shell and diff.
3. The wardrobe's 24-colour palette is provisional in `theme.rs` (TUNE(neon)); it belongs in
   `theme.ron` or the skin format.
4. Testbox canvas shows a static cavern; the live 160×120 testbox sim is integration.
5. Right-click remove on rail slots and right-click erase on the wardrobe grid (UA §3.5/§3.7)
   have no model action yet; the view sends only left-button input.
6. Labels that are content ids (`spark_bolt`, `lamplighter`) are prettified in the view only;
   content should carry display names.
7. Phase readouts show raw model values (`turn_intro`); Neon may want display text.
8. `cargo test -p client` (view unit tests: layout placement over reachable states, bridge
   round-trip, cue routing, theme guardrails) is not in `scripts/ci.sh`'s nextest set, which
   only covers the headless crates.
