# Post-Civilization Runic Artifice — Art Direction, Audio & Complete UI/QA Map
**Project** — **Artificers**
**Parent Specs:** [creative-design.md](./creative-design.md), [world-direction.md](./handoff/world-direction.md), [artificer-spec.md](./handoff/artificer-spec.md), [mobile-spec.md](./handoff/mobile-spec.md), [native-spec.md](./handoff/native-spec.md)  
**Owner:** Creative Lead & Game Designer (Neon)  
**Consumers:** Fable (Technical Architecture & QA Harness), Opus PM & Implementers (Client, UI & Automated UI-Walking QA)  
**Status:** v2.0 Aligned Lock (Post-Civilization Runic Artifice / Pass B `UiQaId`s / 5+2 HUD / `CompactTouch` / Desktop Native / `ACE Music V1 Flash`)

---

## Part I — Aesthetic Anchor: "Post-Civilization Runic Artifice"

### 1.1 Mood & Visual Thesis
> **Weathered post-civilization ruins, salvaged bronze craft, and glowing ancient runes — meeting *Noita*'s merciless every-pixel physics inside the Artificers' Runic Simulator.**

Picture *Noita*'s volatile elemental sandbox meeting *Hyper Light Drifter* / *Tunic*'s luminous carved runes in ancient twilight stonework and *Nausicaä* / *Laputa*'s salvaged bronze-and-copper traveler gear. Every battleground sits inside the **Runic Simulator**, where curious Artificers test unstable 5+2 spellbooks and wildly OP chain reactions without wordy lore dumps.

**Three Non-Negotiable Visual Rules:**
1. **High-Contrast Ruin Readability:** Backgrounds stay dark, atmospheric twilight ruins (`#0B0F17`–`#222E38`, `8–19%` luminance) so foreground physical pixels, glowing chemical hazards, and carved cyan runes pop unmistakably.
2. **Weathered Stone & Salvaged Bronze, Luminous Runes & Alchemy:** Structural solids (`Stone`, `Wood`, `Metal`, `Dirt`) use weathered basalt, salvaged timber, and patinated bronze-iron tones. Active chemical hazards (`Fire`, `Lava`, `Acid`, `Electricity`, `ArcaneFlux`, `HexOoze`, `Brimstone`) and carved ancient runes (`#3EEAD8` cyan / `#F2D086` solar gold) are the **primary light sources**, casting soft emissive bloom across neighboring terrain!
3. **No Flat MS-Paint Blocks:** Even though players paint raw 1-byte `MaterialId` pixels, the client renderer applies deterministic procedural grain, edge beveling, warm rim lighting, wet-edge highlights, and 2D pixel radiance so every player-made arena looks like cohesive handcrafted pixel art.

### 1.2 Master Color Architecture

#### A. UI Chrome & Atmosphere Palette (`content/theme.ron`)
*(Token keys keep their existing `noir.*` RON identifiers for zero Rust key breakage while values shift to Post-Civilization Runic Artifice per [`world-direction.md`](./handoff/world-direction.md) §1.1.)*

| RON Token Key | Hex | Usage in Artificers |
| :--- | :---: | :--- |
| `noir.void` | `#0A0C10` | Deep monolith void, modal backdrop scrim, ink outlines |
| `noir.slate_bg` | `#14181F` | Weathered basalt slab primary panel fill |
| `noir.slate_panel` | `#1C232C` | Simulator console, carved ruin cards, spell slots, drawers |
| `noir.ink_border` | `#303C47` | Patinated iron-slate `1 px` panel seam border |
| `noir.brass` | `#C49A54` | Salvaged artificer bronze frames, instrument trim, wind needle |
| `noir.brass_bright` | `#F2D086` | Charged solar rune-gold (active focus, selected spell & Ultimate accent) |
| `noir.parchment` | `#EDE5D2` | Sun-bleached limestone primary text & crisp headers |
| `noir.ash_text` | `#95A6B3` | Weathered stone-dust secondary labels, cooldown captions & metadata |
| `noir.crimson_wax` | `#D9483B` | Ancient vermilion (HP damage, self-damage, Ultimate flare, danger CTA) |
| `noir.sigil_cyan` | `#3EEAD8` | **Living ancient rune cyan** (signature Simulator glow, P1 accent, Fly Relay healthy) |
| `noir.acid_ok` | `#8CE854` | Alchemical emerald-acid (ready state, validator pass, valid drop target) |
| `noir.amber_warn` | `#F5AD3B` | Molten amber (P2 accent, P2P fallback badge, Retreat urgency & warnings) |

- **Typography (`content/theme.ron`):** `PixelifySans-Variable.ttf` for crisp UI body/captions; `Jacquard12-Regular.ttf` for display headers until a visually verified carved geometric pixel display font pass runs.
- **Small figures.** In text through 20 logical px, draw the narrow numbers, percent and slash from `ui_view/digits`. Use the matching S before a digit in labels like S5. Health readings and the turn timer use bold figures where their slot has at least 20 logical px. Content-sized slots keep that weight when the number gets shorter and still fits. The heading face keeps its own figures from 16 physical px. Leave the separate three-by-five damage and fuse sprites alone. Preserve all text advances, line breaks and touch bounds.

#### B. Physical Material Pixel Ramps (28 IDs — Base + Dither Grain + Emissive)
Each material hashes `(x, y)` (or carries a 2-bit visual variant) across a 3-tone ramp so solid masses have tactile pixel grain:

| ID | Material | Base Ramp (Dark → Mid → Highlight) | Emissive Glow | Shader / Visual Signature |
| :-: | :--- | :--- | :---: | :--- |
| `0` | `Air` | Transparent (shows twilight ruins sky/mist) | None | Subtle cyan rune-dust motes & calm ruined-world mist |
| `1` | `Bedrock` | `#0F0D15` / `#181422` / `#262036` | None | Deep carved monolith obsidian with faint geometric runes |
| `2` | `Stone` | `#2B2E3B` / `#3B3F50` / `#52586E` | None | Weathered ruin masonry; crisp `1 px` top highlight |
| `3` | `Dirt` | `#362820` / `#4A372B` / `#614A3B` | None | Warm ruined-world soil grain with pebble flecks |
| `4` | `Wood` | `#472D1C` / `#634028` / `#805536` | None | Horizontal salvaged timber grain; chars to `#1D1816` as it burns |
| `5` | `Metal` | `#3C4148` / `#5A5E63` / `#8A7B64` | None | Salvaged iron-bronze sheen; specular edge glints |
| `6` | `Ice` | `#5F8FA8` / `#8CC2DC` / `#CFEFFA` | Soft `#6ED4F5` (15%) | Semi-translucent diagonal glint streaks |
| `7` | `Crystal` | `#7A528F` / `#BA8CE0` / `#F3E6FF` | Soft `#D99BFF` (30%) | Sharp specular facets; flashes bright white on beam reflection |
| `8` | `BouncyShroom` | `#235252` / `#369188` / `#D658A4` | Soft `#4AE3C6` (25%) | Bioluminescent ruin-fungus cap spots; squashes on bounce |
| `9` | `Sand` | `#7A6648` / `#9E865F` / `#BFA67A` | None | Fine speckled limestone silt & ruin dust |
| `10` | `Gunpowder` | `#383338` / `#564F50` / `#7D7470` + `#A8773F` | None | Charcoal-nitrate grains peppered with brass specks, so the powder shows on a dark wall |
| `11` | `Ember` | `#B83214` / `#F06418` / `#FFD059` | `#FF6A1A` (75%) | Flickering hot cinder pulse |
| `12` | `Snow` | `#A6B4C7` / `#CFDCEB` / `#F2F7FC` | None | Cool twilight drift tint |
| `13` | `Brimstone` | `#8C7719` / `#C9B022` / `#F5DF4D` | `#E8D438` (35%) | Sulfurous crystalline crumble; faint yellow haze |
| `14` | `Ash` | `#444752` / `#5D616E` / `#7C808F` | None | Soft soot powder |
| `15` | `Water` | `#1A3B5C` / `#285D8A` / `#5BA4CF` | None | Translucent `78%` alpha; bright `1 px` surface meniscus |
| `16` | `Oil` | `#2D2148` / `#533C86` / `#9A6FD6` | None | Slick iridescent-violet specular shimmer on top row |
| `17` | `Acid` | `#3A8C18` / `#6CE026` / `#C7FF66` | `#80FF33` (85%) | Rising surface bubbles; virulent green bounce light |
| `18` | `Lava` | `#A31B0B` / `#E84C14` / `#FFBF36` | `#FF5514` (100%) | Slow crust ripples; intense molten under-glow |
| `19` | `Slime` | `#3B6B2E` / `#649E3C` / `#A862C9` | `#7BE048` (40%) | Thick viscous chartreuse-violet marbling |
| `20` | `ArcaneFlux` | `#2B6CB8` / `#3EEAD8` / `#D658FF` | `#5CF2FF` (90%) | Shimmering cyan-magenta runic static |
| `21` | `HexOoze` | `#7A1F5C` / `#C93898` / `#FF85D4` | `#F542B3` (80%) | Bubbling hot-pink runic brew glow |
| `22` | `Smoke` | `#1E2029` / `#2E3240` / `#43485C` | None | Soft translucent wisps (`55%` alpha) |
| `23` | `Steam` | `#8896AB` / `#B8C7DB` / `#E3EEFA` | None | Translucent rising mist (`50%` alpha) |
| `24` | `ToxicGas` | `#244F27` / `#43943E` / `#8CE063` | `#5EDB4F` (45%) | Drifting emerald vapor (`60%` alpha) |
| `25` | `OilVapor` | `#473620` / `#7A5C32` / `#B88C4B` | None | Faint shimmering amber fumes (`35%` alpha) |
| `26` | `Fire` | `#CC2914` / `#FF771A` / `#FFF07A` | `#FF8C24` (100%) | High-frequency upward flicker + warm light halo |
| `27` | `Electricity` | `#2EA8FF` / `#99F0FF` / `#FFFFFF` | `#7DF2FF` (100%) | Blinding white-cyan jagged arc + 1-frame bloom flash |

### 1.3 Shader, Lighting, Simulator Framing & Runic Glyphs (`content/render.ron`)
All rendering runs on WebGL2 / WebGPU in Bevy WASM and Vulkan/Metal/DX12 on Desktop Native using a crisp nearest-sampled offscreen sim buffer + soft bloom composite:
1. **Parallax Post-Civilization Twilight Ruins Backdrop (`backdrop.rs`):**
   - Sky gradient: `zenith: "#0B0F17"`, `mid: "#151E28"`, `horizon: "#222E38"` (`8–19%` luminance).
   - Silhouettes: **broken ancient monoliths, colossal weathered arches, leaning obelisks**, faint drifting `#3EEAD8` cyan rune-dust motes, and calm ruined-world mist (`rain.color: "#88A0AD"`, `rain.density: 28`, masked beneath solid roofs).
2. **Diegetic Runic Simulator Aperture Border:**
   - Outer playable arena edge framed by a subtle `2 px` basalt edge + **`#3EEAD8` (`40%` alpha) glowing corner rune brackets** and tiny cardinal calibration notches — communicating *"inside the Artificers' Runic Simulator"* without cluttering any interior pixel.
