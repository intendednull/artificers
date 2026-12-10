# UI suites (tech §10.2)

One suite definition, two interpreters: the headless walker (`sp ui walk`, `ui::walk`) runs
these files today; the browser runner (`tests/ui/runner.mjs`, track D3) will read the same files
and act through real pointer and keyboard events.

```sh
nix develop .#headless --command cargo run -q -p harness --bin sp -- ui walk            # all suite_*.json
nix develop .#headless --command cargo run -q -p harness --bin sp -- ui walk tests/ui/suite_c_spellforge.json
nix develop .#headless --command cargo run -q -p harness --bin sp -- ui crawl --seed 7 --steps 3000
nix develop .#headless --command cargo nextest run -p ui                                 # suites + crawler as tests
```

| File | UA §3.10 | Headless now | Browser |
| :--- | :--- | :--- | :--- |
| `suite_a_title_settings.json` | A | yes | D3 |
| `suite_b_lobby.json` | B | yes, against the scripted relay/P2P stubs | D3, against a local relay |
| `suite_c_spellforge.json` | C | yes | D3 |
| `suite_d_world_canvas.json` | D | yes | D3 |
| `suite_e_wardrobe.json` | E | yes | D3 |
| `suite_f_match_hud.json` | F | yes, against the scripted sim | D3, real sim, saves the replay |

## Format

```json
{
  "name": "Suite X — …",
  "description": "…",
  "setup": {"relay_down": false},
  "steps": [ … ]
}
```

Each step has exactly one of `do`, `wait`, `expect`, or only a `note`. Any step may carry a
`"note"`. Every QA id is checked against `ui::ids` when the file loads, so a typo fails at once.

### `do`

| Step | Meaning |
| :--- | :--- |
| `{"do": "click", "id": …}` | The node must be visible and enabled. |
| `{"do": "hover", "id": …}` | The node must be visible. |
| `{"do": "type", "id": …, "text": …}` | Replaces the input's text. |
| `{"do": "select", "id": …, "option": …}` | Selects and sliders; the option must exist and be enabled. Slider options are numbers as text. |
| `{"do": "key", "key": …}` | DOM `KeyboardEvent.code` (`Escape`, `Enter`, `KeyQ`, `Digit1`, `Space`, `Comma`, `BracketRight`); modifiers as `Ctrl+KeyZ`, `Shift+KeyR`. |
| `{"do": "drag", "from": …, "to": …}` | Card or slot onto a slot (Spellforge rail). |
| `{"do": "canvas", "id": …, "op": "click_at" \| "paint", "x": …, "y": …}` | Coordinate input in the canvas's own pixel space. |
| `{"do": "canvas", "id": …, "op": "drag_path", "path": [[x, y], …]}` | A stroke. |
| `{"do": "tick", "ms": …}` | Lets simulated time pass (headless: 16 ms frames; browser: real time). |
| `{"do": "reload"}` | Fresh model over the same storage (UI-9). |

### `wait`

`{"wait": {"settled": true, "until": {…expect…}, "timeout_ms": 5000}}` — waits by condition,
never by sleep, until the snapshot is `settled` (and the services idle) and/or the `until`
expectation holds. A timeout fails the step with the reason.

### `expect`

All given fields must hold:

| Field | Check |
| :--- | :--- |
| `screen` | `active_screen` |
| `modals` | the exact modal stack, bottom to top |
| `node` | visible; refined by `enabled`, `selected`, `value`, `value_contains`, `label_contains`, `has_error`, `error_text_contains` |
| `nodes` | all visible (and match `enabled`, if given) |
| `absent` | none of these visible |
| `option` | `{"id", "label", "enabled"}` of a select |
| `no_leaks` | UI-6: no modal, room, match, running physics, pending request or stale error |
| `clipboard_contains`, `stored` | what the shell's clipboard and storage received |

## Headless stubs the suites rely on

`ui::shell` documents them. Scripted relay: rooms create as `ABC234` (relay), `P2PH05` (P2P host)
or `LOCAL`; joining `234567` succeeds, `FFFFFF` is full, `PPPPPP` in progress, anything else not
found; `setup.relay_down` fails relay creation. P2P codes are `bsp1-invite-<n>` and
`bsp1-answer-<n>`, `bsp1-answer-ice` fails ICE. The scripted sim runs intro 1 s → action (bots
cast after 0.5 s) → retreat 3 s → chaos 2 s → resolve 1 s.

## Coverage (UI-2)

`sp ui walk` prints the share of registered ids seen and of actionable nodes activated across
the suites. The denominator is the `ui::ids` registry; open families (module cards, utilities)
count the members content produced. Exemptions live in `ui::walk::EXEMPT`, each with a reason.
