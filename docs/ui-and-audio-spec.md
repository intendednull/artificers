# Occult Noir Art Direction, Audio & Complete UI/QA Map
**Project:** `Brimstroke` *(working repo: `.`)*  
**Parent Spec:** [creative-design.md](./creative-design.md)  
**Owner:** Creative Lead & Game Designer (Neon)  
**Consumers:** Fable (Technical Architecture & QA Harness), Opus (Implementation & Automated UI-Walking QA)  
**Status:** v1.0 Provisional Lock (Full Creative Autonomy)

---

## Part I — Aesthetic Anchor: "Occult Noir *Noita*"

### 1.1 Mood & Visual Thesis
> **Ink-drenched 1930s occult alchemy lab meets *Noita*'s merciless pixel physics.**

Picture *Noita*'s subterranean mysticism bathed in *Hellboy* / Mignola deep-ink shadow, *Hollow Knight* rain-slicked stonework, and flickering gaslamp noir. Every battleground feels like a forbidden cellar, drowned cathedral, or rain-lashed rooftop foundry where rival occultists settle grudges with unstable glassware and volatile chalk sigils.

**Three Non-Negotiable Visual Rules:**
1. **High-Contrast Chiaroscuro Readability:** Backgrounds stay dark, desaturated, and atmospheric (`#0A0B10`–`#1B1E28`, 10–22% luminance) so foreground physical pixels and glowing hazards pop like neon against wet asphalt.
2. **Dark Surfaces, Electric Alchemy:** Structural solids (`Stone`, `Wood`, `Metal`, `Dirt`) use muted noir ink-slate, damp timber, and tarnished brass tones. Active chemical hazards (`Fire`, `Lava`, `Acid`, `Electricity`, `ArcaneFlux`, `HexOoze`, `Brimstone`) are the **primary light sources**, casting warm/virulent emissive bloom across neighboring terrain!
3. **No Flat MS-Paint Blocks:** Even though players paint raw 1-byte `MaterialId` pixels, the client renderer applies deterministic procedural grain, edge beveling, wet-edge highlights, and dynamic 2D pixel lighting so every player-made arena looks like cohesive handcrafted occult pixel art.

### 1.2 Master Color Architecture

#### A. UI Chrome & Atmosphere Palette
| Token | Hex | Usage |
| :--- | :---: | :--- |
| `noir.void` | `#090A0F` | Deep abyss, modal backdrop vignette, ink outlines |
| `noir.slate_bg` | `#12151E` | Primary panel fill (wet midnight slate) |
| `noir.slate_panel` | `#1A1E2B` | Elevated cards, wand slots, inspector drawers |
| `noir.ink_border` | `#2B3042` | Crisp 1px panel hairline border |
| `noir.brass` | `#B89352` | Active tab frames, antique instrument trim, wind needle |
| `noir.brass_bright` | `#E4C07A` | Focused / hovered interactive highlight, selected wand border |
| `noir.parchment` | `#E6DEC8` | Primary readable text, crisp pixel headers |
| `noir.ash_text` | `#9CA3B8` | Secondary labels, cooldown captions, subtle metadata (brightened from `#8F95A8` for 12 px caption contrast, P1) |
| `noir.crimson_wax` | `#C93636` | HP damage, cooldown/cast warning, forfeit/danger CTA, wax seals |
| `noir.sigil_cyan` | `#46E0D8` | Player 1 accent, active turn ring, Fly Relay primary healthy indicator |
| `noir.acid_ok` | `#84E84B` | Ready state, validator pass, valid drop target |
| `noir.amber_warn` | `#F0A53A` | Player 2 accent, WebRTC P2P fallback badge, retreat timer urgency |

#### B. Physical Material Pixel Ramps (28 IDs — Base + Dither Grain + Emissive)
Each material hashes `(x, y)` (or carries a 2-bit visual variant) across a 3-tone ramp so solid masses have tactile pixel grain:

| ID | Material | Base Ramp (Dark → Mid → Highlight) | Emissive Glow | Shader / Visual Signature |
| :-: | :--- | :--- | :---: | :--- |
| `0` | `Air` | Transparent (shows parallax noir sky/rain) | None | Subtle atmospheric dust motes & diagonal rain |
| `1` | `Bedrock` | `#0F0D15` / `#181422` / `#262036` | None | Deep carved obsidian with faint geometric runes |
| `2` | `Stone` | `#2B2E3B` / `#3B3F50` / `#52586E` | None | Cold rain-damp masonry; crisp 1px top highlight |
| `3` | `Dirt` | `#362820` / `#4A372B` / `#614A3B` | None | Damp grave-soil grain with tiny pebble flecks |
| `4` | `Wood` | `#472D1C` / `#634028` / `#805536` | None | Horizontal plank grain; chars to `#1D1816` as it burns |
| `5` | `Metal` | `#3C4148` / `#5A5E63` / `#8A7B64` | None | Tarnished iron-brass sheen; specular glints on edges |
| `6` | `Ice` | `#5F8FA8` / `#8CC2DC` / `#CFEFFA` | Soft `#6ED4F5` (15%) | Semi-translucent diagonal glint streaks |
| `7` | `Crystal` | `#7A528F` / `#BA8CE0` / `#F3E6FF` | Soft `#D99BFF` (30%) | Sharp specular facets; flashes bright white on beam reflection |
| `8` | `BouncyShroom` | `#235252` / `#369188` / `#D658A4` | Soft `#4AE3C6` (25%) | Bioluminescent damp-cellar cap spots; squashes on bounce |
| `9` | `Sand` | `#7A6648` / `#9E865F` / `#BFA67A` | None | Fine speckled silt & catacomb dust |
| `10` | `Gunpowder` | `#1C1B21` / `#2A2830` / `#45404E` | None | Sparkling charcoal-nitrate grains (occasional glint) |
| `11` | `Ember` | `#B83214` / `#F06418` / `#FFD059` | `#FF6A1A` (75%) | Flickering hot cinder pulse |
| `12` | `Snow` | `#A6B4C7` / `#CFDCEB` / `#F2F7FC` | None | Cool moonlit drift tint |
| `13` | `Brimstone` | `#8C7719` / `#C9B022` / `#F5DF4D` | `#E8D438` (35%) | Sulfurous crystalline crumble; faint yellow haze |
| `14` | `Ash` | `#444752` / `#5D616E` / `#7C808F` | None | Soft soot powder |
| `15` | `Water` | `#1A3B5C` / `#285D8A` / `#5BA4CF` | None | Translucent `78%` alpha; bright `1px` surface meniscus |
| `16` | `Oil` | `#110D17` / `#1E1729` / `#38284D` | None | Slick rainbow-violet specular shimmer on top row |
| `17` | `Acid` | `#3A8C18` / `#6CE026` / `#C7FF66` | `#80FF33` (85%) | Rising surface bubbles; virulent green bounce light |
| `18` | `Lava` | `#A31B0B` / `#E84C14` / `#FFBF36` | `#FF5514` (100%) | Slow crust ripples; intense molten under-glow |
| `19` | `Slime` | `#3B6B2E` / `#649E3C` / `#A862C9` | `#7BE048` (40%) | Thick viscous occult-ichor marbling |
| `20` | `ArcaneFlux` | `#2B6CB8` / `#46E0D8` / `#D658FF` | `#5CF2FF` (90%) | Shimmering cyan-magenta liquid static |
| `21` | `HexOoze` | `#7A1F5C` / `#C93898` / `#FF85D4` | `#F542B3` (80%) | Bubbling witch-brew magenta glow |
| `22` | `Smoke` | `#1E2029` / `#2E3240` / `#43485C` | None | Soft translucent wisps (`55%` alpha) |
| `23` | `Steam` | `#8896AB` / `#B8C7DB` / `#E3EEFA` | None | Translucent rising mist (`50%` alpha) |
| `24` | `ToxicGas` | `#244F27` / `#43943E` / `#8CE063` | `#5EDB4F` (45%) | Drifting sickly lantern-lit fog (`60%` alpha) |
| `25` | `OilVapor` | `#473620` / `#7A5C32` / `#B88C4B` | None | Faint shimmering amber fumes (`35%` alpha) |
| `26` | `Fire` | `#CC2914` / `#FF771A` / `#FFF07A` | `#FF8C24` (100%) | High-frequency upward flicker + warm light halo |
| `27` | `Electricity` | `#2EA8FF` / `#99F0FF` / `#FFFFFF` | `#7DF2FF` (100%) | Blinding white-cyan jagged arc + 1-frame bloom flash |