3. **Procedural Terrain Auto-Shading & 2D Emissive Bloom:**
   - Exposed top edge (`+18%` rim; `warm_rim` tint `#F2D086` on `[Wood, Dirt]`), exposed bottom under-shadow (`-22%`), inner tunnel occlusion (`≥ 3 px` deep, `-10%`), wet sheen beside `Water`/`Oil`.
   - `1/4`-resolution emissive radiance pass (`Fire`, `Lava`, `Acid`, `Electricity`, `ArcaneFlux`, `HexOoze`, spell projectiles, Focus tips) with 2-pass separable Gaussian blur and `6–12 Hz` living flicker; subtle radial vignette (`18%` max) + optional film grain toggle.
4. **Procedural Pixel Rune Glyphs & Cast Rune Ring (100% Original 1-Bit Bitmaps):**
   - Every Rune (`content/modules.ron` `0..=25`+) carries an original geometric carved pixel glyph: **`7×7`** for Standard Runes (`#3EEAD8` cyan Delivery, `#F5AD3B` amber Trigger, `#F2D086` solar gold Modifier) and **`9×9` double-stroke `#FFD059` gold / `#D9483B` vermilion + crown frame** for Apex Runes (`20..=25`).
   - Occupied Spellcraft cast-chain slots link via a `2 px` glowing runic circuit line (`#3EEAD8` Standard, `#FFD059` Ultimate).
   - On `SimEvent::Cast`, a crisp `250 ms` glowing pixel rune ring (`16×16` element-tinted Standard; `24×24` double gold-vermilion halo on Ultimate slots `5..=6`) flares at the Artificer's Focus tip.

### 1.4 Character & Prop Pixel Anatomy (`16 × 20` Artificer Silhouettes)
- **4 Starter Artificer Archetypes (Pixel Wardrobe):**
  1. **Wayfarer** — wide-brimmed nomad hood, weathered traveler cloak, salvaged bronze lantern Focus, cyan rune scarf.
  2. **Scribe** — pale ceramic dust-mask, reagent hip vial, rune satchel, glass alembic Focus.
  3. **Forger** — heavy bronze-trimmed hood, glowing ember collar, salvaged forge-rod Focus.
  4. **Seer** — weathered mantle, glowing vermilion rune seal, brass monocle, relic astrolabe Focus.
- **The Cursed Toad (`HexOoze` Polymorph):** `10 × 10` grumpy swamp toad with bright sulfur eyes and a tiny magenta rune hovering overhead.
- **Anti-Camouflage Enforcement:** Mandatory `1 px` crisp **Player Rim Outline** tinted to Player Color (`#3EEAD8`, `#F5AD3B`, `#E85D75`, `#8CE854`, `#C084FC`, `#F8FAFC`; expanding to **12 hues × 4 pip shapes** for uncapped rooms per `seats-and-keys-spec.md`).

---

## Part II — Sound Design & Locked Soundtrack Spec (`ACE Music V1 Flash`)

### 2.1 Hybrid Audio Architecture (Procedural SFX + `ACE Music V1 Flash` Soundtrack)
- **Dual-Layer Design:** Artificers pairs **bundled instrumental soundtrack tracks generated by `ACE Music V1 Flash`** with a **real-time procedural SFX engine** (`content/audio.ron`), keeping combat reactions instantaneous and velocity/intensity-responsive while giving every mode a rich, cohesive musical identity.
- **Web (`crates/client/src/audio.js`):** WebAudio API procedural synth + cellar convolution tail + lazy-fetched `.m4a` (`80 kbps` AAC) music playback with automatic procedural/ambient fallback while loading. Autoplay unlock listens to `['pointerdown', 'pointerup', 'keydown', 'touchstart', 'touchend', 'mousedown', 'click']` and resumes cleanly on `visibilitychange → visible` (iOS Safari safe).
- **Desktop Native (`audio::synth` + `bevy_audio`/rodio, `native-spec.md` §3):** Bevy-free deterministic Rust synth executing `content/audio.ron` on the audio thread (zero allocation/lock/panic) + embedded **OGG Vorbis** (`.ogg`, `lewton` MIT/Apache-2.0 — no MPL AAC natively). **Mandatory speaker safety (`AGENTS.md` Rule 4):** `--no-audio`, `ARTIFICERS_NO_AUDIO=1` (exported by both flake dev shells and all scripts), `--headless`, `--bench`, and test builds skip adding the audio output plugin entirely.
- **Voice Budgeting, Spatialization & Mix Buses:** Aggregated frame audio telemetry (`fire_intensity`, `acid_sizzle_count`, `explosion_events[]`, `lightning_arcs[]`), stereo horizontal pan `[-0.85, +0.85]`, and 3 independent mix buses (`Master`, `SFX`, `Music & Ambience`) plus global `M` mute toggle.

- **Element sounds (recorded clips):** `content/element-sounds.ron` gives each element its own clips, and the director combines the clips of
  the elements that touch. The simulation reports each contact and each liquid that falls or lands. The amount of material sets the size of the sound.
  Browser files are in `web/sfx/` and native files are in `crates/client/assets/sfx/`. The patches in section 2.2 play until the clips are ready.
  See the [design](superpowers/specs/2026-12-22-element-sound-composition-design.md) and the [credits](../web/sfx/CREDITS.md).

### 2.2 Material & Reaction Foley Palette (Procedural SFX — Preserved)
| Event / Material | Acoustic Character | Procedural Synthesis Recipe | Voice Rule |
| :--- | :--- | :--- | :--- |
| **Fire Crackle (Continuous)** | Warm hearth rumble + crisp ember snaps | Lowpass brown noise (`180 Hz`) + stochastic highpass clicks (`2.4–5 kHz`) scaled by `fire_intensity` | 1 stereo bus |
| **Acid Corrosion Sizzle** | Nasty wet chemical hiss | Bandpass white noise (`1.8–4.2 kHz`, Q=3) + `18 Hz` bubble-pop AM modulation | 1 stereo bus |
| **Water-on-Lava Quench** | Dramatic steam *PSSSSSH!* + stone crack | Sweeping highpass pink noise (`4 kHz → 900 Hz`, `0.6 s`) + low thud (`110 Hz`) | Max 3 concurrent |
| **Gunpowder Detonation** | Deep chesty *BOOM* + falling grit | Sub-sine pitch drop (`130 → 32 Hz`, `0.35 s`) + distorted noise burst + rubble patter | Max 4; duck music `-6 dB` |
| **Fuel-Air Gas Flash** | Sharp vacuum *THOOM-WHOOSH!* | Reverse-envelope noise swell (`80 ms`) into low-mid slam (`95 → 28 Hz`) | Max 2 |
| **Electricity / Lightning** | Violent *CRACK-BZZZT!* | Sawtooth + bitcrushed noise burst (`60 ms`) + `120 Hz` buzz tail (`0.25 s`) | Max 3 |
| **Alchemical Flask Shatter** | Crisp glass + wet liquid glug | 4 inharmonic high partials (`2.8, 3.7, 5.1, 6.4 kHz`, `90 ms`) + bandpass liquid *bloop* | Max 4 |
| **Crystal Shatter / Reflect** | Shimmering chime | Pure FM bell ping (`1.4 kHz` + `2.76×` mod) on reflect; cascading glassy ticks on shatter | Max 4 |
| **BouncyShroom Bounce** | Hollow rubber-fungus *BWOMP!* | Pitch-bent triangle (`140 → 310 → 190 Hz`, `0.18 s`) with short slap-back | Max 4 |
| **Slime + Flux Detonation** | Wet arcane *SQUELCH-BWAAAM!* | Resonant lowpass sweep + dissonant tritone synth stab + sub drop | Max 2 |
| **HexOoze Polymorph** | Runic *POOF* + grumpy toad croak | Pink noise puff + granular sawtooth croak (`160 → 120 Hz`, `22 Hz` flutter) | Max 2 |
| **ArcaneFlux Warp** | Hollow vacuum *VWIP-POP!* | Fast upward/downward sine sweep (`900 → 220 → 1400 Hz`, `0.15 s`) + airy reverb | Max 3 |

A bolt travelling through conducting mist lights the connected cloud from the point of contact. Only cells reached by the simulation conduct. The last 30 steps of strikes survive a short freeze. All active branches share 256 cells and draw at most 768 quads on phones or 1,280 on desktop. The brightest branches reach the edges in 160 ms and the glow dies out within 460 ms. With reduced flashing, soft cyan filaments travel across the mist in 360 ms, rise gently and fade without a bright pulse. The `cloud_discharge` patch in `content/audio.ron` layers a short crack over a low, delayed rumble. It uses the SFX bus and a single voice. The practice cavern in the editor stays silent. Original visuals and procedural sound by GPT-6.3 Astra, MIT OR Apache-2.0.

### 2.3 Combat, Movement & UI Foley (Procedural SFX — Preserved & Extended)
| Event | Sound Identity | Synthesis Notes |
| :--- | :--- | :--- |
| **Artificer Footsteps** | Material-aware taps (stone, hollow wood, snow crunch, water splash) | `30 ms` filtered noise bursts tuned to the `MaterialId` under hitbox |
| **Runic Hover Boots** | Whispering jet hiss + soft crystalline hum | Bandpass air rush (`900 Hz`) + soft `220 Hz` detuned triangle pitching down as fuel drops |
| **Spell Cast (Standard)** | Snappy runic discharge *thwip* | Layered by primary Delivery rune (spark snap, hollow mortar *THUNK*, spray hiss) |
| **`ultimate_cast`** | Charged ancient monolith chord + crackling arc + crystalline ring | `priority: 95`, ducks music/ambience for `400 ms` (`world-direction.md` §4.3) |
| **`anvil_strike`** | Resonant salvaged-bronze hammer ring + spark hiss | Fired on Rune edit / save in the Spellcraft Anvil scene (`items-spec.md` §5) |
| **`respawn_beam`** | Rising shimmering cyan rune teleport chime | `0.35 s` harmonic sweep on pick-anywhere respawn (`lives-spec.md` §6) |
| **Retreat Phase Start** | Ticking brass escapement + hurried pulse | Accelerates in final `1.0 s` |
| **Artificer KO & Tombstone** | Deep monolith bass bell + stone *THUD* | Minor bell (`D2 + A2 + F3`, `2.2 s`) + granite drop impact |
| **UI Hover / Click / Page** | Carved stone-and-crystal rune chimes | Resonant bandpass ping + tactile bronze click (`world-direction.md` §4.3) |
| **UI Error / Over Budget** | Dull muted iron clank | Low dissonant minor-second knock (`145 + 154 Hz`, `90 ms`) |
| **Sudden Death Trigger** | Distant rumble + low bronze horn | Filtered low noise + ominous low-fifth drone (`D1 + A1`) |

### 2.4 Soundtrack

A co-developer composed the Lab, editor, lobby, Practice, battle, victory and defeat pieces.
Seven ACE Music V1 Flash tracks stay in the reserve slots `match_reserve`,
`sudden_death_reserve` and `exploration_reserve`. The game does not play them now.
The browser loads Ogg Opus for the original pieces and M4A for the remaining tracks.
The target loudness is −18 LUFS. The lobby uses a 0.6 gain trim. The prompts,
source files and distribution terms are in `web/music/CREDITS.md`.
The direction is warm and playful, with acoustic percussion, analog synth pads
and runic arpeggios. Procedural effects and ambient sounds remain separate.

#### Battle music layers

