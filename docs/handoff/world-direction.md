# World Direction — Post-Civilization Runic Artifice & The Simulator

**Owner:** Creative Lead (Neon)
**Supersedes:** "Occult Noir *Noita*" world framing across `AGENTS.md`, `docs/creative-design.md`, and `docs/ui-and-audio-spec.md`
**Status:** Operator-approved creative lock — official title **`Runebreak`** and soundtrack model **`ACE Music V1 Flash`** locked (2026-12-12)

---

## 0. Canonical Backstory & World Pillar

> *On a post-civilization planet, a group of travelers uncover an ancient world of lost magic. They discover the language of the ancients. They call themselves **Artificers**. Through this language of mysterious **Runes** they learn to construct spells for all manner of work. However, the fun sorts of work involve testing the limits of their power. And so, through a difficult construction of runes, they invent a **Simulator**. Any may enter, and try their masterful creations.*

### How Every Game System Unifies Inside This World
- **Artificers:** Curious, resourceful travelers scavenging ancient ruins and wearing salvaged gear (painted in **Wardrobe**).
- **Runic Spellcraft (`5+2`):** Chaining ancient **Runes** left-to-right into 5 Standard Spells + 2 **Ultimate Spells** amplified by forbidden **Apex Runes**.
- **The Runic Simulator:** Explains *everything* naturally — why Artificers can blow themselves up for laughs with wildly OP chain reactions (`AGENTS.md` Rule 12), paint custom worlds (`World Canvas`), test crazy builds (`Trial Lab` / Sandbox), auto-share libraries in a Lobby, and browse the **Community Gallery**.
- **Rule 11 discipline:** Lore is felt through palette, rune glyphs, framing, and music — **never** through wordy lore dumps or modal popups.

---

## 1. Art Direction, Palette & UI Theme (`content/theme.ron`, `content/render.ron`)

**Aesthetic Anchor:** **Post-Civilization Runic Artifice** — *Noita*'s merciless every-pixel elemental physics meeting *Hyper Light Drifter* / *Tunic*'s glowing carved runes in weathered ancient stone ruins and *Nausicaä* / *Laputa*'s salvaged bronze-and-copper traveler craft.

### 1.1 `content/theme.ron` Palette Shift (Same Token Keys — Zero Rust Key Breakage)
Retains dark, high-contrast grounds so glowing falling-sand Fire, Acid, Lava, Electricity, and Oil stay 100% readable while shifting from cold 1930s gangster-alley navy into **weathered basalt, patinated iron, salvaged bronze, sun-bleached limestone, and luminous ancient turquoise-cyan runes**:

| Existing Token Key | Old (Occult Noir) | **New (Runic Artifice)** | Role in New World |
| :--- | :---: | :---: | :--- |
| `noir.void` | `#090A0F` | **`#0A0C10`** | Deep monolith void / scrim |
| `noir.slate_bg` | `#12151E` | **`#14181F`** | Weathered basalt slab background |
| `noir.slate_panel` | `#1A1E2B` | **`#1C232C`** | Simulator console / carved ruin panel |
| `noir.ink_border` | `#2B3042` | **`#303C47`** | Patinated iron-slate seam |
| `noir.brass` | `#B89352` | **`#C49A54`** | Salvaged artificer bronze |
| `noir.brass_bright` | `#E4C07A` | **`#F2D086`** | Charged solar rune-gold (active focus & Ultimates) |
| `noir.parchment` | `#E6DEC8` | **`#EDE5D2`** | Sun-bleached limestone primary text |
| `noir.ash_text` | `#9CA3B8` | **`#95A6B3`** | Weathered stone-dust secondary text |
| `noir.crimson_wax` | `#C93636` | **`#D9483B`** | Ancient vermilion (danger, self-dmg & Ultimate flare) |
| `noir.sigil_cyan` | `#46E0D8` | **`#3EEAD8`** | **Living ancient rune cyan** (signature Simulator glow) |
| `noir.acid_ok` | `#84E84B` | **`#8CE854`** | Alchemical emerald-acid (ready / ok) |
| `noir.amber_warn` | `#F0A53A` | **`#F5AD3B`** | Molten amber (Retreat / warnings) |

- **Typography (`content/theme.ron`):** Keep `PixelifySans-Variable.ttf` as our crisp body font. Flag a dedicated small polish pass to evaluate replacing blackletter `Jacquard12-Regular.ttf` with an OFL carved geometric pixel display font (e.g. `Silkscreen` or `Pixelify Sans Bold` uppercase with flanking procedural rune ticks) so display headers feel ancient-runic rather than 1930s gothic — keeping `Jacquard12` untouched until that pass is visually verified so layout metrics never break mid-wave.

