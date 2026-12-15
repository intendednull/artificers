# Uncapped players, map suggestions and keybinds: contract spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) UX and
defaults. Status: **approved by the operator, nothing built.** Two independent features share
this file: player count (§1) and keybind customization (§2).

## 0. Decisions

| Decision | By |
| :--- | :--- |
| No game-rule cap on players. Map size gives a suggested player range; everything else is guidance that never blocks Start | operator |
| The public relay has a **safety ceiling of 32 seats a room**, a relay setting and not a game rule | operator |
| Suggestion formula: one player per 288×144 cells, limited by width; S 2–4, M 4–8, L 7–14 | Fable, Neon |
| Keybinds are device-local and never sync; the binding table goes in during `SB-3` (`Keys-0`), the Settings tab follows (`Keys-1`), independent of `Prof-1` | lead |
| Contexts that are active at the same time are checked against each other for conflicts | Fable, Neon |

## 1. Uncapped players (unit `Seats-1`)

### 1.1 What cannot be unbounded

1. **The relay ceiling.** Without one, a single room is a denial-of-service tool. `RoomCore`
   takes the ceiling from its config; the relay sets 32. A P2P host uses the same value.
2. **Ids are one byte** (`SeatId`, `ArtificerId`, `TeamId`, with one reserved value), so 254 is
   absolute. They are not widened.
3. **P2P is practical to about 6–8 players.** It is a star through the host, not a mesh, so the
   limit is not bandwidth: each joiner needs a manual invite and answer code exchange, and the
   room ends if the host leaves. The lobby warns above 6; it does not refuse.

### 1.2 Changes

| Place | Today | Change |
| :--- | :--- | :--- |
| `sim` | `MAX_SEATS = 6`, `MAX_WIZARDS = 6`; `rotation: [u8; 6]`; the "removed" and "done this round" sets are 8-bit masks (`1 << (seat & 7)`) that would alias from seat 8 | vectors sized at match start and a fixed 256-bit set. No hashing containers. `SIM_VERSION` bump; drain-handoff version bump |
| `proto` | `MAX_SEATS = 6`; the whole lobby state is re-sent on every change and must fit the 4 KiB message cap, which it exceeds at roughly 16–20 seats because every seat carries its spellbook | per-seat lobby updates instead of the whole state; the full state only on join, as a blob-sized frame. `PROTO_VERSION` bump |
| `content` | a level authors 2–6 spawn pedestals | unchanged. Seats beyond the pedestals are placed by the respawn scan (`docs/handoff/lives-spec.md` §3), each farthest from those already placed |
| `relay` | no player-count logic | the ceiling; the existing per-IP limits |
| `agent` | every Artificer is an observation row of about 77 tokens, so `brief` (800) breaks near 8 | `brief` lists self, the nearest 5 and a count of the rest |
| `ui`, `client` | six player colours, lobby rows, `hud.artificer.N` | Neon: 12 hues × 4 pip shapes; a scrolling lobby with the local player pinned; a roster that collapses above 8 seats (2 on `CompactTouch`); at most 6 off-screen arrows plus a count |

### 1.3 Behaviour at high counts

- **Turn-Based:** only the active seat sends input, so traffic does not grow. Pacing does: a turn
  is about 30 s, so the wait between a player's turns is about 3.5 minutes at 8 players and 7.5
  at 16. Above 6 seats the lobby suggests shorter turns, Live Trial or Simultaneous.
- **Live Trial:** every client receives every seat's input, about 8 KB/s per client at 32 players
  before run-length savings. A slow player never stalls the room in the sequencer-timed design.
  The limit is sim load: more casters keep more of the world awake. The per-seat projectile share
  applies (`docs/handoff/live-and-wego-spec.md` §2.3).
- **Simultaneous:** no wait and no live latency at any count; many casts land in the same four
  seconds, which costs slow-motion playback on weak devices and nothing else.
- **Start:** a match needs every seat ready and every client to have validated the map. With many
  players one idle player blocks it; the admin's kick covers that.
- **Spawns and respawns:** the enemy gap relaxes 40 → 20 → 8 px only when nothing passes; solid
  and hazard rules never relax; a placement cannot fail. On an S map one flat surface holds about
  12 Artificers at 40 px.
- **Sim cost per Artificer** is small and linear (a hitbox against the cells, statuses, a check
  per explosion).

### 1.4 Suggested players

Integer arithmetic on the map's size in cells, the same for presets and custom sizes:

```
by_area  = (w × h + 20 736) / 41 472     // one player per 288×144 cells, rounded
by_width = w / 64                         // room to stand apart
max      = clamp(min(by_area, by_width), 2, 254)
min      = max(2, (max + 1) / 2)
```

| Map | Size | Suits |
| :--- | :--- | :--- |
| S | 512×288 | 2–4 |
| M | 768×432 | 4–8 |
| L | 1024×576 | 7–14 |
| a tall, narrow custom map, 256×576 | | 2–4 (limited by width) |