Whispering Lake Canopy is the default on all maps. The manifest object `match_by_map` gives a map its
own track. Crucible of the Ancients plays on Volcanic Forge. Bell Tower Foundry plays on The Belltower Foundry. See the [music guide](music-guide.md). Whispering Lake Canopy has three layers that loop in synchronization. The state
of the match selects the layers:

| Intensity | When | Layers |
| :--- | :--- | :--- |
| `Calm` | Turn-based play, when it is not the turn of the local player | calm, muffled by a low-pass filter |
| `Active` | The turn of the local player, or a Live Trial | calm + active |
| `Critical` | The local player has 25% health or less, or sudden death started | calm + active + critical |

A layer increases in 1.5 s and decreases in 2.5 s. The manifest field `layer_mode` selects
`additive` layers or `exclusive` full mixes. The native build does not play recorded music. The design is in
`docs/superpowers/specs/2026-12-21-layered-battle-music-design.md`.

#### Practice crossfade

When the player enters or leaves Practice, the two tracks crossfade together in 2.5 s. The
curve is smooth, and the total power stays constant. All other track changes use a linear
crossfade of 1.2 s.

#### Soundtrack slots

The lobby cue starts on room setup or direct room entry, continues through the ready
room, and yields to the match cue on start. Cancelling or leaving restores the Lab cue.
Result stingers play once, then stay silent until the player leaves the results screen.

| # | Slot ID | Form | Where It Plays | Musical Vibe |
| :-: | :--- | :---: | :--- | :--- |
| 1 | **`menu`** | Loop (~101 s) | Artificer Lab | Moonlit Tower |
| 2 | **`match`** | Layered loop (~103 s) | Active PvP & Bot Matches, including Sudden Death | Whispering Lake Canopy |
| 3 | **`match_reserve`**, **`sudden_death_reserve`** | Loops (~96–150 s) | Only on maps that `match_by_map` names | Crucible of the Ancients, Bell Tower Foundry, and ACE combat and sudden death tracks for later use |
| 4 | **`victory`** | One-shot (20 s) | Post-match victory | Ancient Ruin Triumph |
| 5 | **`defeat`** | One-shot (20 s) | Post-match defeat or draw | Hollow Brass Dusk |
| 6 | **`crafting`** | Seamless loop (~60 s) | Spellcraft, Item Anvil, World Canvas & Wardrobe | Focused, warm, playful-mysterious workshop tinkering groove |
| 7 | **`exploration`** | Loop (~167 s) | Practice (Sandbox) | Sandbox Practice Zone |
| 8 | **`lobby`** | Loop (160 s) | Quick Duel, Create/Join Room, P2P setup and waiting rooms | Match Lobby Tension |

---

## Part III — Exhaustive UI Map & Automated UI-Walking QA Contract (Pass B Aligned)

### 3.1 Automated UI-Walking QA Architecture & `artificers.*` Identifiers
Every interactive screen, tab, modal, button, input, hold pad, and HUD state exposes a deterministic **UI QA Contract** with **zero aliases** (Pass B rename per `artificer-spec.md` §7 & §12):

1. **Semantic Component IDs (`UiQaId`):** Exact dot-delimited IDs (`screen.spellcraft`, `btn.hud.spell.0..6`, `card.craft.rune.*`, `slot.craft.rune.*`, `hud.artificer.<idx>.*`, `btn.craft.clear_spell`). No legacy `wand`, `wizard`, or `forge` IDs remain in the Pass B registry.
2. **Bridge, DOM & Storage Names (`artificer-spec.md` §12):**
   - QA bridge: **`window.__artificers_ui`** (WASM) / `UiSnapshot` struct (headless Rust) carrying `active_screen`, `open_modals`, `layout` (`desktop` | `compact_touch`), and `visible_nodes`.
   - DOM shell elements (outside `UiQaId` registry; asserted by DOM selector): **`canvas#artificers`**, **`#artificers-portrait-gate`**, **`#artificers-kb-bar`**, and `data-qa="overlay.shell.context_lost"`.
   - **Browser storage** uses IndexedDB database `artificers` with `profile.v1` and `profile.rev` in `kv`. Existing local storage keeps seat tokens and device preferences separate. Match replays have an explicit file export.
3. **Layout Modes & Scopes (`mobile-spec.md` §7.1):**
   - `LayoutMode::{Desktop, CompactTouch}`, `Scope::{Both, Desktop, CompactTouch}`, `Role::Hold` (`UiAction::Hold { id, down }`), and `MIN_TOUCH_TARGET = 44` CSS px enforced by `UI-8` in `CompactTouch`.
   - `UI-2` coverage is checked per layout against `Scope` (`Both + Desktop` on Desktop; `Both + CompactTouch` on Mobile); `UI-7` (headless equals browser) holds per layout.
4. **Zero Silent Failures:** Every blocked action populates a deterministic visible `err.*` or `badge.*` node.

### 3.2 Global Navigation & Modal State Machine
```mermaid
flowchart TD
    TITLE["screen.title<br/>(Artificer Lab)"]
    QUICK["screen.lobby_room<br/>(Quick Duel / Auto-Match)"]
    CREATE["modal.lobby_create<br/>(Create Room)"]
    JOIN["modal.lobby_join<br/>(Join Room)"]
    LOBBY["screen.lobby_room<br/>(Match Setup & Ready Room)"]
    CRAFT["screen.spellcraft<br/>(Seven Spells, Runes & Items)"]
    CANVAS["screen.world_canvas<br/>(World Canvas Level Painter)"]
    WARDROBE["screen.pixel_wardrobe<br/>(Artificer & Focus Wardrobe)"]
    SANDBOX["screen.match_hud<br/>(Trial Lab Sandbox)"]
    MATCH["screen.match_hud<br/>(Live Match — Turn-Based / Live / WeGo)"]
    PAUSE["modal.pause<br/>(Pause / Forfeit / Settings / Quit)"]
    SETTINGS["modal.settings<br/>(Audio / Video / A11y / Controls / Profile)"]
    POST["modal.post_match<br/>(Summary / Cast Log / Rematch)"]

    TITLE -->|"Portal"| SIMULATOR["Runic Simulator"]
    SIMULATOR -->|"Quick Duel"| QUICK
    SIMULATOR -->|"Create Room"| CREATE --> LOBBY
    SIMULATOR -->|"Join Room"| JOIN --> LOBBY
    TITLE -->|"Spellcraft"| CRAFT
    TITLE -->|"World Canvas"| CANVAS
    TITLE -->|"Wardrobe"| WARDROBE
    SIMULATOR -->|"Practice"| SANDBOX
    SIMULATOR -->|"Lab options"| OPTIONS["Lab options"]
    TITLE -->|"Escape"| OPTIONS
    OPTIONS -->|"Settings / Profile"| SETTINGS

    LOBBY -->|"Edit Spellbook"| CRAFT
    LOBBY -->|"Edit Artificer"| WARDROBE
    LOBBY -->|"Start Match"| MATCH
    QUICK -->|"Launch"| MATCH

    MATCH -->|"Esc"| PAUSE
    PAUSE -->|"Settings"| SETTINGS
    PAUSE -->|"Forfeit Confirmed"| POST
    MATCH -->|"Win / Draw"| POST
    POST -->|"Rematch"| LOBBY
    POST -->|"Exit Simulator / Main Menu"| TITLE
    SANDBOX -->|"Esc -> Exit"| TITLE
    CRAFT -->|"Save & Back"| TITLE
    CANVAS -->|"Exit"| TITLE
    WARDROBE -->|"Save & Back"| TITLE
```

---

### 3.3 Screen 1 — Artificer Lab (`screen.title`)

The walkable workshop takes the place of the old home menu. The QA bridge
keeps the original screen and launch IDs. The player starts beside the
Simulator. A and D move, W jumps and then hovers while held, and E uses a station within 32 cells.
A tap or click anywhere on the station also opens it. Hold and release to
cast into the sand pit. The four physical stations are the only permanent actions on
the floor. Nothing floats above them. Use `?lab=ui` to exercise the illustrated
fallback independently of the world renderer.

The room uses [original pixel art](../crates/client/src/hub/art.rs) and
the bundled menu music. Practice uses the exploration playlist. Editing
a spell or outfit never equips an unsaved draft.

| Semantic ID (`UiQaId`) | Role | Shortcut | Action / Transition | Edge / Error State |
| :--- | :--- | :---: | :--- | :--- |
| `station.hub.simulator`, `btn.hub.simulator` | Buttons | E at portal | `modal.hub_simulator` offers Quick Duel, Practice, room creation and joining, Party, Replays and Lab options | `readout.sim.loadout` identifies the practice book |
| `station.hub.crafting`, `station.hub.customize`, `station.hub.worlds` | Buttons | E nearby | Runic Anvil, Arcane Mirror and World Table open the three editors | Direct tap also works at a distance |
| `station.hub.practice` | Button | `L`, or walk through | The doorway on the right leads to Practice | Direct tap also works at a distance |
| `btn.feedback.open` | Button | F8 | Private feedback from Lab options, pause or the result screen. Editors also accept F8 outside a text field. | Keep the draft in the browser form. Only Send transmits it. |
| `btn.hub.menu` | Button | Esc | Lab options opens from the Simulator or Escape with sound, station shortcuts, Settings, Profile and `btn.hub.reset_lab` | Refreshes the workshop without changing saved data |
| `btn.hub.back` | Button | Esc | Returns from either panel | No room created |
| `btn.title.quick_duel` | Button (Primary) | `Enter` inside the Simulator | Starts a Quick Duel. A solo player faces a bot. | Always available offline |
| `btn.title.create_room` | Button | `C` | Opens `modal.lobby_create` (Fly Relay) | On Native: checks `<origin>/version.json` first (`modal.version_mismatch` on skew) |
| `btn.title.join_room` | Button | `J` | Opens `modal.lobby_join` (6-char room code or `?room=` link; browser P2P fallback) | Same Native version check |
| `btn.title.spellcraft` | Button | `F` | Navigates to `screen.spellcraft` | Always available offline |
| `btn.title.world_canvas` | Button | `B` | Navigates to `screen.world_canvas` (`panel.mobile.editor_gate` on `CompactTouch`) | Always available offline |
| `btn.title.wardrobe` | Button | `P` | Navigates to `screen.pixel_wardrobe` (`panel.mobile.editor_gate` on `CompactTouch`) | Always available offline |
| `btn.title.sandbox` | Button | `L` | Enters real-time **Practice** from the Simulator | Always available offline |
| `btn.title.settings` | Button | `,` | Opens `modal.settings` | — |
| `btn.title.quit` | Button (Native only) | — | Flushes pending writes and exits desktop app (`native-spec.md` §6; absent on Web) | — |
| `btn.global.mute` | Toggle | `M` | Toggles global audio mute across all screens | Updates `muted` / `unmuted` |
| `badge.title.profile_preview` | Button / Readout | — | The floor shows the name or a save warning. Choose Profile inside Lab options to open `modal.settings` on `tab.settings.profile` on either layout. | — |

---

### 3.4 Screen 2 — Multiplayer and Match Setup (`screen.lobby_room`)

