# UI suites (tech §10.2)

One suite definition, two interpreters: the headless walker (`artificers-cli ui walk`, `ui::walk`) and the
browser walker (`scripts/ui-walk.mjs`, D2), which runs the same files in headless Chromium against
the trunk build and acts through **real pointer and keyboard events** at each node's `bounds`.

```sh
nix develop .#headless --command cargo run -q -p harness --bin artificers-cli -- ui walk            # all suite_*.json
nix develop .#headless --command cargo run -q -p harness --bin artificers-cli -- ui walk tests/ui/suite_c_spellforge.json
nix develop .#headless --command cargo run -q -p harness --bin artificers-cli -- ui crawl --seed 7 --steps 3000
nix develop .#headless --command cargo nextest run -p ui                                 # suites + crawler as tests
```

### Browser walker

```sh
nix develop --command bash -c 'trunk build && node scripts/ui-walk.mjs --shots tests/out/ui'
node scripts/ui-walk.mjs --size 1920x1080 tests/ui/suite_c_spellforge.json   # inside nix develop
node scripts/ui-walk.mjs --runes
node scripts/ui-walk.mjs --runes --mobile --size 800x360
```

**Before every client release, run them all with one command** (inside `nix develop`, after
`trunk build --release --cargo-profile web`):

```sh
node scripts/full-suites.mjs --out DIR                                      # a quiet 16-core machine: 4 parts at a time
node scripts/full-suites.mjs --out DIR --jobs 1 --cores 8-11 --load 12      # a shared machine: one part after another
node scripts/full-suites.mjs --out DIR --part party phone craft rest        # on one of two machines, and
node scripts/full-suites.mjs --out DIR --part editors match party-phone friends friends-phone shared-lab shared-lab-phone     # on the other; --list names the parts
```

It runs the desktop and phone suites in independent parts, and the scripted ones once more with a
party connected (`ui-walk.mjs --in-party`), whose controls take more room. It passes only when
every suite and extra check reported a pass, with no layout finding and no console error. A suite
that didn't run or was cut off is a failure and is named. A new `suite_*.json` joins by itself.
A suite for phones belongs in `tests/ui/mobile/`, or in `tests/ui/mobile/real/` when it needs the real game:
only those run on a phone's screen. `scripts/test-full-suites.mjs` finds one in the wrong place.
Each page draws with four threads (`--threads`): with one, checks in real time run too slowly to
mean anything. On one 16-core machine it takes about 23 minutes, on two about 15. A failure needs its
reason before a rerun.

The desktop Spellcraft suite and mobile walk include a pass through the shipped library.
Use `--runes` to run only that pass. Each card must scroll into view, accept a real click
or tap, put the right rune in a selected slot, expose the matching material when applicable,
keep practice enabled and leave the original spell intact on removal. The coverage summary
counts actual input activations separately from visibility. A focused run reports just the
screens it visited. Use the full run for overall UI-2 coverage.

It reads `window.__artificers_ui` (`snapshot()`, `view()`, `act(action)`, `check(expect)`,
`options(id)`, `coverage()`, `cmd(…)`), clicks node centres, opens dropdowns and clicks the option
row, types into focused inputs key by key, drags cards onto rail slots, maps canvas coordinates
through the canvas's `bounds` (`paint` is Shift+click, `drag_path` a held-button stroke), and asks
the client's own `ui::walk::check` for every `expect`. It takes the model clock
(`cmd({manual_clock: true})`) so `tick` and `wait` advance simulated time exactly as headless;
`reload` swaps in a fresh model over the same in-memory storage (a real page reload needs
`localStorage`, integration). It reports pass/fail per suite, UI-2 coverage from real input, UI-8
layout findings (outside the viewport, overlapping actionable nodes) and UI-10 console errors, and
with `--shots DIR` saves one screenshot per distinct screen / modal / tab / error state.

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
| `{"do": "ask", "id": "card.craft.rune.…"}` | One tap or click on a card of the library: explains it and offers Add. A `click` on a card is the pair that adds it. |
| `{"do": "type", "id": …, "text": …}` | Replaces the input's text. |
| `{"do": "select", "id": …, "option": …}` | Selects and sliders; the option must exist and be enabled. Slider options are numbers as text. |
| `{"do": "key", "key": …}` | DOM `KeyboardEvent.code` (`Escape`, `Enter`, `KeyQ`, `Digit1`, `Space`, `Comma`, `BracketRight`); modifiers as `Ctrl+KeyZ`, `Shift+KeyR`. |
| `{"do": "capture", "input": …}` | Injects a canonical keybind input (`key:KeyV`, `key:ShiftLeft`, `key:Escape`, `mouse:0`–`mouse:4`) while Settings → Controls is capturing. |
| `{"do": "unbind", "id": …}` | Clears a `btn.controls.bind.<action>.<0\|1>` slot (browser: right-click on the slot). |
| `{"do": "drag", "from": …, "to": …}` | Card or slot onto a slot (Spellforge rail). |
| `{"do": "canvas", "id": …, "op": "click_at" \| "tap_at" \| "paint", "x": …, "y": …}` | Coordinate input in the canvas's own pixel space. `tap_at` is a one-finger touch tap in the browser and a click headless. |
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
found; `setup.relay_down` fails relay creation. P2P codes are `arp1-invite-<n>` and
`arp1-answer-<n>`, `arp1-answer-ice` fails ICE. The scripted sim runs intro 1 s → action (bots
cast after 0.5 s) → retreat 3 s → chaos 2 s → resolve 1 s.

## Coverage (UI-2)

`artificers-cli ui walk` prints the share of registered ids seen and of actionable nodes activated across
the suites. The denominator is the `ui::ids` registry; open families (module cards, utilities)
count the members content produced. Exemptions live in `ui::walk::EXEMPT`, each with a reason.