### 1.2 `content/render.ron` & Simulator World Framing
- **Sky backdrop (`backdrop`):** Shift from midnight noir (`#0A0C12 / #141824 / #1B2030`) to **post-civilization twilight ruins**:
  - `zenith: "#0B0F17"`, `mid: "#151E28"`, `horizon: "#222E38"` *(stays strictly `8–19%` luminance so glowing sand & spells pop cleanly)*.
- **Parallax ruins (`backdrop.rs`):** Evolve distant skyline silhouettes from 1930s spires to **broken ancient monoliths, colossal weathered arches, leaning obelisks, and faint drifting cyan rune-dust motes**. Keep subtle atmospheric drizzle (`rain.color: "#88A0AD"`, `rain.density: 28`) as calm ruined-world mist.
- **Warm rim light (`warm_rim`):** `tint: "#F2D086"` on `[Wood, Dirt]`.
- **Diegetic Simulator Aperture Border:** Frame the outer edge of the playable arena with a subtle `2 px` basalt edge + **`#3EEAD8` (40% alpha) glowing corner rune brackets** and tiny cardinal calibration notches — immediately communicating *"you are inside the Artificers' Runic Simulator"* without cluttering a single interior pixel.
- **4 Starter Artificer Archetypes (same `16×20` pixel silhouettes, evolved names/flavor):**
  1. **Wayfarer** *(was Lamplighter)* — wide-brimmed nomad hood + salvaged bronze lantern + cyan rune scarf.
  2. **Scribe** *(was Plague Alchemist)* — pale ceramic dust-mask + reagent hip vial + rune satchel.
  3. **Forger** *(was Cinder Friar)* — heavy bronze-trimmed hood + glowing ember collar.
  4. **Seer** *(was Wax-Seal Medium)* — weathered cloak + glowing vermilion rune seal + brass monocle.

---

## 2. Menu & Match Framing (Entering the Simulator) + Copy Map

Zero added screens or UI clutter (`AGENTS.md` Rule 11):

| Screen / Element | Old Copy | **New Copy (Runic Simulator)** |
| :--- | :--- | :--- |
| Title tagline | `occult noir alchemy duels` | **`ancient runes · chaotic trials`** |
| Title Tier 1 (Play) | `Quick Duel (vs Bot)` / `Create Room` / `Join Room` | Keep **`Quick Duel`** (`vs Bot`), **`Create Room`**, **`Join Room`** *(crystal clear!)* |
| Title Tier 2 (Workshop) | `Spellforge` / `World Canvas` / `Wardrobe` / `Alchemy Lab` | **`Spellcraft`** / **`World Canvas`** / **`Wardrobe`** / **`Trial Lab`** *(+ `Community Gallery`)* |
| Default guest name | `Occultist-1234` | **`Artificer-1234`** |
| Player class / unit | `Wizard` / `Edit Wizard` | **`Artificer`** / **`Edit Artificer`** |
| Loadout / slots | `Wand 1–4` / `Edit Spellbook` | **`Spell 1–5` + `Ult 1–2`** / **`Edit Spellbook`** |
| Wardrobe held slot | `Wand` | **`Focus`** (`Hat` / `Robe` / `Focus` / `Tombstone`) |
| Match HUD | `Your Turn`, `Retreat!`, `▼ YOU`, `<Name>'s Turn` | Keep exact U1/U2 clarity unchanged! |
| Post-Match | `Winner` / `Rematch` / `Main Menu` | `<Name> Prevails!` / `Rematch` / `Exit Simulator` *(or `Main Menu`)* |
| Profile Feats (`Prof-1`) | `Grimoire Feats` (`of the Black Lamp`, `of the Acid Vat`, `Chain Alchemist`, `Grimoire Author`) | **`Runic Feats`** — refresh noir-only titles: `of the Black Lamp` → **`Rune-Igniter`**, `of the Acid Vat` → **`Alkahest Scribe`**, `Chain Alchemist` → **`Chain Artificer`**, `Grimoire Author` → **`Codex Author`** *(keep `the Initiate`, `Storm-Bound`, `the Unquenched`, `Tide-Walker`, `"Mind the drop."`, `"It worked in rehearsal."`)* |

---

## 3. How Runes Appear in Spellcraft (`5+2`)