#### A. `modal.lobby_create` & `modal.lobby_join`
| Modal | Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- | :--- |
| `modal.lobby_create` | `input.create.player_name` | TextInput | 1–16 char Artificer display name (defaults to `Artificer-XXXX`) | Empty → `err.create.empty_name` |
| `modal.lobby_create` | `select.create.visibility` | Select | `Private (Code Only)` selected; `Public Room` disabled in v1 | — |
| `modal.lobby_create` | `select.create.mode` | Select | `Quick Duel (1v1)` / `Squad Skirmish` / `Arcane Party (FFA)` | — |
| `modal.lobby_create` | `btn.create.confirm` | Button | Allocates **Fly Relay (WebSocket)** room → `screen.lobby_room` | Timeout/5xx → `err.create.server_failed` + Retry |
| `modal.lobby_create` | `btn.create.p2p_host` | Button (Web only) | Starts **Serverless P2P Fallback (WebRTC)** (`modal.p2p_host`). **Hidden since 2027-01-01** (`P2P_HOST_OFFERED` in `crates/ui/src/model/mod.rs`), with the advice to use it and its warning on phones; absent on Native (`native-spec.md` §5.2) | — |
| `modal.lobby_create` | `btn.create.cancel` | Button (`Esc`) | Closes modal → `screen.title` | — |
| `modal.lobby_join` | `input.join.room_code` | TextInput | 6-char Fly Relay code (auto-uppercase; extracts `?room=` links) | Invalid format → `err.join.invalid_format`; P2P code pasted on Native → `err.join.p2p_browser_only` |
| `modal.lobby_join` | `btn.join.paste_code` | Button | Pastes room code or URL from clipboard | Clipboard denied → hint |
| `modal.lobby_join` | `input.join.player_name` | TextInput | 1–16 char display name | Empty → `err.join.empty_name` |
| `modal.lobby_join` | `btn.join.confirm` | Button (`Enter`) | Connects via Fly Relay → `screen.lobby_room` | `err.join.not_found`, `err.join.room_full`, `err.join.in_progress` |
| `modal.lobby_join` | `btn.join.p2p_join` | Button (Web only) | Opens `modal.p2p_join`; absent on Native | — |
| `modal.lobby_join` | `btn.join.cancel` | Button (`Esc`) | Closes modal → `screen.title` | — |

**An outdated page** (the relay refused it for its version) keeps `toast.lobby.outdated` in the Lab until it is reloaded, in the browser with `btn.page.reload` beside it. Until then Watch, the party's countdown and room button are gone, and `btn.create.confirm` and `btn.join.confirm` are off with the reason in their window (the desktop game has nothing to reload and may try again). Practice alone, a local Quick Duel and direct connections stay. If a relay room lets the page in after all, everything returns.

**A game in another tab:** while the browser stores a seat that this page is not in, the Lab shows `panel.seat.open` ("You have a game open") with `btn.seat.return` ("Play here") in the place of the party's banner. The button takes the seat from a tab that plays in it, or returns to it if none does, and is off until the page is back. If that fails, `toast.lobby.host_left` says why. A party's countdown and an outdated page come first, and a member whose party has a match to watch finds `btn.party.watch` beside it. The line goes with the stored seat. The tab that plays hears of it through its Web Lock and stays out; a browser without Web Locks shows no line.

#### B. `modal.p2p_host` & `modal.p2p_join` (Web-Only WebRTC Fallback; Codes `arp1-invite-…` / `arp1-answer-…`)
Carries amber privacy subtitle (`"Share P2P codes only with people you trust — codes and direct play reveal your IP address."`), plus on `CompactTouch` an amber hint noting Relay is recommended on phones. Uses `btn.p2p.generate_invite`, `readout.p2p.invite_link`, `btn.p2p.copy_invite` (`toast.p2p.invite_copied`), `input.p2p.answer_code`, `btn.p2p.paste_answer`, `btn.p2p.accept_answer`, `btn.p2p.close`, `input.p2p.invite_code`, `btn.p2p.paste_invite`, `btn.p2p.generate_answer`, `readout.p2p.answer_code`, `btn.p2p.copy_answer` (`toast.p2p.answer_copied`), `badge.p2p.handshake_state`, `btn.p2p.cancel`, and errors `err.p2p.invalid_invite`, `err.p2p.invalid_answer`, `err.p2p.ice_failed`. On phones an error stands between the codes and the buttons and never scrolls away, as in Create Room and Join Room.

#### C. `screen.lobby_room` (Pre-Match Staging Room)
| Semantic ID | Role | Action / Transition | Edge / Error State |
| :--- | :--- | :--- | :--- |
| `badge.lobby.room_code` | Readout | Displays 6-char Fly Relay code, `P2P HOST`, or `LOCAL` | — |
| `btn.lobby.copy_link` | Button | Relay: invokes `navigator.share` on `CompactTouch` or copies `?room=XXXXXX` (`toast.lobby.copied`); P2P Host: opens `modal.p2p_host` | Fallback selects text for manual copy |
| `badge.lobby.transport` | Status Pill | `Fly Relay (WebSocket)` (cyan), `P2P Fallback (WebRTC)` (amber), `Local Simulation` (slate), or `Reconnecting...` (vermilion) | Native also shows `badge.lobby.native_online_note` |
| `badge.lobby.guidance` | Info Banner | Non-blocking guidance for player count vs map suggestion (`S 2–4 / M 4–8 / L 7–14`), Turn-Based `≥ 7` seats, P2P `> 6` seats, `CompactTouch ≥ 10` seats, or P2P Simultaneous host-trust caveat (`seats-and-keys-spec.md` §1.4) | Never blocks `Start Match` |
| `list.lobby.players` | Scrollable List | Uncapped seats (up to 32-seat relay ceiling; local player pinned): Artificer miniature, Name, Team Color (`btn.lobby.team.<idx>`), Spellbook (`select.lobby.spellbook.<idx>`), Ready (`badge.lobby.ready.<idx>`), Kick (`btn.lobby.kick.<idx>`), LLM claim token (`readout.lobby.llm_token.<idx>`, `btn.lobby.copy_llm_token.<idx>`) | Disconnected peer shows `badge.lobby.peer_dropped` / Away during `120 s` grace |
| `btn.lobby.add_bot` | Button (Host) | Adds `Easy Bot` / `Tactical Bot` / `LLM Harness Slot` (LLM slots refused in Live Trial) | Disabled at relay ceiling |
| `readout.lobby.opening` | Readout | The local starter’s attack, construction and breach, or Gas, Mist and Bolt for Zephyr. Custom books show all seven shortcuts. For a known duel arena with its expected gravity and wind, the attack suggests an elevation and power. “Step in” means a short move toward the centre first. | Folds away as the roster grows. Custom terrain, changed physics and other modes show general advice. |
| `panel.lobby.arena` | Panel | Selected terrain, spawn points, map tier, dimensions and suggested players. A heavier map gives phone guidance. | Collapses for Match Rules. Guests see custom terrain only after the selected map is received and validated. The guidance never disables Start. |
| `select.lobby.map` | Select (Host) | Starter arenas or saved `World Canvas` maps (displays size `S/M/L` & suggested players) | Broadcasts custom map blob (`badge.lobby.map_syncing`) |
| `select.lobby.play_style` | Select (Host) | `Turn-Based` / `Live Trial` / `Simultaneous` (`live-and-wego-spec.md` §0) | — |
| `btn.lobby.toggle_rules` | Toggle | Expands/collapses `Match Rules ▸` drawer (collapsed by default with live 1-line summary e.g. `4 Lives · 20s · 3s · Lava Rd 10`) | — |
| `select.lobby.lives` | Select (Host) | `1 (Classic)` / `2` / `4 (Default)` / `6` (`lives-spec.md` §6; inside `Match Rules`) | Default 2 in 2-Artificer Squad |
| `select.lobby.turn_timer` | Select (Host) | `15s` / `20s (Default)` / `30s` / `Unlimited` (plan timer `10/12/15/20s` in Simultaneous) | — |
| `select.lobby.retreat_timer` | Select (Host) | `2s` / `3s (Default)` / `4s` / `5s` | — |
| `select.lobby.llm_think` | Select | Shown when an LLM Harness Slot is present: `45s` / `120s (Default)` / `300s` / `600s` | — |
| `select.lobby.sudden_death` | Select (Host) | `Rising Lava Tide` / `Alchemical Storm` / `Ceiling Collapse` / `Runic Meltdown` / `Off` | — |
| `select.lobby.sd_round` | Select (Host) | `Round 6` / `Round 8` / `Round 10` / `Round 12` (defaults scale with `lives`) | Disabled when `Off` |
| `btn.lobby.open_craft` | Button | Opens the equipped book in `screen.spellcraft`. Back leaves the previous seat choice intact. | Unreadies player while editing |
| `btn.lobby.open_wardrobe` | Button | Opens `screen.pixel_wardrobe` (return-to-lobby breadcrumb) | Unreadies player while editing |
| `btn.lobby.toggle_ready` | Toggle | Marks local seat Ready / Not Ready | Disabled on invalid book (`err.lobby.invalid_spellbook`) |
| `btn.lobby.start_match` | Button (Host) | Launches `screen.match_hud` | Disabled with `err.lobby.cannot_start` if `< 2` Artificers, unready seats, or map syncing |
| `btn.lobby.leave` | Button (`Esc`) | Leaves room → `screen.title` | Frees the seat at once. Relay migrates admin and tells the new host; P2P host leave shows `toast.lobby.host_left` |

---

### 3.5 Screen 3 — `screen.spellcraft` (Seven Spells, Runes & Crafted Items)
The [seven-spell workshop](rune-redesign.md) puts starter and custom books on the left. The center holds seven equal spell tabs, Swift, the five-rune rail, Clear spell, Paint Item and the filterable rune library. The right pane shows the live `160×120` practice cavern or item painter. Show the cast and wait together. On `CompactTouch`, use two panes with tap-to-inspect.