The function lives in `content` beside the level type and is shown in the lobby and the map
browser. **Guidance, never blocking** (`badge.lobby.guidance`, Neon):

| Condition | Message is about |
| :--- | :--- |
| `seats > max` | a crowded map |
| P2P and `seats > 6` | the P2P code exchange and host dependence |
| `CompactTouch` and `seats >= 10` | comfort on a phone |
| Turn-Based and `seats >= 7` | the wait between turns |
| P2P and Simultaneous | the host-trust caveat (`live-and-wego-spec.md` §3.4) |

### 1.5 Unit

**`Seats-1`**: the sim sets and vectors, per-seat lobby updates, the relay ceiling, `brief`
trimming, a headless soak at 8, 16 and 32 seats. About 1–1.5 weeks (rough). After `Lives-1`
(it shares the placement scan), before Map Sizes; the formula and badge belong to the first Map
Sizes unit. Neon's lobby and HUD work is a UI unit beside it.

## 2. Keybind customization

No `SIM_VERSION` or `PROTO_VERSION` change: `TickInput` is untouched. Touch controls are not
rebindable.

### 2.1 Storage

`localStorage` key `artificers.keys.v1`, JSON, at most 8 KiB. Device-local: never in a profile, a
bundle or cloud save.

```json
{ "v": 1, "binds": { "match.slot.6": ["key:Digit6", "key:KeyE"], "match.swift": ["key:KeyQ", null] } }
```

- **Only overrides are stored.** An action missing from the file uses its default, so new actions
  and changed defaults reach existing players.
- An input is a string: `key:<code>` with the W3C physical key code (`KeyQ`, `Digit1`, `Space`),
  `mouse:<0..4>`, and later `pad:<button>` and `axis:<name><+|->`. Gamepad needs no schema
  change.
- Two slots per action; `null` is unbound.
- **Loading never fails.** A wrong `v` or unparsable text: ignore the file. An unknown action:
  drop the entry. An unknown or reserved input: that slot uses its default. A conflict: keep the
  first in registry order, unbind the other, show a notice.

### 2.2 Input layer

- `ui` (Bevy-free) owns the registry: each action has a stable id, a context and default inputs.
  The model holds the active table and handles `UiAction::Rebind { action, slot }`,
  `UiAction::CaptureInput(input)`, `UiAction::Unbind { action, slot }`, `UiAction::ResetBinds`.
- `client` only translates Bevy `KeyCode` and `MouseButton` to an input string, looks it up, and
  produces the same `LocalInput` and `UiAction`s as today.
- **Contexts:** Match, Camera & UI, Editors. **Conflicts are checked between contexts that can be
  active together:** Match with Camera & UI, and Editors with Camera & UI. Match and Editors never
  conflict. Binding a key that is in use swaps it away from the other action and shows
  `err.controls.conflict`.
- **Reserved, never bindable:** `Escape` (pause; cancel while capturing); `Ctrl`, `Alt`, `Meta`
  and anything combined with them; `F1`–`F12`. `Shift` alone is bindable. Single keys and mouse
  buttons only; no chords.
- While a text field has focus, bindings are suspended. `Tab` is bindable; the client stops the
  browser from moving focus.

### 2.3 Defaults

| Action | Default |
| :--- | :--- |
| Move left / right | `A` / `D`, `←` / `→` |
| Hover | `W`, `Space` |
| Down | `S`, `↓` |
| Standard spells 1–5 | `1`–`5` |
| Ultimates | `6` or `E`, `7` or `R` |
| Swift | `Q` |
| Cast, and drop on respawn | left mouse |
| Cancel cast, pan the camera | right mouse |
| Pass the turn (Turn-Based) | `Enter` |
| Centre the camera | `F` |
| Overview | `M`, `Tab` |
| Cast log / pin inspect | `L` / `I` |

The same table serves every mode; an action with no meaning in a mode is inactive there.

### 2.4 Tests

- **Headless model:** rebind and read the table; bind a used key and see the swap and the notice;
  try `Escape` and see the refusal; reset; load a file with an unknown action, an unknown key and
  a conflict and get the cleaned table.
- **Suites:** a new step `capture` injects an input while the model is capturing. The browser
  walk's existing key-press step proves the real path: rebind Swift, press the new key in a match,
  see the Swift cast.
- Ids: `tab.settings.controls`, `btn.controls.bind.<action>.<0|1>`, `btn.controls.reset_defaults`.

### 2.5 Units

- **`Keys-0`, inside `SB-3`:** the registry and table with defaults, replacing every hardcoded
  key while the dock is rewritten for keys 1–7. No settings UI.
- **`Keys-1`, after `SB-3` and `Mob-2` merge:** the Controls tab, capture, conflicts,
  persistence. About one week (rough). It does not need `Prof-1`.