Make the **Language of the Ancients** visually tactile without sacrificing instant readability:
1. **Procedural Pixel Rune Glyphs (`crates/client/src/ui_view/theme.rs`, 100% original 1-bit nearest-sampled bitmaps — Rule 10 clean):**
   - Every module (`content/modules.ron` `0..=25`) carries a crisp angular **7×7 carved pixel rune** (inspired by geometric runic languages like *Tunic* / *Hyper Light Drifter* — no real-world script issues):
     - **Delivery Runes (`#3EEAD8` cyan):** distinct directional/vessel glyphs (Bolt, Lob, Bomb, Flask, Brush, Arc, Saw, Drill, Mine).
     - **Trigger Runes (`#F5AD3B` amber):** Impact burst, Fuse hourglass, Apex chevron.
     - **Modifier Runes (`#F2D086` solar gold):** Tri-prong (`triple_cast`), Ricochet (`bouncy`), Anvil (`heavy_mortar`), Surge (`knockback_surge`), Wake (`material_trail`), Crystal (`cryo`), Bore (`digging_aura`), Seeker (`homing_drift`).
     - **Apex / Ultimate Runes (`9×9` double-stroke `#FFD059` gold / `#D9483B` vermilion + crown frame):** `cluster_nova` (5-point starburst), `cataclysm_charge` (shattered sigil), `abyssal_homing` (twin-orbit eye), `brimstone_wake` (molten bore-fang), `meteor_orb` (falling star), `alchemical_deluge` (overflowing monolith chalice).
2. **Runic Sentence Rail in Spellcraft:**
   - Connect consecutive occupied slots on the 5-slot Cast-Chain rail with a crisp `2 px` glowing circuit line (`#3EEAD8` on Standard `1–5`, `#FFD059` on Ultimate `U1`/`U2`) so crafted spells read left-to-right like a glowing runic formula — while every card still displays its plain-English name and point cost.
3. **Diegetic Cast Rune Ring (`crates/client/src/juice.rs`):**
   - On `SimEvent::Cast`, flare a brief (`250 ms`) pixel-crisp **16×16 glowing rune circle** (element-tinted on Standard spells; **24×24 double gold-vermilion rune halo** on Ultimate slots `5..=6`) at the Artificer's Focus tip as the spell launches!

---

## 4. Audio & Soundtrack Direction *(LOCKED — ACE Music V1 Flash, operator 2026-12-12)*

### 4.1 Locked Soundtrack Model & Musical Identity
- **Locked Soundtrack Model (operator, 2026-12-12):** **`ACE Music V1 Flash`** is Runebreak's official soundtrack model for all in-game music tracks.
- **Retired for In-Game Tracks:** **ACE-Step** (1.5 XL Turbo), **MiniMax-Music3**, and **Fable-composed / procedural-only music** are retired for in-game soundtrack cues. Procedural WebAudio (`audio.js`) and native synth (`audio::synth`) remain active for all in-game SFX, ambient atmosphere, and offline/unfetched fallback.
- **Retire Aesthetic:** 1930s occult-noir jazz, smoky lounge clubs, upright walking bass, brushed jazz drums, noir sax/detective tropes.
- **Adopt Aesthetic:** **Playful-Mysterious Post-Civilization Runic Artifice & Chaotic Simulator** (*Hyper Light Drifter* × *Risk of Rain* × *Noita* × *Tunic* × *Sable*):
  - **Palette:** Warm synth-acoustic textures — tape-worn analog synth pads + resonant plucked hammered dulcimer / marimba / kalimba (ancient stone & salvaged bronze resonance) + deep warm sub-bass + sparkling crystalline runic arpeggios + punchy kinetic percussion in combat.
  - **Arc:** Ancient wonder on Menu → focused, tactile tinkering in Crafting → expansive ruined-world curiosity in Exploration → kinetic, mischievous experimental groove in Match → runaway runic reactor overdrive in Sudden Death → shimmering major-ninth ancient chord swell on Victory → wry simulator power-down cadence on Defeat.
- **Mastering & Distribution:** All **7 soundtrack slots** are strictly instrumental, loudness-normalized to **`-18 LUFS`**, shipped as lazy-fetched `.m4a` on Web and bundled `.ogg` Vorbis on Native (`docs/handoff/native-spec.md` §3.3), with full model attribution and license recorded in the repo (`AGENTS.md` Rule 10).

### 4.2 The 7 Locked Soundtrack Slots (All Instrumental — ACE Music V1 Flash)