| Semantic ID (Pass B) | Role | Shortcut | Action / Transition | Edge / Error State |
| :--- | :--- | :---: | :--- | :--- |
| `tab.craft.book.<0..N>` | Tab | — | Opens a book from the player's list. The ready-made books come first for a new player, and every book can be changed. A small tag reads **ready-made** or **edited** | On desktop the column scrolls. A phone shows the six books around the open one |
| `btn.craft.add_book` | Button | — | **Add book** puts a new teaching book at the end of the list and opens it | At 128 books a notice asks to remove one first |
| `btn.craft.books` | Button | — | Opens `modal.codex`, the whole list | Shows the number of books on a phone |
| `input.craft.book_name` | TextInput | — | Renames the open Spellbook (`1–20` chars) | — |
| `tab.craft.spell.<0..6>` | Tab | `1–7` | Selects **Spell 1** through **Spell 7**. The tooltip shows weight and wait, with an **Ultimate** chip and gold presentation at weight 9 or higher | Marks a spell with validation errors |
| `tab.craft.utility` | Tab | `Q` | Opens the 5-option **Swift Utility** selector (`btn.craft.util.<name>`) | — |
| `btn.craft.clear_spell` | Button | — | **Clear spell** removes every rune on the current rail. **Undo clear** restores the cleared spell. A ready-made book is ready-made again | Undo stays available on that tab until the next edit or exit. Disabled on an empty rail without undo |
| `btn.craft.try_swap` | Button | S | Try swap in the practice cavern | A keeps the open spell. B replaces one rune group. The selected rune comes first, or the opening suggestion when none is selected. Use Put back or Escape to return unchanged. |
| `select.combo.rune` | Select | Tab, arrows | Choose the rune to replace | In Try swap, `select.combo.lesson` chooses its replacement. The arrow buttons step through playable options. A and B fire either version. The total shown for B includes the other six shortcuts. Keep B (K) is disabled if the book would go over 100. Tapping it or pressing K then shows how many points to free. Undo swap (Ctrl+Z) restores the draft before the next edit. Only Save writes the book. |
| `btn.craft.paint_item` | Button | — | Opens the selected spell’s 16×16 icon in the Anvil | A book has seven custom inks. Saving remaps an ink if another icon needs its original colour. |
| `tab.anvil.palette`, `tab.anvil.inks`, `tab.anvil.shapes` | Tabs | Touch | Colours, Custom and Shapes in the landscape Anvil | The 16×16 grid, previews and tool controls stay visible. |
| `btn.anvil.export` | Button | — | Copies one icon through the share panel | Its `ari1.` code includes only the custom colours used on this icon. Export remains available if all seven book inks are taken. |
| `slot.craft.rune.<n>` | Drag/Click Slot | — | Click to select, click again to remove, drag to reorder. A long spell shows eight groups at once on desktop and six on a phone, and scrolls while a dragged rune is held near an end. Shows the rune glyph and name with any bound material | Unpaired runes show **Idle** and add zero weight |
| `btn.craft.move_left`, `btn.craft.move_right` | Buttons | `Left` / `Right` arrow | **< Move** and **Move >** step the selected rune, with its whole stack, one place along the rail | Shown while a rune is selected. Disabled at the ends |
| `filter.craft.category.<cat>` | Filter Tabs | — | `all` / `delivery` / `modifier` / `fork` / `trigger` / `ultimate` | Fork groups every fan. Apex includes high-energy runes of every role. |
| `btn.share.spell` | Button | — | Link spell N | Copies only the selected recipe. A link opens practice. The local player chooses a destination, then Use, then Save. The destination is the open book, or a new book if a ready-made one has no points left for the spell |
| `btn.craft.combos` | Button | — | Try combos | Opens a practice page without editing a book |
| `btn.craft.rail_combos` | Button | — | Try combos | The same examples, beside the hint in the spell row, while a spell has only its first piece |
| `readout.combo.rule`, `btn.combo.prev`, `btn.combo.next` | Readout and buttons | — | Compare two casts | Both use the same launch settings. Personal comparisons also keep the same ingredients. |
| `select.combo.lesson` | Select | — | Jump to a lesson | The title opens all authored examples. Shared and personal comparisons stay on their own rails. |
| `btn.combo.mine` | Button | — | My spell / Examples | An edited spell starts beside the version from before the edit: **Saved** (or **Ready-made**) in A, **Editing** in B, and B stays with **Keep editing B**. Then keep A fixed and cycle other orders of the same runes in B. Leave out orders that are the same cast. Needs a changed spell, or a shot with an order that casts differently. |
| `btn.combo.a`, `btn.combo.b` | Buttons | — | Both recipes show their glyphs, price, wait, hits and any sustained damage, including the combined rate. If one throws harder than a plain Ball, both say how fast, as far as there is a number | Each tap fires that row in a fresh practice cavern |
| `btn.combo.use`, `btn.combo.back` | Buttons | Esc goes back | Adopt one spell or leave the draft untouched | Undo combo restores the prior recipe before another edit. On a phone without room for “Use B in New book · Spell 1” the book’s name shortens to three letters at least and then goes: “Use B in Spell 1”. The explanation keeps the place. In a row that is tighter still, the number of friends online goes first, then the title |
| `card.craft.rune.<id>` | Draggable/Click | — | Tap to place it behind the selected rune, or at the end without one; a trigger or a further emitter goes behind everything that belongs to that emitter. Drag to an exact position. The card shows what it costs now (**2+5 pts** for a second emitter), its explanation what it does to the wait (**Then every 3rd turn**). Active Apex runes raise the spell’s weight to at least 9 in any tab | Cards are disabled only when all five spaces are full |
| `select.craft.more` | Select | — | **More**, only on a phone with less than 650 px between its cutouts: Combos, Export and Import, and below 551 px also Reset. Their own buttons are gone then, so that Back and Save stay on the screen | — |
| `select.craft.mat_param` | Sub-Picker | — | Selects bound material for parameterized Runes (`flask`, `material_brush`, `material_trail`, `brimstone_wake`, `alchemical_deluge`, `transmute`) | — |
| `meter.craft.spell_budget` | Meter | — | **Weight** shows effective weight as a number. Inspect for rune contributions and the Apex minimum | No weight limit |
| `meter.craft.book_budget` | Meter | — | **Slots** shows occupied spaces on this rail as `n / 5` | Idle runes still occupy space |
| `readout.craft.spell_stats` | Readout | — | Label summarizes the cast. Value reads **Every turn**, **Every 2nd turn**, **Every 7th turn**, then the Live Trial clock. Below it stand the hit, a blast if there is one, and the strongest source per damage type across all active stages. With several emitters say who hits, the two strongest in the order of the cast: “Ball hits 14 · Water hits 5”. Emitters of one name are counted (“1st Ball”). A hit that throws harder than a plain Ball says how fast at best: “Throws up to 450 px/s”, with “(limit)” at 720. The explanation compares it with walking and, for lightning, says that a Wet player flies half again as fast. Fields, plumes and waiting mines have no such number, also beside a spell that has one. On a phone a line that is too long loses first the second hit, then the extent. Name the damage kinds and give a combined rate for two or more kinds that can hurt one player continuously at once. Heavy mists share one channel, so separate their rates with a dot and omit the sum. Ignition and lightning cast through a cloud are separate hits. Pair the open spell’s signs with “Damage types add up. Mix them to hit harder.” When two different shortcuts in the draft make and discharge charged mist, replace that advice on both cards with a short Live tip. Keep the tip on both tabs. An idle rune’s explanation takes priority on the open card. | A spell needs a shot. Show `err.craft.missing_delivery` or `err.craft.bad_order` for invalid rails |
| `canvas.craft.testbox` | Interactive Sim | Click to fire | Live `160 × 120` micro-sandbox (plus `128 × 96` Artificer Anvil & Magic Hammer reaction scene) | Disabled when active spell has validation errors |
| `btn.craft.testbox_reset` | Button | — | Resets the testbox arena cleanly | — |
| `btn.craft.export` | Button | — | Opens `modal.share_code` with `arb2.<hex>` (or `arb3.<hex>` once painted items land) | Blocked if Spellbook invalid |
| `btn.craft.import` | Button | — | Opens `modal.import_code` to paste a Spellbook share code. The book is added to the list and never replaces another | Malformed → `err.import.invalid_spellbook`; legacy `bsb1.` → `err.import.old_spellbook`. If the list is full, the code waits in the field until there is room |
| Painted items | Spell tabs and dock | — | Custom 16×16 icons appear beside the spell number or lead glyph | Local to the selected book. Only explicit painted-book codes include the artwork |
| `btn.craft.duel` | Save + Duel | — | Saves the draft, equips the open book and opens a local lobby against a bot | Only from the title screen. The player still chooses the arena and marks Ready |
| `btn.craft.cancel` | Button | `Esc` | Back returns to the previous screen without equipping a book | Unsaved changes prompt for confirmation |
| `btn.craft.save_back` | Button | — | Saves the list, equips the open book (firing `anvil_strike`) and returns to Lobby or Title. The Lab, the lobby and the Workshop always agree on the equipped book, also after a reload | Invalid unsaved state → `modal.confirm_discard` |

**Workshop preview.** Under the cavern, show how much health the dummy has lost since the last
accepted cast. Count later burns and pools, including pools left by earlier shots. Repeated shots
keep their terrain. Editing the spell, pressing Reset or switching comparisons gives a fresh
cavern. Give an untriggered trap a waiting message. If the preview settles with no damage,
say so. Keep the result visible beside a phone’s budget notice.

#### The list of books (`modal.codex`, titled "My books")

Every change belongs to the draft: Save keeps it, Back offers to discard it. The left side is the
list, the right side acts on the open book. Rows and buttons are 44 px high in both layouts.

| Semantic ID | Role | Shortcut | Action |
| :--- | :--- | :---: | :--- |
| `tab.codex.book.<n>` | Tab | `Up`, `Down`, `Home`, `End` | Opens a book. The list scrolls to it |
| `input.codex.name` | TextInput | `Enter` | Renames the open book. Enter is Done |
| `input.codex.find`, `btn.codex.find_clear` | TextInput, Button | `Enter` opens the first book found and stays in the list | From 20 books on: shows only books with this text in their name or in the name of one of their spells, and then names that spell in the row. Opens nothing by itself, and Remove and Reset are off while the open book is not among them. **Clear** takes the place of **Sort by name** |
| `btn.codex.sort` | Button | — | From 20 books on: sorts the list by name, once. "(2)" comes before "(10)". **Undo sort** brings the old order back |
| `btn.codex.add`, `btn.codex.copy` | Buttons | — | A new teaching book at the end, or a copy after the open book |
| `btn.codex.up`, `btn.codex.down` | Buttons | `Page Up` / `Page Down` | Moves the open book in the list. Not during a search |
| `btn.codex.reset` | Button | — | Gives an edited ready-made book its spells and icons back |
| `btn.codex.remove`, `btn.codex.undo` | Buttons | `Delete` | Takes the open book out. **Undo remove** or **Undo sort** stays until the next change. The last book cannot be removed |
| `btn.codex.again.<n>` | Buttons | — | **Add again**, beside the list, brings a removed ready-made book back |
| `readout.codex.count` | Readout | — | "60 books, and 2 ready-made ones unchanged", in the same words as on the profile page and in a backup's preview. A plain sentence at the limit of 128, and "3 of 62 books" during a search |
| `readout.codex.kept` | Readout | — | Only if there are any: "3 books from another version are kept, but can't be opened." Also below the desktop column, in a backup's preview and on the profile page |
| `btn.codex.close` | Button | `Esc`, `Enter` | Back to the editor |

---

When a browser cannot persist the library, `badge.title.profile_preview`
shows “Session only” with the Settings / Profile backup path. Entering
Spellcraft, World Canvas or Wardrobe also shows `toast.profile.notice`
before the first edit. The ordinary badge returns when storage is
available. A temporary session cannot overwrite an unreadable library.

### 3.6 Screen 4 — `screen.world_canvas` (World Canvas Level Painter)
**Desktop layout.** Central editable pixel canvas (`S 512×288`, `M 768×432`, `L 1024×576`, or custom sizes with live suggested-player readout) with pan/zoom. Left rail: Brush tools (`tool.canvas.pencil`, `line`, `fill`, `spray`, `eraser`, `spawn`, `slider.canvas.brush_size`, `toggle.canvas.mirror_x`) + Material Palette (`palette.canvas.mat.<1..27>`). Top bar: Undo/Redo (`btn.canvas.undo`/`redo`), **Live Physics (`btn.canvas.test_physics`, `Space`)**, **Reset Blueprint (`btn.canvas.reset_blueprint`, `Shift+R`)**, `badge.canvas.validator` (`Spawns 2–6`, `16×22` clearance, safe footing, `12–72%` density). Right drawer: Prefab Stamps (`stamp.canvas.prefab.<name>`), Theme/Gravity/Wind (`select.canvas.theme/gravity/wind`), `btn.canvas.save`, `btn.canvas.export` (`arl1.<hex>` or PNG Map Cartridge), `btn.canvas.import` (`err.canvas.import_failed`), `btn.canvas.exit` (`Esc`).