### 1.3 Shader, Lighting & Atmospheric Polish Pipeline
All rendering runs comfortably on WebGL2 / WebGPU in Bevy WASM using a crisp pixel-perfect offscreen buffer (`512 × 288` sim grid upscaled with integer/nearest sampling + soft bloom composite):
1. **Parallax Noir Backdrop (3 layers):** Distant rain-veiled gothic silhouettes → mid-ground arches/iron pipes → faint drifting cellar dust & diagonal **Noir Rain** (masked out beneath solid roofs so rain doesn't fall indoors!).
2. **Procedural Terrain Auto-Shading Pass (per pixel):**
   - **Exposed Top Edge** (Air above Solid): `+18%` cool moonlit/gaslamp rim highlight (`1px`).
   - **Exposed Bottom Edge** (Air below Solid): `-22%` deep ink-noir under-shadow (`1px`).
   - **Inner Depth Occlusion:** Solid pixels `≥ 3px` deep darken subtly (`-10%`) so carved tunnels immediately read as 3D depth!
   - **Wet Sheen:** Solid pixels touching `Water` or `Oil` gain a subtle glossy highlight.
3. **2D Emissive Radiance / Bloom Pass:**
   - Downsampled (`1/4` res `128 × 72`) emissive buffer populated by `Fire`, `Lava`, `Acid`, `Electricity`, `ArcaneFlux`, `HexOoze`, spell projectiles, and wizard wand tips.
   - 2-pass separable Gaussian blur composited additively onto terrain & air mist with gentle flicker noise (`6–12 Hz`) for living gaslamp warmth.
   - **Noir Vignette & Chalk-Grain:** Subtle radial corner vignette (`18%` max opacity) + optional faint film/parchment grain toggle in Settings.

### 1.4 Character & Prop Pixel Anatomy (`16 × 20` Occult Noir Silhouettes)
- **Wizard Silhouette Philosophy:** Every wizard reads immediately as a shadowy occultist against bright blasts — trench-cut robes, dramatic hats, glowing pinpoint eyes (`2px` bright amber/cyan/white), and an elemental glowing staff tip.
- **Built-in Occult Noir Presets (Pixel Wardrobe):**
  - *The Lamplighter* (wide noir fedora-brim witch hat, charcoal trench-cloak, brass lantern staff, iron fence tombstone).
  - *The Plague Alchemist* (beaked porcelain mask, waxed leather coat, bubbling glass alembic staff, spilled-vial tombstone).
  - *The Cinder Friar* (tattered hood with glowing ember eyes, soot-black robes, iron censer wand, charred skull tombstone).
  - *The Wax-Seal Medium* (brass crescent monocle, deep burgundy mantle, chalk-sigil rod, cracked obelisk tombstone).
- **The Cursed Toad (`HexOoze` Polymorph):** `10 × 10` grumpy ink-black occult swamp toad with bright sulfur-yellow eyes and a tiny purple curse sigil hovering above its head (hilarious *Noita* contrast without breaking occult noir mood!).
- **Anti-Camouflage Enforcement:** Mandatory `1px` crisp **Player Rim Outline** tinted to Player Color (`#46E0D8`, `#F0A53A`, `#E85D75`, `#A6E854`, `#C084FC`, `#F8FAFC`) rendered dynamically around the wizard sprite so dark noir robes never blend into obsidian stone.

---

## Part II — Complete Occult Noir Sound Design Spec

### 2.1 WebAudio Architecture (Zero-Bloat Procedural Engine)
To keep browser initial load instant (`< 200 KB` audio budget) and ensure deterministic sound triggering from simulation events:
- **Hybrid Procedural WebAudio Engine:** Synthesized layered oscillators, filtered noise bursts, FM metallic resonators, and short procedural impulse-response reverb (dark stone-cellar convolution tail ~`0.45s`).
- **Voice Budgeting & Anti-Clip Aggregation:** Cellular automata can trigger 500 `Fire` or `Acid` cells in one frame. The sim emits **aggregated frame audio telemetry** (`fire_intensity: 0..1`, `acid_sizzle_count`, `water_splash_pos`, `explosion_events[]`, `lightning_arcs[]`) so continuous reactions drive smooth modulated loops instead of spamming 500 overlapping pops!
- **Stereo Spatialization:** Horizontal pan derived from `(event_x - camera_x) / (viewport_w * 0.6)` clamped to `[-0.85, +0.85]`; distance attenuation scales gently with camera zoom.
- **3 Mix Buses:** `Master`, `SFX` (Foley & Combat), `Ambience & Music` (Rain, Noir Drone, Stings) — independently adjustable in Settings (`0–100%`) plus instant `M` mute toggle.

### 2.2 Material & Reaction Foley Palette
| Event / Material | Acoustic Character | Procedural Synthesis Recipe | Voice Rule |
| :--- | :--- | :--- | :--- |
| **Fire Crackle (Continuous)** | Warm hearth rumble + crisp ember snaps | Lowpass brown noise (`180 Hz`) + stochastic highpass impulse clicks (`2.4–5 kHz`) scaled by `fire_intensity` | 1 stereo bus |
| **Acid Corrosion Sizzle** | Nasty wet chemical hiss | Bandpass white noise (`1.8–4.2 kHz`, Q=3) + rapid `18 Hz` bubble-pop AM modulation | 1 stereo bus |
| **Water-on-Lava Quench** | Dramatic steam *PSSSSSH!* + dull stone crack | Sweeping highpass pink noise (`4 kHz → 900 Hz`, `0.6s`) + low resonant thud (`110 Hz`) | Max 3 concurrent |
| **Gunpowder Detonation** | Deep chesty cellar *BOOM* + falling grit | Sub-sine pitch drop (`130 Hz → 32 Hz`, `0.35s`) + distorted noise burst + delayed high-freq rubble patter | Max 4; duck ambience `-6 dB` |
| **Fuel-Air Gas Flash** | Sharp vacuum *THOOM-WHOOSH!* | Reverse-envelope noise swell (`80ms`) into wide low-mid pressure slam (`95 Hz → 28 Hz`) | Max 2 |
| **Electricity / Lightning** | Violent Tesla-coil *CRACK-BZZZT!* | Sawtooth + bitcrushed noise burst (`60ms`) + `120 Hz` harmonic buzz tail (`0.25s`) | Max 3 |
| **Alchemical Flask Shatter** | Crisp apothecary glass + wet liquid glug | 4 inharmonic high sine/triangle partials (`2.8, 3.7, 5.1, 6.4 kHz`, `90ms` decay) + low bandpass liquid *bloop* (`320 → 780 Hz`) | Max 4 |
| **Crystal Shatter / Reflect** | Shimmering haunted chime | Pure FM bell ping (`1.4 kHz` + `2.76×` modulator) on beam reflect; cascading glassy ticks on shatter | Max 4 |
| **BouncyShroom Bounce** | Hollow damp rubber-fungus *BWOMP!* | Pitch-bent triangle (`140 → 310 → 190 Hz`, `0.18s`) with short cellar slap-back | Max 4 |
| **Slime + Flux Detonation** | Wet arcane *SQUELCH-BWAAAM!* | Resonant lowpass sweep + dissonant tritone synth stab + sub drop | Max 2 |
| **HexOoze Polymorph** | Occult *POOF* + low grumpy toad croak | Pink noise puff + granular sawtooth croak (`160 → 120 Hz`, `22 Hz` flutter) | Max 2 |
| **ArcaneFlux Warp** | Hollow vacuum *VWIP-POP!* | Fast upward/downward sine sweep (`900 → 220 → 1400 Hz`, `0.15s`) + airy reverb tail | Max 3 |

### 2.3 Combat, Movement & UI Foley
| Event | Sound Identity | Synthesis Notes |
| :--- | :--- | :--- |
| **Wizard Footsteps** | Material-aware taps (wet stone, hollow wood, crunch snow, splash water) | Tiny `30ms` filtered noise bursts tuned to the `MaterialId` directly under hitbox |
| **Arcane Hover Boots** | Whispering occult jet hiss + soft chalk-hum | Bandpass air rush (`900 Hz`) + soft `220 Hz` detuned triangle hum pitching down as fuel runs low |
| **Wand Cast (General)** | Snappy occult incantation *thwip* | Layered by primary Delivery module (e.g., spark snap, mortar hollow *THUNK*, spray hiss) |
| **Retreat Phase Start** | Ticking pocket-watch + hurried noir pulse | Crisp antique escapement ticks (`2×/sec` accelerating in final `1.0s`) |
| **Wizard KO & Tombstone** | Deep cathedral bass bell + stone *THUD* | Dark minor bell (`D2 + A2 + F3` partials, `2.2s` decay) + heavy granite drop impact |
| **UI Hover** | Dry chalk touch on slate | Ultra-subtle `18ms` highpass noise tick (`-18 dB`) |
| **UI Click / Select** | Antique brass toggle / wax-seal press | Tight `45ms` woody-brass click (`820 Hz` transient + `190 Hz` body) |
| **UI Tab / Page Flip** | Stiff grimoire parchment rustle | Soft sweeping bandpass pink noise (`0.12s`) |
| **UI Error / Over Budget** | Dull muted iron clank | Low dissonant minor-second knock (`145 Hz + 154 Hz`, `90ms`) |
| **Sudden Death Trigger** | Distant thunder roll + low brass foghorn | Slow rumbling filtered noise + ominous detuned low-brass fifth (`D1 + A1`) |

### 2.4 Adaptive Occult Noir Soundscape & Music
- **Base Ambient Bed (Title, Editors, Match):** Soft continuous **noir rain on stone** + faint subterranean cellar wind draft (automatically muffles `-4 dB` when camera is deep underground).
- **Generative Noir Score (Minimalist & Non-Fatiguing):**
  - **Main Menu & Editors:** Sparse moody **D-Dorian / D-Phrygian** upright bass drone + occasional warm dusty electric-piano / Rhodes minor-9th chord swell every 8–12 seconds.
  - **Active Match:** Subdued smoky bass pulse that stays completely out of the way of foley, punctuating key moments with brief **1–2s Noir Stings**:
    - *Turn Intro Sting:* Soft muted trumpet / cello harmonic swell.
    - *Alchemical Masterpiece / Multi-Kill Sting:* Dramatic dark organ + brass stab.
    - *Sudden Death Bed:* Adds a low, tense ticking contrabass ostinato that climbs half a step every 2 rounds.
    - *Victory / Defeat:* Classic smoky detective-noir final chord (resolved D-minor-major-9th for victory; haunting tritone fade for defeat).

---

## Part III — Exhaustive UI Map & Automated UI-Walking QA Contract

### 3.1 Automated UI-Walking QA Architecture (For Fable & Opus)
Every interactive screen, tab, modal, button, input, and HUD state in `Brimstroke` MUST expose a deterministic **UI QA Contract** so automated browser/headless QA scripts can walk 100% of the UI tree without fragile pixel-coordinate guessing:

1. **Semantic Component IDs (`UiQaId`):** Every node carries an exact dot-delimited ID listed in the tables below (e.g., `btn.title.quick_duel`, `tab.forge.wand.<0..3>`, `slot.forge.module.<n>`, `hud.wizard.<id>.stain`).
2. **Expose DOM/Bevy Bridge Hooks (WASM & Headless):**
   - Each active screen publishes a lightweight JSON snapshot via the QA bridge (`window.__brimstroke_ui` in WASM / `UiSnapshot` struct in headless Rust):
     - `active_screen`: current screen ID (`screen.*`)
     - `open_modals`: ordered stack of open modal IDs (`modal.*`)
     - `visible_nodes`: map of `UiQaId -> { role, label, enabled, selected, value, error_text, bounds }`
   - QA harness supports semantic actions: `click(qa_id)`, `hover(qa_id)`, `type(qa_id, text)`, `select(qa_id, option)`, `key(key_name)`, `drag(src_qa_id, dst_qa_id)`, and `assert_state(...)`.
3. **Zero Silent Failures:** Every blocked action (over-budget wand, invalid map, empty room code, disconnected relay, cooldown-locked cast) MUST populate a deterministic visible error/warning node (`err.*` or `badge.*`) so QA can assert both happy paths AND error states!

### 3.2 Global Navigation & Modal State Machine
```mermaid
flowchart TD
    TITLE["screen.title<br/>(Main Menu)"]
    QUICK["screen.lobby_room<br/>(Quick Duel / Auto-Match)"]
    CREATE["screen.lobby_create<br/>(Create Room Modal/Screen)"]
    JOIN["screen.lobby_join<br/>(Join Room Modal/Screen)"]
    LOBBY["screen.lobby_room<br/>(Match Setup & Ready Room)"]
    FORGE["screen.spellforge<br/>(Spellbook & Wand Crafter)"]
    CANVAS["screen.world_canvas<br/>(Level Painter)"]
    WARDROBE["screen.pixel_wardrobe<br/>(Wizard & Cosmetic Painter)"]
    SANDBOX["screen.match_hud<br/>(Alchemy Lab Sandbox Mode)"]
    MATCH["screen.match_hud<br/>(Live PvP Match — 5 Phases)"]
    PAUSE["modal.pause<br/>(Pause / Forfeit / Settings)"]
    SETTINGS["modal.settings<br/>(Audio / Video / Controls / A11y)"]
    POST["modal.post_match<br/>(Victory / Highlights / Rematch)"]

    TITLE -->|"Quick Play / Bot Duel"| QUICK
    TITLE -->|"Create Room"| CREATE --> LOBBY
    TITLE -->|"Join Room"| JOIN --> LOBBY
    TITLE -->|"Spellforge"| FORGE
    TITLE -->|"World Canvas"| CANVAS
    TITLE -->|"Pixel Wardrobe"| WARDROBE
    TITLE -->|"Alchemy Lab"| SANDBOX
    TITLE -->|"Settings"| SETTINGS

    LOBBY -->|"Edit Spellbook"| FORGE
    LOBBY -->|"Edit Wizard"| WARDROBE
    LOBBY -->|"Start Match"| MATCH
    QUICK -->|"Launch"| MATCH

    MATCH -->|"Esc"| PAUSE
    PAUSE -->|"Settings"| SETTINGS
    PAUSE -->|"Forfeit Confirmed"| POST
    MATCH -->|"Win / Draw"| POST
    POST -->|"Rematch"| LOBBY
    POST -->|"Main Menu"| TITLE
    SANDBOX -->|"Esc -> Exit"| TITLE
    FORGE -->|"Back"| TITLE
    CANVAS -->|"Back"| TITLE
    WARDROBE -->|"Back"| TITLE
```

---

### 3.3 Screen 1 — `screen.title` (Title / Main Menu)
**Visual Layout:** Rain-slicked gothic title backdrop rendered live on a real ambient simulation canvas (subtle dripping rain, flickering streetlamp, drifting sparks!). Left-aligned stacked antique brass-and-slate navigation rail; bottom-right compact wizard preview + version/connection pill.

| Semantic ID (`UiQaId`) | Role | Shortcut | Action / Transition | Edge / Error State |
| :--- | :--- | :---: | :--- | :--- |
| `btn.title.quick_duel` | Button (Primary) | `Enter` | Opens `screen.lobby_room` pre-configured as **Local 1v1 Quick Duel** (Player vs Local AI/LLM Bot — instant zero-server play in prototype) | Always available offline |
| `btn.title.create_room` | Button | `C` | Opens `modal.lobby_create` (Host Fly Relay room, or switch to Serverless P2P Fallback) | If Fly Relay unreachable, prompts one-click switch to `modal.p2p_host` |
| `btn.title.join_room` | Button | `J` | Opens `modal.lobby_join` (Enter 6-char Fly Relay Room Code, or switch to P2P Invite/Answer join) | Same P2P fallback option |
| `btn.title.spellforge` | Button | `F` | Navigates to `screen.spellforge` | Always available offline |
| `btn.title.world_canvas` | Button | `W` | Navigates to `screen.world_canvas` | Always available offline |
| `btn.title.wardrobe` | Button | `P` | Navigates to `screen.pixel_wardrobe` | Always available offline |
| `btn.title.sandbox` | Button | `L` | Launches `screen.match_hud` in **Alchemy Lab Sandbox** (1 wizard, no-cooldowns toggle, live brush) | Always available offline |
| `btn.title.settings` | Button | `,` | Opens `modal.settings` | — |
| `btn.global.mute` | Toggle | `M` | Toggles global audio mute (persists across all screens!) | Updates icon `muted` / `unmuted` |
| `badge.title.profile_preview` | Readout | — | Displays current Wizard miniature (`16×20` upscaled), active Spellbook name, and build version | Clicking shortcuts to `screen.pixel_wardrobe` |

---

### 3.4 Screen 2 — Multiplayer Modals & `screen.lobby_room`

#### A. `modal.lobby_create` (Create Fly Relay Room — Primary)
| Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- |
| `input.create.player_name` | TextInput | 1–16 char wizard display name (defaults to `Occultist-XXXX`) | Empty input blocks submit → `err.create.empty_name` |
| `select.create.visibility` | Select | `Private (Code Only)` selected; `Public Room` disabled in prototype with visible reason (`"No public directory in v1"`) | — |
| `select.create.mode` | Select | `Quick Duel (1v1)` / `Squad Skirmish (2v2)` / `Arcane Party (FFA)` | — |
| `btn.create.confirm` | Button | Allocates **Fly Relay (WebSocket)** room → transitions to `screen.lobby_room` | Timeout/5xx shows `err.create.server_failed` + Retry & one-click `btn.create.p2p_host` fallback |
| `btn.create.p2p_host` | Button (Secondary) | Switches to **Serverless P2P Fallback (WebRTC)** → opens `screen.lobby_room` in P2P Host mode + opens `modal.p2p_host` | Available even when no Fly Relay server is running |
| `btn.create.cancel` | Button (`Esc`) | Closes modal → `screen.title` | — |

#### B. `modal.lobby_join` (Join Fly Relay Room — Primary)
| Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- |
| `input.join.room_code` | TextInput | 6-char alphanumeric Fly Relay room code (auto-uppercase, strips whitespace; extracts `?room=` links) | `< 6` chars or invalid format → `err.join.invalid_format` |
| `btn.join.paste_code` | Button | Pastes room code (or `?room=` link) from clipboard into `input.join.room_code` | Clipboard denied → `err.join.invalid_format` with manual paste hint |
| `input.join.player_name` | TextInput | Player display name | Empty → `err.join.empty_name` |
| `btn.join.confirm` | Button (`Enter`) | Connects to room via **Fly Relay (WebSocket)** → `screen.lobby_room` | Room not found → `err.join.not_found`; Room full → `err.join.room_full`; Match already started → `err.join.in_progress` |
| `btn.join.p2p_join` | Button (Secondary) | Opens `modal.p2p_join` to join a Serverless P2P Fallback host via invite link/code | — |
| `btn.join.cancel` | Button (`Esc`) | Closes modal → `screen.title` | — |

#### C. `modal.p2p_host` & `modal.p2p_join` (Serverless WebRTC P2P Fallback — Copy-Paste Signaling)
Used when hosting or joining without a Fly Relay server (star topology; host runs `RoomCore` in-browser):

| Modal | Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- | :--- |
| `modal.p2p_host` / `modal.p2p_join` | `modal.p2p_host` / `modal.p2p_join` | Modal | Carries privacy subtitle `value = "Share P2P codes only with people you trust — codes and direct play reveal your IP address."` rendered as wrapping amber caption text under the modal header (tech §4.6). While hosting P2P, `screen.lobby_room` also carries `"Keep this tab visible while hosting"` | — |
| `modal.p2p_host` | `btn.p2p.generate_invite` | Button | Generates one WebRTC SDP offer invite link/code for the next guest | Disabled when lobby at max capacity (`6` seats) |
| `modal.p2p_host` | `readout.p2p.invite_link` | Readout | Displays generated offer invite link/code | — |
| `modal.p2p_host` | `btn.p2p.copy_invite` | Button | Copies invite link to clipboard → `toast.p2p.invite_copied` | Clipboard denied → selects text for manual copy |
| `modal.p2p_host` | `input.p2p.answer_code` | TextInput | Host pastes guest's returned SDP answer code here | Malformed or expired answer → `err.p2p.invalid_answer` |
| `modal.p2p_host` | `btn.p2p.paste_answer` | Button | Pastes guest's answer code from clipboard into `input.p2p.answer_code` | Clipboard denied → `err.p2p.invalid_answer` with manual paste hint |
| `modal.p2p_host` | `btn.p2p.accept_answer` | Button | Completes guest WebRTC handshake & adds guest to `screen.lobby_room` | ICE/NAT timeout → `err.p2p.ice_failed` |
| `modal.p2p_host` | `btn.p2p.close` | Button (`Esc`) | Closes invite helper modal (keeps P2P lobby open) | — |
| `modal.p2p_join` | `input.p2p.invite_code` | TextInput | Guest pastes host's invite code (or auto-filled from `?p2p=...` URL fragment) | Empty/malformed invite → `err.p2p.invalid_invite` |
| `modal.p2p_join` | `btn.p2p.paste_invite` | Button | Pastes host's invite code from clipboard into `input.p2p.invite_code` | Clipboard denied → `err.p2p.invalid_invite` with manual paste hint |
| `modal.p2p_join` | `btn.p2p.generate_answer` | Button | Generates guest SDP answer code for host to paste | — |
| `modal.p2p_join` | `readout.p2p.answer_code` | Readout | Displays generated answer code | — |
| `modal.p2p_join` | `btn.p2p.copy_answer` | Button | Copies answer code to clipboard → `toast.p2p.answer_copied` | — |
| `modal.p2p_join` | `badge.p2p.handshake_state` | Status Pill | `Waiting for Host...` → `Connected` (transitions to `screen.lobby_room`) | ICE timeout → `err.p2p.ice_failed` |
| `modal.p2p_join` | `btn.p2p.cancel` | Button (`Esc`) | Aborts handshake → `screen.title` | — |

#### D. `screen.lobby_room` (Pre-Match Staging Room)
| Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- |
| `badge.lobby.room_code` | Readout + Copy | Displays 6-char Fly Relay room code, `P2P HOST`, or `LOCAL` | — |
| `btn.lobby.copy_link` | Button | In Fly Relay rooms: copies `?room=XXXXXX` URL (`toast.lobby.copied`); in P2P Host rooms: opens `modal.p2p_host` to generate a guest invite | Clipboard denied → selects code text for manual copy |
| `badge.lobby.transport` | Status Pill | **Explicit Network Transport Indicator:** `Fly Relay (WebSocket)` (primary healthy **cyan**), `P2P Fallback (WebRTC)` (**amber**), `Local Simulation` (slate), or `Reconnecting...` (pulsing crimson) | Hover tooltip displays RTT ms & peer sync status |
| `list.lobby.players` | Slot List (`0..5`) | Shows each connected player/bot: Wizard miniature, Name, Team Color (`btn.lobby.team.<idx>`), Spellbook quick-selector (`select.lobby.spellbook.<idx>`), Ready badge (`badge.lobby.ready.<idx>`), Host Kick (`btn.lobby.kick.<idx>`) | Disconnected peer shows `badge.lobby.peer_dropped` |
| `readout.lobby.llm_token.<idx>` | Readout | Host only, while seat `<idx>` is an unclaimed LLM Harness Slot and its claim token has arrived (hidden once claimed, back if the external client drops in the lobby). Label "Token"; shows the 32-hex token masked `a1b2…9f0e` (the snapshot value is the full token). Sits after the kick button and wraps to a sub-line of the seat row | — |
| `btn.lobby.copy_llm_token.<idx>` | Button | "Copy Token": copies the full claim token, toast `toast.lobby.copied` "Claim token copied"; an external `sp join --token` client takes the seat with it | Clipboard denied → selects the token text |
| `btn.lobby.add_bot` | Button (Host) | Adds an AI / LLM Bot opponent to next empty slot (cycles `Easy Bot` / `Tactical Bot` / `LLM Harness Slot`) | Disabled when lobby at max capacity (`6` wizards) |
| `select.lobby.map` | Select (Host) | Chooses from 6 Starter Arenas or user's saved `World Canvas` maps (renders live thumbnail preview!) | Custom map automatically broadcasts compressed map payload to peers; shows `badge.lobby.map_syncing` until all peers confirm |
| `btn.lobby.toggle_rules` | Toggle | Expands/collapses the `Match Rules` drawer (collapsed by default with live 1-line summary, e.g. `20s turn · 3s retreat · Lava Tide Rd 8`); reveals `turn_timer`, `retreat_timer`, `sudden_death`, and `sd_round` when selected | — |
| `select.lobby.turn_timer` | Select (Host) | `15s` / `20s (Default)` / `30s` / `Unlimited` (inside `Match Rules` drawer) | — |
| `select.lobby.retreat_timer` | Select (Host) | `2s` / `3s (Default)` / `4s` / `5s` | — |
| `select.lobby.llm_think` | Select | "LLM Think Time", shown when the lobby has an LLM Harness Slot: `45s`, `120s (Default)`, `300s`, `600s` (another value reads `<n>s`); host edits, guests read-only. Think allowance of LLM Harness seats (`LobbyOp::SetLlmThink`) | — |
| `select.lobby.sudden_death` | Select (Host) | `Rising Lava Tide` / `Alchemical Storm` / `Ceiling Collapse` / `Arcane Meltdown` / `Off` | — |
| `select.lobby.sd_round` | Select (Host) | `Round 6` / `Round 8 (Default)` / `Round 10` | Disabled when Sudden Death = `Off` |
| `btn.lobby.open_forge` | Button | Opens `screen.spellforge` (with return-to-lobby breadcrumb!) | Unreadies player while editing |
| `btn.lobby.open_wardrobe` | Button | Opens `screen.pixel_wardrobe` (with return-to-lobby breadcrumb!) | Unreadies player while editing |
| `btn.lobby.toggle_ready` | Toggle (`R`) | Marks local player Ready / Not Ready | Disabled if local custom Spellbook has validation errors (`err.lobby.invalid_spellbook`) |
| `btn.lobby.start_match` | Button (Host) | Launches `screen.match_hud` | Disabled with explicit reason in `err.lobby.cannot_start` if `< 2` wizards, unready players, or map still syncing |
| `btn.lobby.leave` | Button (`Esc`) | Leaves room → `screen.title` | In **Fly Relay** rooms, admin role migrates cleanly to the next seated player and the room continues; in **P2P Fallback** rooms, host leaving closes the room and returns peers with `toast.lobby.host_left` |

---

### 3.5 Screen 3 — `screen.spellforge` (Spellbook & Modular Wand Crafter)
**Visual Layout:** Left column: Spellbook Presets & Custom Slots (`1–6` Presets + `3` Custom Grimoire slots). Top center: Active Wand Tabs (`Wand 1`–`4` + `Swift Utility`) and the **5-Slot Horizontal Cast-Chain Rail** (`Slot 0 → Slot 1 → Slot 2 → Slot 3 → Slot 4`). Bottom center: Filterable Module Library. Right column: **Live Mini-Sandbox Test Box** (`160 × 120` real pixel sim dummy cavern!) + Complexity & Cooldown gauges.

| Semantic ID | Role | Shortcut | Action / Transition | Edge / Error State |
| :--- | :--- | :---: | :--- | :--- |
| `tab.forge.preset.<0..5>` | Tab | — | Loads one of 6 iconic presets (*Ignis*, *Volta*, *Vial*, *Terra*, *Jinx*, *Glacier*) — read-only with 1-click **"Clone to Custom"** | Clicking edit on a preset prompts auto-clone into active custom slot |
| `tab.forge.custom.<0..2>` | Tab | — | Selects editable custom Spellbook slot | — |
| `input.forge.book_name` | TextInput | — | Renames active custom Spellbook (1–20 chars) | — |
| `tab.forge.wand.<0..3>` | Tab | `1`–`4` | Selects Wand `1`–`4` to inspect/assemble | Shows red exclamation pip if that wand is invalid |
| `tab.forge.utility` | Tab | `Q` | Opens the 5-option **Swift Utility** selector (`btn.forge.util.<name>`) | — |
| `slot.forge.module.<0..4>` | Drag/Click Slot | — | Displays snapped module in cast-chain order; click to select/clear, drag to reorder, right-click to remove | Empty slots show dashed brass outline; invalid placement highlights crimson |
| `filter.forge.category.<cat>` | Filter Tabs | — | `All` / `Delivery` / `Trigger` / `Modifier` | — |
| `card.forge.module.<id>` | Draggable/Click | — | Click appends to next open slot (or drag into specific `slot.forge.module.<n>`); hover displays full stats tooltip | Dimmed if adding would exceed `10`-pt Wand cap or `28`-pt Book cap |
| `select.forge.mat_param` | Sub-Picker | — | Appears when selecting `AlchemicalFlask`, `MaterialBrush`, or `MaterialTrail` — chooses the bound material (`Oil`, `Acid`, `Water`, `Gunpowder`, `Slime`, `ArcaneFlux`, `HexOoze`, etc.) | — |
| `meter.forge.wand_budget` | Gauge | — | Displays `X / 10` Complexity Points for active Wand | Turns crimson & sets `err.forge.wand_over_budget` if `> 10` |
| `meter.forge.book_budget` | Gauge | — | Displays `Y / 28` Complexity Points across all 4 Wands | Turns crimson & sets `err.forge.book_over_budget` if `> 28` |
| `readout.forge.wand_stats` | Readout | — | Live calculated **Cooldown (0–3 turns)** and **Trigger Depth (0–2)** | Flags `err.forge.missing_delivery`, `err.forge.bad_order` (modules in invalid grammar order; the grammar and 5-slot cap already bound triggers to 2), or `err.forge.no_zero_cd` (at least one wand must be 4 points or fewer, 0-turn cooldown) |
| `canvas.forge.testbox` | Interactive Sim | Click to fire | Live `160 × 120` micro-sandbox containing Stone floor, Wood crate, Water pool, and a dummy target! Click anywhere inside to test-fire the active Wand immediately! | Disabled when active Wand has validation errors |
| `btn.forge.testbox_reset` | Button | `R` | Resets the testbox arena cleanly | — |
| `btn.forge.export` | Button | — | Opens `modal.share_code` with compressed Spellbook code + Copy button | Blocked if Spellbook invalid |
| `btn.forge.import` | Button | — | Opens `modal.import_code` to paste a Spellbook share code | Malformed/over-budget code shows `err.import.invalid_spellbook` |
| `btn.forge.save_back` | Button | `Esc` | Saves valid Spellbook and returns to `screen.lobby_room` or `screen.title` | If unsaved invalid state exists, opens `modal.confirm_discard` |

---

### 3.6 Screen 4 — `screen.world_canvas` (Level Painter)
**Visual Layout:** Full-height central `512 × 288` editable pixel canvas with pan/zoom. Left vertical rail: Brush tools + Material Palette. Top bar: Map name, Undo/Redo, Symmetry, **Play/Pause Live Physics (`Space`)**, Reset Blueprint, Validation Pill. Right collapsible drawer: Prefab Hazard Stamps, Map Metadata (Theme/Gravity/Wind/Sudden Death), Save/Load/Export.

| Semantic ID | Role | Shortcut | Action / Transition | Edge / Error State |
| :--- | :--- | :---: | :--- | :--- |
| `tool.canvas.pencil` | Tool Radio | `B` | 1px / brush paint active material | — |
| `tool.canvas.line` | Tool Radio | `L` | Drag straight plank/beam (snaps clean bridges) | — |
| `tool.canvas.fill` | Tool Radio | `G` | Contiguous flood fill | — |
| `tool.canvas.spray` | Tool Radio | `S` | Organic scatter/dither spray | — |
| `tool.canvas.eraser` | Tool Radio | `E` | Paints `Air (0)` | — |
| `tool.canvas.spawn` | Tool Radio | `V` | Places/moves Wizard Spawn Pedestal (`2..6` max; click existing to delete) | Red outline if overlapping solid/hazard or `< 16×22` headroom |
| `slider.canvas.brush_size` | Slider | `[` / `]` | Brush diameter `1 px` – `32 px` | — |
| `toggle.canvas.mirror_x` | Toggle | `X` | Mirrors all strokes & spawns horizontally across center line (`x = 256`) | Draws subtle brass center symmetry guideline |
| `palette.canvas.mat.<id>` | Swatch (`1..27`) | — | Selects physical material grouped under collapsible tabs (`Solids`, `Powders`, `Liquids`, `Gases`, `Energy`) | Shows hover reaction hint (e.g., *"Conducts Electricity; Acid vents ToxicGas"*) |
| `stamp.canvas.prefab.<name>` | Stamp Tool | — | Drops multi-pixel physical prefabs: `gunpowder_keg`, `oil_lantern`, `acid_vat`, `crystal_chandelier`, `shroom_cluster` | Shows ghost preview on canvas before stamping |
| `btn.canvas.undo` / `redo` | Buttons | `Ctrl+Z` / `Ctrl+Y` | 30-step canvas blueprint history | Disabled at stack boundary |
| `btn.canvas.test_physics` | Toggle | `Space` | Unpauses live falling-sand simulation inside the editor (plus enables a test Spark/Bomb cursor!) | Painting strokes while Live Physics is running are marked ephemeral |
| `btn.canvas.reset_blueprint` | Button | `Shift+R` | Restores pre-test authored blueprint cleanly | Enabled whenever physics test ran |
| `badge.canvas.validator` | Live Status | — | Expands live checklist: `Spawns (2–6)`, `Spawn Clearance (16×22)`, `Safe Footing (no Lava/Acid)`, `Terrain Density (12–72%)` | Failing checks highlight exact offending spawn in red and populate `err.canvas.<rule>` |
| `select.canvas.theme` | Select | — | Background theme (*Drowned Apothecary*, *Copper Foundry*, *Obsidian Reliquary*, *Gallows Bridges*, *Frozen Caldera*, *Gaslamp Spires*) | — |
| `select.canvas.gravity` | Select | — | `Normal (1.0×)` / `Low-G (0.65×)` / `Heavy (1.35×)` | — |
| `select.canvas.wind` | Select | — | `Calm` / `Gusty` / `Gale` | — |
| `btn.canvas.save` | Button | `Ctrl+S` | Saves to local browser storage (IndexedDB/localStorage) under custom maps | Blocked if `badge.canvas.validator` fails → opens validator breakdown |
| `btn.canvas.export` | Button | — | Exports compressed share code OR downloadable **PNG Map Cartridge** (embedded RLE metadata) | — |
| `btn.canvas.import` | Button | — | Opens import modal accepting share code or PNG file drop | Invalid/corrupt payload → `err.canvas.import_failed` |
| `btn.canvas.exit` | Button | `Esc` | Returns to `screen.title` | Unsaved changes trigger `modal.confirm_discard` |

> **Mobile Play-First Gate (`CompactTouch`):** On phone landscape viewports (`LayoutMode::CompactTouch`), `screen.world_canvas` and `screen.pixel_wardrobe` render `panel.mobile.editor_gate` (*"Editors work best on desktop or tablet"*) with a single `Back` CTA bound to `btn.canvas.exit` / `btn.wardrobe.save_back`. Interior painter controls carry `Scope::Desktop`.

---

### 3.7 Screen 5 — `screen.pixel_wardrobe` (Character & Cosmetic Painter)
**Visual Layout:** Center `16 × 20` magnified pixel grid with faint overlay showing the `8 × 14` hitbox guide. Left: 4 Slot Tabs (`Hat`, `Robe`, `Wand`, `Tombstone`) + curated Occult Noir preset library. Right: Live animated preview strip (`Idle`, `Walk`, `Hover`, `Cursed Toad`, `Tombstone`) tested against both **Dark Stone** and **Bright Fire** swatches + Anti-Camouflage Validator.

| Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- |
| `tab.wardrobe.slot.<hat\|robe\|wand\|tombstone>` | Tab | Switches editable cosmetic layer (`Hat` `16×10`, `Robe` `12×12`, `Wand` `10×4`, `Tombstone` `12×14`) | Highlights editable region on canvas |
| `list.wardrobe.preset.<id>` | Preset Cards | Applies curated Occult Noir preset (*Lamplighter*, *Plague Alchemist*, *Cinder Friar*, *Wax-Seal Medium*) | — |
| `canvas.wardrobe.grid` | Pixel Grid | Left-click paint, right-click erase (`alpha=0`), `I` eyedropper | — |
| `palette.wardrobe.color.<idx>` | Color Swatches | Curated 24-color Occult Noir palette + custom hex picker (`input.wardrobe.hex`) | — |
| `input.wardrobe.epitaph` | TextInput | Custom 32-char Tombstone epitaph shown on KO (e.g., *"Forgot about the oil."*) | Truncated cleanly at 32 chars |
| `toggle.wardrobe.preview_bg` | Toggle | Swaps preview swatch between `Dark Slate`, `Glowing Lava`, and `Bright Ice` to verify silhouette readability | — |
| `badge.wardrobe.validator` | Live Status | Checks `Core Fill ≥ 40%` (anti-invisible wizard) & `Within 16×20 bounds` | Fails cleanly with `err.wardrobe.too_transparent` |
| `btn.wardrobe.export` / `import` | Buttons | Share code / PNG skin cart export & import | Invalid payload → `err.wardrobe.import_failed` |
| `btn.wardrobe.save_back` | Button (`Esc`) | Saves wizard look & returns to `screen.lobby_room` or `screen.title` | Blocked if validator fails |

---

### 3.8 Screen 6 — `screen.match_hud` (In-Match HUD — All 5 Turn Phases)
**Visual Layout:** Uncluttered perimeter HUD framed in thin dark-slate and burnished brass so **`≥ 85%` of the viewport is pure live pixel battlefield**.

#### A. Persistent Perimeter Widgets
| Semantic ID | Position | Dynamic Content & State |
| :--- | :--- | :--- |
| `hud.banner.turn` | Top Center | Active Wizard portrait + Name + Team Rim tint + current phase label (`YOUR TURN`, `ENEMY TURN`, `RETREAT!`, `RESOLVING...`) |
| `hud.timer.turn` | Top Center (Ring) | Countdown seconds (`20 → 0`); pulses crimson + ticks audibly below `5s` |
| `hud.wind.vane` | Top Center-Right | Animated brass arrow + numeric strength (`-1.0` to `+1.0`, e.g., `→ 0.65`); glows briefly when wind shifts on `TURN_INTRO` |
| `hud.round.counter` | Top Center-Left | `Round 5` + Sudden Death countdown (`Lava Tide in 3!` → pulsing crimson `LAVA TIDE ACTIVE!`) |
| `hud.net.transport` | Top Right | Compact icon pill: `Relay 24ms` (primary cyan) / `P2P 38ms` (fallback amber) / `Local` (slate) / `Syncing...` |
| `btn.hud.pause` | Top Right (`Esc`) | Opens `modal.pause` |
| `hud.dock.wands` | Bottom Center | 4 Wand Cards (`btn.hud.wand.<0..3>`, keys `1`–`4`): displays icon, Cooldown overlay (`CD: 2`), active glow border, and hover cast-chain tooltip (`[Bouncy] → [Flask: Oil]`) |
| `btn.hud.utility` | Bottom Left of Dock (`Q`) | Swift Utility card showing icon, Cooldown overlay, and `USED` dim state after casting this turn |
| `hud.bar.hover` | Bottom Dock | Amber-brass fuel bar (`0..100` Hover Stamina); flashes bright during `RETREAT_PHASE` `+30` emergency refill |
| `hud.toast.callout` | Upper Center (Transient) | Dramatic noir typography banner for highlight events (`SELF-OWN!`, `CONDUCTED!`, `FLOOR GONE!`, `TOAD DUNK!`, `ALCHEMICAL MASTERPIECE!`) |

#### B. Phase-Specific HUD & Diegetic In-World States
| Phase | Active Controls & Visual Overlays | QA Verification Hooks |
| :--- | :--- | :--- |
| **`TURN_INTRO`** | Controls locked (`1.0s`); `hud.banner.turn` slides in; start-of-turn status damage numbers pop above active wizard. | `hud.phase == "turn_intro"` |
| **`ACTION_PHASE`** | Full movement (`A`/`D` walk, `W`/`Space` hover), mouse aim + **diegetic `0.6s` dotted aim arc** (`hud.world.aim_arc`), charge power bar (`Left-Click hold` for lobbed spells or `Click` for instant bolts). Attempting to cast a wand on cooldown shows `badge.hud.cast_warn`. Right-click drag / scroll pans & zooms camera freely. | `hud.phase == "action"`, `hud.aim.angle`, `hud.aim.power`, `hud.selected_wand` |
| **`RETREAT_PHASE`** | Wand dock locks; prominent **`hud.bar.retreat`** (`RETREAT! 3.0s`) pulses top-center with subtle edge speedlines; wizard movement & emergency hover burst active while spell erupts live. | `hud.phase == "retreat"`, `hud.retreat.remaining_ms` |
| **`CHAOS_RESOLUTION`** | All wizard controls locked; `badge.hud.camera_director` shows auto-tracking icon; players can still press `Tab` to view scoreboard/turn order. Runs until quiescence or `8.0s` cap. | `hud.phase == "chaos_resolution"` |
| **`TURN_RESOLVE`** | Cumulative damage summary pops; KO'd wizards drop Tombstone + floating epitaph; Sudden Death step triggers; transitions to next turn or `modal.post_match`. | `hud.phase == "turn_resolve"` |

#### C. Diegetic Per-Wizard World Badges
- `hud.wizard.<id>.hp`: Crisp micro HP bar (`16×3 px` scaled) + numeric delta popups.
- `hud.wizard.<id>.stain`: Single dominant stain icon (`Wet`, `Oiled`, `Burning`, `Corroding`, `Slimed`, `Choking`, `Chilled`, `Shocked`, `Cursed Toad`) with subtle decay ring.
- `hud.wizard.<id>.danger`: Pulsing crimson `!` warning pip when standing on burning `Wood`, `Oiled` near `Fire`, or `Wet` on electrified `Metal`.

#### D. Alchemy Lab Sandbox Extra Bar (`screen.match_hud` when `mode == sandbox`)
- `hud.sandbox.toolbar`: Toggle `No Cooldowns` (`toggle.sandbox.no_cooldowns`), `Live Paint Material` dropdown (`select.sandbox.paint_mat`), `Spawn Dummy Wizard` (`btn.sandbox.spawn_dummy`), `Reset Arena` (`btn.sandbox.reset`), `Open Spellforge` (`btn.sandbox.forge`).

#### E. Compact Touch Controls (`screen.match_hud` when `layout == compact_touch`, `Scope::CompactTouch`)
- Left-thumb movement pad (`Role::Hold`, drives `UiAction::Hold` → `sim::buttons`): `hold.hud.touch.left`, `hold.hud.touch.right`, `hold.hud.touch.hover` (enabled during local `ACTION_PHASE`, `RETREAT_PHASE`, and `Sandbox`; dimmed and disabled off-turn).
- `btn.hud.touch.pass`: Bottom-right 2-tap safety confirm (`Pass` → `Pass?` for `1.8 s` → `Act::EndTurn`, enabled only during local `ACTION_PHASE`).
- `btn.hud.touch.cancel_cast`: Top-center `× Cancel` pill, visible while `HudFacts` reports live slingshot charging (`aim.power > 0`).

---

### 3.9 Global Modals (`modal.pause`, `modal.settings`, `modal.post_match`, Editor Share/Import/Discard)

#### A. `modal.pause` (`Esc` during match)
- `btn.pause.resume` (`Esc`): Closes modal (note: online turn timer continues ticking in multiplayer — clearly indicated by `badge.pause.live_clock`!).
- `btn.pause.controls`: Expands concise Keybinds & Reaction Cheat-Sheet (`panel.pause.cheatsheet`).
- `btn.pause.settings`: Opens `modal.settings`.
- `btn.pause.forfeit`: Opens `modal.confirm_forfeit` (`btn.forfeit.confirm` / `btn.forfeit.cancel`) → forfeits match cleanly and opens `modal.post_match`.

#### B. `modal.settings` (Accessible from Title or Pause)
- **Audio Tab (`tab.settings.audio`):** `slider.settings.master`, `slider.settings.sfx`, `slider.settings.ambience`, `toggle.settings.mute`.
- **Visuals Tab (`tab.settings.video`):** `toggle.settings.bloom` (Emissive Glow), `toggle.settings.rain` (Noir Rain), `toggle.settings.screen_shake` (0% / 50% / 100%), `toggle.settings.film_grain`, `select.settings.scale` (`Integer Crisp` / `Smooth Fit`).
- **Accessibility & Readability Tab (`tab.settings.a11y`):** `select.settings.colorblind` (`Default` / `Deuteranopia` / `Protanopia` / `Tritanopia` — adjusts player rim outlines & acid/oil/flux indicators!), `slider.settings.outline_width` (`1px` / `2px`), `toggle.settings.reduced_flash` (clamps Lightning & explosion flashes).
- **Controls Tab (`tab.settings.controls`):** Displays and allows rebinding Walk, Hover, Wands `1–4`, Swift Utility `Q`, Free-Cam Pan.
- `btn.settings.close` (`Esc`): Persists immediately to local storage and closes.

#### C. `modal.post_match` (Match Summary)
- `readout.post.winner`: Winner portrait, Wizard Name, and victory subtitle (e.g., *"Last Occultist Standing"* or *"Mutual Annihilation — Draw"*).
- `list.post.stats`: Per-wizard table: Survival Time, Total Damage Dealt, Environmental/Chain-Reaction Damage, Self-Damage (comedic highlight!), KOs.
- `badge.post.highlight`: Match Award Card (e.g., **Alchemical Masterpiece:** *78 dmg single chain reaction on Round 4*).
- `btn.post.rematch`: Returns lobby players to `screen.lobby_room` with same settings (or immediately restarts in Local Quick Duel!).
- `btn.post.main_menu`: Returns cleanly to `screen.title`.

#### D. Shared Editor Modals (`modal.share_code`, `modal.import_code`, `modal.confirm_discard`)
Used by `screen.spellforge`, `screen.world_canvas`, and `screen.pixel_wardrobe` for share-code export/import and unsaved/invalid exit confirmation:

| Modal | Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- | :--- |
| `modal.share_code` | `readout.share.code` | Readout | Displays the compressed Spellbook / Map / Skin share code | — |
| `modal.share_code` | `btn.share.copy` | Button | Copies share code to clipboard → `toast.share.copied` | Clipboard denied → selects text for manual copy |
| `modal.share_code` | `btn.share.close` | Button (`Esc`) | Closes `modal.share_code` | — |
| `modal.import_code` | `input.import.code` | TextInput | Paste a compressed Spellbook, Map, or Skin share code | — |
| `modal.import_code` | `btn.import.paste` | Button | Pastes share code from clipboard into `input.import.code` | Clipboard denied → active editor's import error with manual paste hint |
| `modal.import_code` | `btn.import.confirm` | Button (`Enter`) | Validates and imports payload into the active editor | Malformed/invalid payload sets `err.import.invalid_spellbook`, `err.canvas.import_failed`, or `err.wardrobe.import_failed` |
| `modal.import_code` | `btn.import.cancel` | Button (`Esc`) | Closes `modal.import_code` without changes | — |
| `modal.confirm_discard` | `btn.discard.confirm` | Button | Discards unsaved or invalid editor changes and exits | — |
| `modal.confirm_discard` | `btn.discard.cancel` | Button (`Esc`) | Closes modal and keeps the editor open | — |

---

### 3.10 Automated UI-Walking QA Test Suites (Must Pass for Prototype Sign-Off)

Opus's automated UI-walker should run these **6 deterministic traversal suites** on every prototype build (both headless and browser-WASM):

1. **Suite A — Main Menu & Settings Round-Trip:**
   - Boot to `screen.title` → assert all 9 nav nodes visible & enabled → toggle `btn.global.mute` → open `modal.settings` → walk all 4 tabs (`audio`, `video`, `a11y`, `controls`) → toggle colorblind & reduced-flash → close (`Esc`) → assert settings persisted.
2. **Suite B — Lobby Creation, Fly Relay / P2P Fallback Badges & Error Recovery:**
   - Open `modal.lobby_join` → submit empty/malformed 6-char code → assert `err.join.invalid_format` → click `btn.join.p2p_join` → submit malformed invite in `modal.p2p_join` → assert `err.p2p.invalid_invite` → cancel → open `modal.lobby_create` → assert `Public Room` is disabled in `select.create.visibility` → create room (Fly Relay or `btn.create.p2p_host` fallback) → assert `screen.lobby_room` renders `badge.lobby.transport` (`Fly Relay` primary cyan / `P2P Fallback` amber / `Local`) → copy link / generate invite → add Bot → verify `btn.lobby.start_match` enables only when Ready → toggle Ready → start match.
3. **Suite C — Spellforge Assembly, Validation & Live Testbox:**
   - Navigate `screen.title` → `screen.spellforge` → walk all 6 preset tabs (`tab.forge.preset.0..5`) → switch to `tab.forge.custom.0` → attempt to stack modules past 10 pts → assert `err.forge.wand_over_budget` triggers and Save blocks → clear & assemble valid 3-module combo (`Bouncy` + `Flask[Oil]` → `OnImpact` → `SparkBolt`) → fire inside `canvas.forge.testbox` → reset testbox → export code → import malformed string (assert `err.import.invalid_spellbook`) → import valid code → save & return.
4. **Suite D — World Canvas Painter & Map Validator:**
   - Navigate to `screen.world_canvas` → clear canvas → click Save → assert `badge.canvas.validator` fails on spawns & density → paint Stone platform with `toggle.canvas.mirror_x` enabled → place 2 Spawn Pedestals → toggle `btn.canvas.test_physics` (`Space`) for 30 ticks → click `btn.canvas.reset_blueprint` → assert validator passes → save & export share code.
5. **Suite E — Pixel Wardrobe & Anti-Camouflage Check:**
   - Navigate to `screen.pixel_wardrobe` → walk all 4 slots (`hat`, `robe`, `wand`, `tombstone`) → erase robe completely → assert `err.wardrobe.too_transparent` blocks save → select *Plague Alchemist* preset → enter custom epitaph → toggle `toggle.wardrobe.preview_bg` → assert validator passes → save.
6. **Suite F — Full Match HUD 5-Phase Walk & Post-Match:**
   - Launch Local 1v1 Quick Duel (`btn.title.quick_duel`) → assert `TURN_INTRO` → `ACTION_PHASE` → verify `hud.wind.vane`, `hud.bar.hover`, `btn.hud.wand.0..3`, `btn.hud.utility` → cast Swift Utility (`Q`) → verify still in `ACTION_PHASE` → fire Primary Wand `1` → assert immediate transition to `RETREAT_PHASE` (`hud.bar.retreat` visible) → assert `CHAOS_RESOLUTION` settles within `8.0s` → assert `TURN_RESOLVE` → test `modal.pause` (`Esc`) → open `modal.confirm_forfeit` → confirm forfeit → assert `modal.post_match` renders stats & `btn.post.rematch` cleanly returns to lobby/rematch without leaked state!