**Prompting rule (operator guidance, 2026-12-12):** Keep prompts loose and evocative — paint the **Runebreak** world and what each cue is *for*, then let **ACE Music V1 Flash** exercise real musical creativity. Keep `instrumental` / `no vocals`; do **not** prescribe exact BPMs, exact keys, rigid instrument checklists, or studio production specs.

1. **`menu` (Seamless loop, ~60 s — Title & Lobby):**
   > `"Instrumental video game menu theme for Runebreak: travelers on a quiet post-civilization planet uncovering glowing ancient ruins and forgotten runic magic. Curious, mysterious, warm, and inviting — the calm sense of wonder before stepping into an ancient simulator to experiment. Seamless loop, no vocals."`
2. **`match` (Seamless loop, ~75 s — Live Artificer Duels):**
   > `"Instrumental video game battle theme for Runebreak: rival artificers testing wildly chaotic runic spells inside an ancient simulator. Playful, mischievous, energetic, and kinetic — clever experimentation meeting absurd chain-reaction mayhem, with space for explosions and spell effects to breathe. Seamless loop, no vocals."`
3. **`sudden_death` (Seamless loop, ~45 s — Rising Hazard Climax):**
   > `"Instrumental video game climax theme for Runebreak: the ancient runic simulator is overloading as rising lava consumes the arena. Urgent, exhilarating, runaway magical chaos and high-stakes spectacle as artificers scramble for survival. Seamless loop, no vocals."`
4. **`victory` (Short one-shot sting, ~5 s — Match Won):**
   > `"Instrumental short video game victory fanfare for Runebreak: triumphant ancient magic resolving in a bright, celebratory, wonder-filled flourish after winning a chaotic runic trial. No vocals."`
5. **`defeat` (Short one-shot sting, ~4 s — Match Lost):**
   > `"Instrumental short video game defeat sting for Runebreak: wry, playful, bittersweet power-down moment as an ancient runic simulator resets after a wild experiment backfires. No vocals."`
6. **`crafting` (Seamless loop, ~60 s — Spellcraft, Item Anvil, World Canvas & Pixel Wardrobe):**
   > `"Instrumental video game workshop theme for Runebreak: artificers hammering salvaged bronze charms on an ancient anvil, painting arenas, and chaining glowing runes together. Playful, mysterious, warm, and focused — cozy synth-acoustic tinkering curiosity with subtle rhythmic momentum. Seamless loop, no vocals."`
7. **`exploration` (Seamless loop, ~60 s — Trial Lab, Replay Viewer & Community Gallery):**
   > `"Instrumental video game exploration theme for Runebreak: wandering through sunlit weathered ruins, studying archived simulator replays, and testing strange elemental reactions in a quiet ancient lab. Expansive, wistful, mysterious, and warmly atmospheric. Seamless loop, no vocals."`

### 4.3 Procedural SFX Preserved Alongside Soundtrack (`content/audio.ron`)
- Keep all elemental chaos SFX (blasts, fire, acid, lightning, hover, footsteps) procedural and responsive to sim telemetry.
- Nudge `ui_hover` / `ui_click` / `ui_page` toward **carved stone-and-crystal rune chimes** (resonant bandpass ping + tactile bronze click), voice **`ultimate_cast`** as a **charged ancient monolith chord + crackling arc + crystalline ring** (`priority: 95`, ducks ambience `400 ms`), and add **`anvil_strike`** (Spellcraft item anvil) and **`respawn_beam`** (pick-anywhere respawn drop).

---

## 5. Official Game Title — **Runebreak** *(LOCKED, operator 2026-12-12)*

**Locked Title:** **`Runebreak`** *(permanently locked by operator 2026-12-12 — no longer provisional; replaces legacy `"Brimstroke"` across UI, docs, and branding; live at `runebreak.fly.dev`; crate and folder names stay title-neutral `spellpaint`).*
- Captures both halves of the backstory in one electric, two-syllable word: **ancient Runes** + **breaking the limits of power** inside the Simulator (shattering arenas, breaking physics, wildly OP chain reactions).

---

## 6. Alignment Status (Applied Across Canonical Specs)

- `docs/creative-design.md`, `docs/ui-and-audio-spec.md`, `docs/playtest/rules-primer.md`, and `docs/tech-architecture.md` §3.6 are aligned to **Runebreak**, **Post-Civilization Runic Artifice & The Simulator**, **Artificer**, **5+2 Spellcraft** (`5 Standard + 2 Ultimate`), **Rune** (player-facing), **Trial Lab**, **Focus**, **Artificer-1234**, and the locked **ACE Music V1 Flash** 7-slot soundtrack.