The view controls `btn.canvas.zoom.in`, `btn.canvas.zoom.out` and
`btn.canvas.zoom.fit` magnify the same map up to 16×. `tool.canvas.pan`
moves the view without painting. Choose any brush to resume. On desktop,
wheel zoom follows the pointer. The keyboard shortcuts are +, −, 0 and H.
Changing documents always restores the full view. Mirror still reflects
across the whole arena, even if the other half is off screen.

`btn.canvas.library` opens `modal.canvas.library`. Choose `tab.canvas.arenas` or
`tab.canvas.saved`. Select a thumbnail (`btn.canvas.library.item.<idx>`) to see
its full name, dimensions and spawn count. `btn.canvas.library.copy` opens a
new draft without a slot. Only saved maps have `btn.canvas.library.edit`,
which preserves the selected slot for the next explicit save.
`btn.canvas.library.new` opens the size picker for a new map.
`btn.canvas.resize` takes a copy of the selected tile or the active draft.
Both use `modal.canvas.size`. Choose `btn.canvas.size.small`,
`btn.canvas.size.medium` or `btn.canvas.size.large`, or type custom pixel
counts into `input.canvas.width` and `input.canvas.height`. The preview and
`readout.canvas.dimensions` show the actual size, suggested player range,
phone guidance, lost spawns and painted cells removed. Bad sizes show
`err.canvas.dimensions`. New maps have an optional stone floor with two
spawn points (`toggle.canvas.ground`). Resizing keeps the bottom edge fixed
and centres the terrain horizontally. `btn.canvas.size.cancel` goes back
to the map chooser. `btn.canvas.size.accept` opens an unsaved draft. Escape or `btn.canvas.library.cancel`
keeps the current draft. Undo across a document boundary restores the
blueprint without a save destination. `input.canvas.name` edits the title
(up to 32 characters) used for exports and hosted maps. The Party button
opens the full roster and invite panel from the Canvas toolbar.

Export writes `arl1.` with the map title, blueprint, pedestals, theme,
gravity and wind. Test-mode strokes stay out of the export. The Canvas
also opens valid `bsl1.` maps made by earlier releases, using the same
size, material and coordinate checks before changing the draft. Imported
titles follow the same 32-character limit and control character filtering
as typed titles.
A valid draft can still need terrain or safe spawns before saving for play.

On phones `panel.mobile.editor_gate` offers Back, Maps and Paint
(`btn.canvas.edit`, labelled Continue for an existing draft). Cancelling
Maps leaves the draft unchanged. In landscape the painting surface stays
beside `tab.canvas.tools`, `tab.canvas.matter`, `tab.canvas.stamps` and
`tab.canvas.world`. All four panes use the desktop blueprint, validation,
undo history and local save rules. Map issues opens the checks in place
of the current pane. Wardrobe starts with a turnable portrait.
`btn.wardrobe.edit` opens its touch grid. Back from the preview has no
save or equip side effects.

---

### Map storage

An imported blueprint is always a new draft. A saved document identifies
its slot on the Save button. With eight maps, Save on a new draft opens
`modal.canvas.replace`. The eight `btn.canvas.replace.slot.<idx>` tiles show
the existing map names and terrain. Choosing one enables
`btn.canvas.replace.confirm` below the tiles. The selection and the
confirmation are separate actions. Escape or `btn.canvas.replace.cancel`
keeps the draft open. Cancelling changes no stored maps. Export remains
available with all eight slots in use.

### 3.7 Screen 5 — `screen.pixel_wardrobe` (Artificer & Focus Wardrobe)
On phones, switch among `tab.wardrobe.palette`, `tab.wardrobe.inks` and `tab.wardrobe.outfits`. The grid and portrait stay visible while you work. On both layouts Escape and `btn.wardrobe.cancel` offer to discard a changed draft. An unchanged visit never equips a look. Explicit Save keeps the same coverage checks and sharing notice as desktop.

**Desktop layout** — Magnified layer grid (`canvas.wardrobe.grid`) beside the assembled portrait. Left: 4 Layer Tabs **`tab.wardrobe.slot.<hat|robe|focus|tombstone>`** (`Hat` `16×10`, `Robe` `12×12`, **`Focus`** `10×4`, `Tombstone` `12×14`) + 4 Post-Civilization Runic Artifice presets (`list.wardrobe.preset.<id>`: *Wayfarer*, *Scribe*, *Forger*, *Seer*). Palette: `palette.wardrobe.color.<idx>` (`0` transparent, `1..=24` frozen curated palette, `25..=31` custom RGB via `input.wardrobe.hex`). Right: Live animated preview **`canvas.wardrobe.preview`** (`Scope::Both`: the whole assembled Artificer, hat over robe with the Focus in hand, redrawn as you paint, enlarged and at match scale, on the `toggle.wardrobe.preview_bg` arena backdrop; click/tap turns it around; shipped loop `Idle` → `Cast`, later `Walk`, `Hover`, `Cursed Toad`, `Tombstone`; on `CompactTouch` it sits in `panel.mobile.editor_gate`) with `toggle.wardrobe.preview_bg`, `input.wardrobe.epitaph` (32 chars + earned Runic Feat epitaph chips), `badge.wardrobe.validator` (`Core Fill ≥ 40%`, `err.wardrobe.too_transparent`), `btn.wardrobe.export` / `import` (`ars2.<hex>` / PNG `arSk` cartridge, `err.wardrobe.import_failed`), and `btn.wardrobe.save_back`.

Back from an unchanged phone preview leaves stored art and room equipment alone. The four preset cards show the assembled outfit. The layer order follows the body. Select a colour to paint, or use `btn.wardrobe.eraser` to remove pixels. `btn.wardrobe.undo` and `btn.wardrobe.redo` work one stroke or preset at a time. The editor has seven custom RGB slots. Type a colour and paint to keep it. Reuse any painted colour from its swatch. At seven, select the colour to replace, with one Undo to restore it. Zero alpha erases the pixel and any nonzero alpha shows opaque RGB as it will appear in a match.

The seven swatches use `palette.wardrobe.custom.<idx>` and `readout.wardrobe.inks` reports the next action. Share codes use the existing Format 2 skin bytes. The old single-colour codes still import.

The minimum visible core is 39 of 96 pixels, measured once across the resting hat and robe at x = 4–11, y = 6–17. For sparse artwork the portrait holds its resting pose, gold corners outline the core and gold dots on the editing grid mark exactly which empty cells count. The message shows how many pixels are still needed. The Focus and gravestone do not count. All preset gravestones stay solid. Source art in `crates/ui/src/docs/outfits.rs` is original work by GPT-6.3 Astra under MIT OR Apache-2.0.


---

On phones the compact lobby identifies each seat by number. With five or six players the name sits beside Ready and the team control shows the team. Keep the same player number beside the health bar throughout play.

### 3.8 Screen 6 — `screen.match_hud` (`5+2` Pure-Cooldown HUD, Lives, Inspect & `CompactTouch`)
**Visual Layout:** Uncluttered perimeter basalt-and-bronze HUD keeping **`≥ 85%` viewport open on Desktop** and **`≥ 65%` open on `CompactTouch`**. Zero mana bar, zero Overcast indicators.

#### A. Persistent Perimeter Widgets
| Semantic ID (Pass B) | Position | Dynamic Content & State |
| :--- | :--- | :--- |
| `hud.banner.turn` | Top Center | Active Artificer portrait + Name + Seat Color tint + phase (`YOUR TURN`, `<Name>'s Turn`, `CHOOSE RESPAWN · 9s`, `RETREAT!`, `RESOLVING...`) |
| `hud.timer.turn` | Top Center | Countdown seconds (`20 → 0`); pulses vermilion + ticks below `5 s` |
| `hud.wind.vane` | Top Center-Right | Salvaged-bronze arrow + numeric strength (`-1.0` to `+1.0`) |
| `hud.round.counter` | Top Center-Left | `Round N` + Sudden Death countdown (`Lava Tide in 3!` → pulsing `LAVA TIDE ACTIVE!`) |
| `hud.net.transport` | Top Right; under Feedback and Pause on a phone | `Relay 24ms` (cyan) / `P2P 38ms` (amber) / `Local` (slate) / `Catching up...` |
| `btn.hud.pause` | Top Right (`Esc`) | Opens `modal.pause` |
| `hud.dock.spells` | Bottom Center | **7 Spell Cards (`btn.hud.spell.<0..6>`)**: **5 Standard (`0..=4`, keys `1–5`)** + **2 Ultimate (`5..=6`, keys `6/E` & `7/R`, solar-gold / vermilion crown frame)**. Shows item/rune icon, a dimmed cooling frame and an hourglass with the remaining wait, active border, and chain preview (`hud.selected_spell`). Off-turn dims cleanly. On a phone use up to two lines for a shortcut. Preserve a fitting title. For a long phrase keep words that distinguish the spell from its neighbours. Show the full selected name above the dock. All tiles, Swift included, show seconds in Live (`3s`) and turns otherwise (`3`). Tooltips and the accessible value spell out seconds or turns. It stays `ready` at zero even if a different rule disables casting. |
| `btn.hud.utility` | Bottom Left of Dock (`Q`) | **Swift Utility** card showing icon, the same wait as a spell, and `USED` dim state after casting this turn |
| `hud.bar.hover` | Over your own Artificer | Hover fuel (`0..100`), drawn in the world by `juice/hover.rs` (#65030dcb). It shows while hover is in use or not full and fades once full: cyan, gold when low, a red outline round an empty bar. It moves under the feet near the top HUD and when you aim steeply up. The node stays in the UI tree with its value, but has no box in the dock |
| `hud.toast.callout` | Upper Center | Highlight callout (`SELF-OWN!`, `CONDUCTED!`, `FLOOR GONE!`, `TOAD DUNK!`, `ALCHEMICAL MASTERPIECE!`) |

#### B. Phase-Specific, Respawn, Inspect & Simultaneous Controls
- **`TURN_INTRO` / `ACTION_PHASE` / `RETREAT_PHASE` / `CHAOS_RESOLUTION` / `TURN_RESOLVE`:** Verified via `hud.phase`, `hud.world.aim_arc`, `hud.aim.angle`, `hud.aim.power`, `hud.selected_spell`, `badge.hud.cast_warn` (attempting to cast a cooling spell), `hud.bar.retreat`, and `hud.retreat.remaining_ms`.
- **Pick-Anywhere Respawn (`TurnPhase::Respawn`, `lives-spec.md` §6):** Whole-arena overview camera, `CHOOSE RESPAWN · 9s` banner, snapped ghost Artificer at cursor (cyan `DROP` valid; vermilion `Blocked`/`Hazard`/`Too Close` invalid). On `CompactTouch`, dock & move pad hide, tap/drag places beacon, and **`btn.hud.respawn.confirm`** (`"Drop Here"`, `160×48 px`) or double-tap confirms.
- **Non-Modal Build Inspect & Cast Log (`replays-and-inspect-spec.md` §1–§3):** Hovering/pinning (`I`) an Artificer opens non-modal **`panel.hud.inspect`** (`btn.inspect.save_book`, `btn.inspect.save_skin` saving with `Provenance::Player`); `L` toggles the non-modal Cast Log (`All | Highlights | Me`). Neither ever steals focus or blocks live movement/casting.
- **Simultaneous (`WeGo`) Plan Controls (`live-and-wego-spec.md` §3.3):** `btn.hud.plan.reset` (restores frozen planning clone) and `btn.hud.plan.lock` (seals final input slice).

#### C. Diegetic Per-Artificer World & Roster Badges
- `hud.artificer.<idx>.hp` keeps the micro HP bar clear. Direct hits keep their rising numbers. Each player has one bronze-edged strip for world damage. Refresh it in place with the new tick’s loss and fade it after the last hit. One type shows its sign and loss in the same ink. Multiple types share a pale total with one sign for each contribution. A stronger hit of the same type increases the number without repeating its sign.
- While the world waits during turn-based aiming, the local active player sees each contact hazard’s sign beneath the boots. Two pale strokes over a broken bronze line match a paused fuse. Taking a step replaces them with a short wake in the hazard’s colour. Only an actual hit shows a number.
- Use the same [seven-pixel signs](../crates/client/src/damage.rs) on the rail, spell cards, status badges and damaging clouds in the preview. Blast is a gold burst, Burn an orange flame, Corrode green drops eating through a ledge, Shock a cyan bolt and Choke a violet cloud. Shape carries the distinction when hues converge.
- `hud.artificer.<idx>.lives`: Diamond pips in seat color (hidden when `lives == 1`; compacted to `◆×N` on `CompactTouch` or `6` lives).
- By the leader rules of a Live Trial: a crown before the name of whoever is ahead, and a 9×6 one over the head, above the team sigil. `hud.artificer.<idx>.lives` is `selected` then. A taken life flies in 0.7 s from where the leader fell to over the scorer's head, from one seat colour to the other, followed by `Stole a life` for 1.6 s, at least 17 px high.
- `hud.artificer.<idx>.stain`: Single dominant stain icon (`Wet`, `Oiled`, `Burning`, `Corroding`, `Slimed`, `Choking`, `Chilled`, `Shocked`, `Cursed Toad`).
- `hud.artificer.<idx>.danger`: Pulsing vermilion `!` pip when next to hot terrain (`≤ 8 px`) or at `≤ 25%` HP.
- **My side in a team match:** every teammate wears a cream shield with a dark outline over the head, 9×10 cells, instead of the small diamond, and the
  same shield stands before their name in the list. It never relies on colour. Rivals keep the diamond in the colour of their team, and the player here
  keeps "YOU". Teammates on one spot show a pile of shields with "YOU" on top. The list starts with the player here, then the team, a line, then the
  rivals. Without teams, or alone against several, nothing changes.
- **The list doesn't hide anybody:** its background turns see-through while an Artificer or a projectile is behind it; a dark strip keeps the names readable.
- **Three or more players on a phone:** each takes one line of a fixed height. The status is a 9×9 picture with a place of its own, and so is the `!`,
  so nothing moves when they come and go. A long press on the picture still names the status.
- **High Player Counts (`seats-and-keys-spec.md` §1.2):** Roster collapses cleanly above `8` seats (`2` on `CompactTouch` with `+N` toggle), and off-screen indicators cap at `6` arrows + count.

The table gives contrast against the strip (`#0A0C10`) and card (`#1C232C`), then simulated ink colours at full severity in linear RGB (Machado, Oliveira & Fernandes, 2009). Run `cargo nextest run -p client damage_contrast --no-capture` to regenerate the figures. The near match between Blast and Corrode in the deuteranopia column is why the silhouettes must remain distinct.

| Kind | Ink | Strip | Card | Protanopia | Deuteranopia | Tritanopia |
| --- | --- | ---: | ---: | --- | --- | --- |
| Blast | `#FFDB69` | 14.53 | 11.75 | `#F0D85D` | `#F9E26E` | `#FFCCC2` |
| Burn | `#FF8B54` | 8.46 | 6.84 | `#AB9B4E` | `#C7B452` | `#FF747E` |
| Corrode | `#ADF651` | 14.98 | 12.12 | `#FFE539` | `#F7DF5F` | `#B1ECD5` |
| Shock | `#68E5FF` | 13.27 | 10.74 | `#D1DEFF` | `#BBCDFF` | `#00EFED` |
| Choke | `#E79EFF` | 10.00 | 8.09 | `#8FB5FF` | `#A2BCFC` | `#E7AAC3` |

#### D. Trial Lab Sandbox Toolbar (`screen.match_hud` when `mode == sandbox`)
- `hud.sandbox.toolbar`: `toggle.sandbox.no_cooldowns` (`No Cooldowns`), `select.sandbox.paint_mat` (`Live Paint Material`), `btn.sandbox.spawn_dummy` (`Spawn Dummy`), `toggle.sandbox.walk_dummies` (`Walk Dummies`, next to `Dummy` as `Walk` on phones), `btn.sandbox.reset` (`Reset Arena`), **`btn.sandbox.craft`** (`Open Spellcraft`).

#### E. `CompactTouch` Mobile Landscape Layout (`docs/handoff/mobile-spec.md`, `Scope::CompactTouch`)
Designed for phone landscape (`844×390` iOS, `800×360` Android) without touching Desktop `1280×720`:
- **Trigger & Scale:** Explicit `?layout=compact_touch|desktop` or bridge `cmd({"layout": ...})` overrides auto-detect (`(pointer: coarse) && min(vw, vh) <= 520` or `vw <= 960 && vh <= 480` CSS px). Forces **`UiScale(1.0)`** minus `SafeAreaInsets` (`env(safe-area-inset-*)`, clamped `0..=64` px) so every interactive target is genuinely **`≥ 44×44` CSS px** (`≥ 48×48` for combat pads, `≥ 6 px` gap).
- **Shell Overlays:** `#artificers-portrait-gate` prompts *"Rotate to Landscape — Turn your device sideways to aim and cast in Artificers"* without tearing down WASM or sockets; `#artificers-kb-bar` (`font-size: 16px`, triggered on touch pointers in **either** layout so iPads work too) pins above the virtual keyboard via `visualViewport`; `overlay.shell.context_lost` offers 1-tap reload-rejoin via `artificers.seat.v1`, and says so if there is no way back: in a local match, and in a Live Trial past its third minute.
- **Multi-Touch Match Controls:**
  - **Left-thumb Move Pad (`Role::Hold`):** `hold.hud.touch.left`, `hold.hud.touch.right`, `hold.hud.touch.hover` (supports slide-to-steer without lifting; dims off-turn).
  - **Open-Arena Pull-Back Slingshot Aim:** Single finger on `canvas.hud.world` pulls back to aim forward (`16 px` cancel deadzone; `16..=120 px` maps `5–100%` power), draws forward dotted trajectory arc & above-Artificer power readout (zero finger occlusion), shows **`btn.hud.touch.cancel_cast`** (`× Cancel`), and aborts cleanly into **2-Finger Pinch-Zoom & Pan** if a second finger touches down.
  - **Bottom-Center `5+2` Spell Bar:** All seven pills on one bar (`5 × 64 + 2 × 68 = 486 px`, every target `≥ 44×44` px; on narrow phones the 2 Ultimates stack cleanly above Swift) — short spell names without desktop key prefixes, element color stripe, and an hourglass with a turn count or seconds in Live.
  - **Bottom-Right Action Cluster:** **`btn.hud.utility`** (`Swift`, `84×50` px) + **`btn.hud.touch.pass`** (`Pass` → `Pass?` 2-tap `1.8 s` safety confirm, `84×44` px).
    With less than 546 px between the cutouts both are 72 px wide and the gaps in the spell row shrink, so that all seven spells stay clear of Swift. They keep 44 px down to 522 px (640×360 with 59 px cutouts); on 568×320 with cutouts of 44 or 59 px they are 38 or 33 px wide and 50 px high.
  - **Tap-to-Inspect Everywhere:** No interaction depends on pointer hover.

---

### 3.9 Global Modals, Profiles & Desktop Native UX Additions

#### A. `modal.pause` (`Esc` during match)
- `btn.pause.resume` (`Esc`), `badge.pause.live_clock` (online clock notice), `btn.pause.controls` (`panel.pause.cheatsheet`), `btn.pause.settings`, `btn.pause.forfeit` → `modal.confirm_forfeit` (`btn.forfeit.confirm` / `cancel`), and Desktop Native-only **`btn.pause.quit_desktop`** (confirmed during an online match).

#### B. `modal.settings` (5 Tabs: Audio, Video, A11y, Controls, Profile)
- **Audio (`tab.settings.audio`):** `slider.settings.master`, `slider.settings.music`, `slider.settings.sfx`, `slider.settings.ambience`, `slider.settings.ui`, `toggle.settings.mute`, plus Native-only **`toggle.settings.mute_unfocused`** (default off). Device-local audio volumes & mute persist to `artificers.audio.v1`.
- **Video (`tab.settings.video`):** `toggle.settings.bloom`, `toggle.settings.rain` (Ruins Mist), `toggle.settings.screen_shake`, `toggle.settings.film_grain`, `select.settings.scale`, `toggle.settings.instant_movement` (default on; draws the player's own Artificer ahead of the room in a Live Trial, device-local) with `readout.settings.instant_movement` under it, plus Native-only **`select.settings.window_mode`** (`Windowed` 1280×720 default / `Borderless Fullscreen`; `F11` & `Alt+Enter` toggle) and **`toggle.settings.vsync`** (default on).
- **Accessibility (`tab.settings.a11y`):** `select.settings.colorblind`, `slider.settings.outline_width`, `toggle.settings.reduced_flash`.
- **Controls (`tab.settings.controls`, `seats-and-keys-spec.md` §2):** Device-local keybind overrides (`artificers.keys.v1`; never synced). Defaults: `A/D` (`←/→`) move, `W/Space` hover, `S/↓` down, **`1–7`** spells (`E` and `R` also select spells 6 and 7), **`Q`** Swift, Left-Click cast/drop, Right-Click cancel/pan, `Enter` pass, `F` center camera, `M/Tab` overview, `L/I` cast log / pin inspect. Reserved non-bindable: `Escape`, `Ctrl`/`Alt`/`Meta`, `F1–F12`. IDs: `btn.controls.bind.<action>.<0|1>`, `btn.controls.reset_defaults`, `err.controls.conflict`.
- **Profile (`tab.settings.profile`)** offers `input.profile.display_name`, `btn.profile.save_name`, `readout.profile.summary` and `readout.profile.help`. Open `btn.profile.export` or `btn.profile.import` for a local backup. After the file picker the same panel shows a preview with `btn.profile.merge`, `btn.profile.replace` and `btn.profile.cancel`. Replacement requires `btn.profile.confirm_replace` on a second screen. `btn.profile.library` opens extra copies with `btn.profile.prev`, `btn.profile.next` and `btn.profile.restore`. Storage failures use `toast.profile.notice`. See [guest saves](playtest/guest-saves-2026-12-14.md).
- **Recovery** appears only after reading an unusable local record. `btn.profile.recovery` opens `btn.profile.download_original` and `btn.profile.start_fresh`. The second step has a separate `btn.profile.confirm_fresh` with `btn.profile.cancel` as the safe choice. A partial read from another build or a newer file format shows Reload to update with download only. Clean reads stay editable across updates. The Anvil flags unfamiliar art in the affected slot and warns before replacing it.
- The deferred profile additions include `select.profile.title`, `list.profile.feats`, `btn.profile.open_data_folder` for native builds and `panel.profile.sync_card` for optional sync.
- `btn.settings.close` (`Esc`).

#### Watching a party match

The Lab follow banner and party panel offer `btn.party.watch` when the party game is watchable.
The watching HUD keeps the roster, current turn and clock. It omits the dock, Swift, touch controls,
aim guides and cooldowns. Drag or use the arrow keys to release the camera, then use
`btn.hud.follow` to follow again. `btn.hud.leave` returns to the Lab. Everyone sees
`btn.hud.watchers` with a count and plain-text names on inspection or tap.
After forfeiting a continuing relay match, in turns or live, the page keeps the player socket. The summary says
"You gave up · the match goes on" and offers Keep watching. The real result replaces it at the end, and
Join Room takes the viewer to the next party match. A local or P2P match is left at once: its summary says
"You gave up before the end". Reloading the page brings a player who gave up back
to that summary, to watch as themselves. The page notes it with the stored seat
(`artificers.seat.gave_up.v1`), so it says "You gave up" from the first picture, and the rest once it has caught up. Somebody whose seat was given up because they were away too long
comes back to "Watching · <mode>" without a summary.

Live Trials show “Live Trial · 5 s behind” and the delayed clock, lives and knockouts.
During catch-up the heading reports seconds of history left. A viewer never sees a respawn
picker or an opponent's spell controls. After Watch expires the party names the friend
in the match and offers the next one. Only near the end of the history ring does it
say “Almost over · you join the next one”. The summary presence reads
“Reading the summary”.

#### C. `modal.post_match` (Match Summary & Cast Log)
- `readout.post.winner` (`"<Name> Prevails!"` or `"Mutual Annihilation — Draw"`, plus local earned Runic Feat title/notification), `list.post.stats` (damage to others including the indirect share, self-damage, KOs and survival), `badge.post.highlight`, `panel.post.cast_log` (`All | Highlights | Me`), `btn.post.rematch`, `btn.post.main_menu` (`Exit Simulator` / `Main Menu`).

Always show total damage and survival. Omit zero indirect damage, self-damage and KOs. The total
matches Heaviest Hand. Hover over the scores or hold a row on a phone to learn what
counts as indirect. That share can include hazards, falls, ring-outs and the rising tide in turns.
A score such as “79 damage (53 indirect)” includes that indirect share once. The cast log heading
gives the indirect total across all scores, including any indirect hits listed on casts. A phone
shows why pools and burning can count without a known cast, alongside “Hold for details”.
In a replay the total follows the playback tick across all filters. Damage, blasts and knockouts
appear on their original cast as they happen, including when seeking back before a knockout.
The full explanation stays while the finger rests, then 50 ms for each character, at least 4 s and at most 12 s.
The score can assign ownerless damage to the active seat or a previous attacker. A cast that hits
its caster labels that amount separately as a self-hit for every viewer.

Once the Storm strikes or the lava rises, harm without an owner counts for anybody only if a spell was cast in that turn, by
the rules above. In a Live Trial a fall without a rival is then one's own only within five seconds of an own cast. Whoever
walks, passes or stands still neither hurts themselves nor earns a knockout by the weather.

In both Live modes the summary and the cast log give a knockout to the last rival who hurt the victim within five
seconds, by the simulation’s own rule (`play/credit.rs`, `sim::KNOCKOUT_CREDIT_TICKS`), whatever finished them: a falling
piece, the tide or a fall. Damage nobody owns goes to the same rival, except the tide’s, else to nobody. A bystander’s
cast never counts. In the log the knockout stands with the cast that was running when that rival hit. A life stolen from
a leader follows the KOs: “2 KOs · stole 1 life”.

A trial by the leader's rules says under the winner how it was decided (`readout.post.why`, `play/story.rs`), in the summary and,
on the desktop, in the bar of a finished replay; a phone's bar names the winner alone. “1:32 · Theo knocked out Easy Bot, the last
rival, with Drill Bit”, whoever that was. “The Art of Waiting: Mara hit nobody, and Easy Bot fell last at 1:59” for a winner
without any damage to others. “1:59 · Easy Bot fell last, by nobody's hand”, or by their own hand, or neither where a piece somebody may
have cut loose fell on them. Nothing if the last rival left or nobody won. A page that hasn't seen the whole match doesn't
say “hit nobody”. The cast that took a life says from whom: “1 KO · stole a life from Nina”. Two players of one name get their
number there and in the rows: “P3 Easy Bot”. The replay file stays as it was.

In turns a falling piece counts for the last cast, also when the turn changes during the fall: its damage as indirect,
and the knockout. Whoever brings it down on themselves gets the self-damage, nobody gets the knockout, and the log says
“crushed themselves: 120”. Before the first cast it counts for nobody. The simulation doesn’t know who cut a piece
loose, so a rope that one player lit and that burns through after the next one’s cast counts for the latter: a known
limit.

In turns the summary alone decides whose knockout it is, and tells the cast log (`Scorecard::knockouts`,
`CastLogRecorder::knocked_out`). It stands on the line of the piece that did it, else of that player's cast in the running
turn, else of the one with which they last hit the victim, else of their latest cast. A Swift spell in a turn without a cast has no line. Only if a knockout is missing for
that reason, the explanation of the log says so.

The cast log splits its amounts by the scorecard’s rule: “2 direct + 4 indirect · self-hit: 10 direct”. Hits, blasts
and lightning are direct, what an owned cloud or status does later is indirect. It assigns nothing new: the explanation
says that pools and burning can count in the summary although no single cast is known. Where a line is too long, the
runes go first and then both names shorten, never the numbers. On the desktop the explanation opens beside the log and
leaves the buttons free.

#### D. Shared Editor Modals (`modal.share_code`, `modal.import_code`, `modal.confirm_discard`)
- `readout.share.code`, `btn.share.copy` (`toast.share.copied`), `btn.share.close`; `input.import.code`, `btn.import.paste`, `btn.import.confirm`, `btn.import.cancel`; `btn.discard.confirm`, `btn.discard.cancel`. Legacy `bs*` share codes produce `err.import.old_spellbook` (or kind equivalent).

#### E. Desktop Native UX Additions (`docs/handoff/native-spec.md` — Absent on Web)
- **Window & Lifecycle:** Window title `Artificers` (never a room code), logical minimum `960×540`, `Windowed` / `Borderless Fullscreen` (`F11` / `Alt+Enter`), OS attention request on turn start while unfocused, flush-on-close (`X` / `Cmd+Q` / `Alt+F4`), and single-instance storage lock (second window runs read-only with notice so two local windows can duel).
- **Online & Version Skew Protection:** Relay-only online in v1 (cross-plays with Web & Mobile; P2P buttons hidden; `badge.lobby.native_online_note`; `err.join.p2p_browser_only`). Pressing Create or Join checks `<origin>/version.json` (`1 KiB` cap, `5 s` timeout); on `sim_id` or `PROTO_VERSION` mismatch, opens **`modal.version_mismatch`** with **`btn.mismatch.open_releases`** (compiled-in GitHub Releases URL).
- **Native Files & Clipboard:** OS open/save dialogs (`rfd`) for `.artificers` and `.artreplay` (+ drag-and-drop convenience where supported), `btn.profile.open_data_folder`, `bevy_clipboard` `Ctrl+V`/`Cmd+V` paste, and one unified URL/code parser (`artificers <url-or-file>`).

---

### 3.10 Automated UI-Walking QA Test Suites (Desktop Suites A–F + Mobile Suite G)
Run headless and in browser-WASM (`scripts/ui-walk.mjs`, zero console errors `UI-10`, zero layout findings `UI-8`, `100%` `UI-2` coverage per `Scope`):

1. **Suite A — Main Menu & Settings Round-Trip:** Boot `screen.title` → verify Play-First & Workshop buttons → toggle `btn.global.mute` → open `modal.settings` → walk tabs (`audio`, `video`, `a11y`, `controls`, `profile`) → persist changes → close (`Esc`).
2. **Suite B — Lobby, Fly Relay / P2P Badges, Rules & Error Recovery:** Validate `modal.lobby_join` (`err.join.invalid_format`), `modal.p2p_join` (`err.p2p.invalid_invite`), `modal.lobby_create`, `badge.lobby.transport`, `btn.lobby.toggle_rules`, `btn.lobby.add_bot`, Ready & Start gating.
3. **Suite C — `screen.spellcraft` assembly and testbox.** Walk presets and seven spell tabs, fill a heavy rail, clear and undo, verify idle weight and Apex on any tab, fire in `canvas.craft.testbox`, reset, export and import `arb2.`, reject malformed and legacy `bsb1.` codes, save a heavy book and discard an invalid edit.
4. **Suite D — `screen.world_canvas` Painter & Map Validator:** Verify validator failure on empty map → paint mirrored terrain (`toggle.canvas.mirror_x`) → place 2 spawns → test live physics (`Space`) → `btn.canvas.reset_blueprint` → save & export `arl1.`.
5. **Suite E — `screen.pixel_wardrobe` Artificer & Focus Check:** Walk all 4 slots (`hat`, `robe`, `focus`, `tombstone`) → erase robe to trigger `err.wardrobe.too_transparent` → apply *Scribe* preset → enter epitaph → toggle `toggle.wardrobe.preview_bg` → save.
   **Touch counterpart W** in `tests/ui/mobile/suite_w_touch_wardrobe.json` exercises the same editor through the landscape tabs, including explicit entry, saves and discards.
6. **Suite F — Full `screen.match_hud` 5+2 Turn Loop & Post-Match:** Launch Quick Duel → verify `TURN_INTRO` → `ACTION_PHASE` (`hud.wind.vane`, `hud.bar.hover`, `btn.hud.spell.0..6`, `btn.hud.utility`, Ultimates at `cd: 1` on Turn 1) → cast Swift (`Q`) → cast Standard Spell `1` → verify `RETREAT_PHASE` (`hud.bar.retreat`) → `CHAOS_RESOLUTION` → `TURN_RESOLVE` → `modal.pause` → forfeit → `modal.post_match` → `btn.post.rematch`.
7. **Suite G — `CompactTouch` Mobile Landscape (`tests/ui/mobile/`, `844×390` & `800×360`):** Verify `#artificers-portrait-gate` (`390×844` → hides in landscape), `≥ 44×44` CSS px target audit (`UI-8`), `panel.mobile.editor_gate` on World Canvas & Wardrobe, `#artificers-kb-bar` (`font-size >= 16px`), `?room=` deep-link prefill, multi-touch `hold.hud.touch.left/right/hover`, open-arena slingshot deadzone abort & cast, 2-finger pinch-zoom with zero accidental cast, seven-spell dock, and 2-tap `btn.hud.touch.pass`.

## Shared Practice

`btn.practice.return_lab` leaves Practice immediately and returns to the Lab.
It is labelled “Back to Lab” on desktop and “Lab” in compact mode. Pause also has a way back.
Leaving returns only the local player. Editing steps them out until they save or discard.
An anvil marks a crafting spot when the player can be identified unambiguously.

## First Lab visit

The nameplate uses `modal.welcome`. The player can submit `input.welcome.name` with Enter or
`btn.welcome.enter`, or keep the generated name with `btn.welcome.guest`. The screen includes
`readout.welcome.notice`. When the visit comes from a new party invite, `btn.welcome.solo`
declines without joining. All choices use the same pointer and touch paths as the other panels.
