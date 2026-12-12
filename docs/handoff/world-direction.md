# World Direction — Post-Civilization Runic Artifice & The Simulator

**Owner:** Creative Lead (Neon)
**Supersedes:** "Occult Noir *Noita*" world framing across `AGENTS.md`, `docs/creative-design.md`, and `docs/ui-and-audio-spec.md`
**Status:** Creative lock — ready for PM commit & staged visual/audio rollout *(provisional title review in §5 awaits operator decision via Concierge)*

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

## 4. Audio & Next Music Iteration Direction (Ready for `picks.json`)

### 4.1 New Musical Identity
- **Retire:** 1930s occult-noir jazz, smoky lounge clubs, upright walking bass, brushed jazz drums, noir sax/detective tropes.
- **Adopt:** **Post-Civilization Runic Artifice & Chaotic Simulator** (*Hyper Light Drifter* × *Risk of Rain* × *Noita* × *Tunic* × *Sable*):
  - **Palette:** Warm tape-worn analog synth pads + resonant plucked hammered dulcimer / marimba / kalimba (ancient stone & bronze resonance) + deep warm sub-bass + sparkling crystalline runic arpeggios + punchy driving electronic/hand-drum percussion in combat.
  - **Arc:** Ancient wonder on Menu → kinetic, mischievous experimental groove in Match → runaway runic reactor overdrive in Sudden Death → shimmering major-ninth ancient chord swell on Victory → wry simulator power-down cadence on Defeat.

### 4.2 Ready-to-Render Prompts for Next Music Demo Iteration (All Strictly Instrumental, Zero Vocals)
1. **`menu` (Seamless Loop, `90 BPM`, `~60 s`):**
   > `"Instrumental atmospheric post-civilization sci-fantasy synth-acoustic soundtrack, 90 BPM, D Dorian, warm tape-worn analog synth pads, resonant hammered dulcimer and kalimba plucks evoking ancient glowing runes in weathered stone ruins, gentle pulsing warm sub-bass, subtle crystalline chime arpeggios, mysterious yet inviting sense of discovery and wonder, spacious headroom, clean seamless loop, no vocals, no lyrics"`
2. **`match` (Seamless Loop, `118 BPM`, `~75 s`):**
   > `"Instrumental energetic indie action-strategy video game soundtrack, 118 BPM, D minor, playful punchy fusion of warm retro analog synths, crisp pitched wooden marimba and metallic bronze percussion, funky syncopated synth bassline, sparkling arpeggiated arcane rune leads, mischievous laboratory energy like Risk of Rain meets Hyper Light Drifter and Noita, driving steady groove with clear headroom for game SFX, clean seamless loop, no vocals, no lyrics"`
3. **`sudden_death` (Seamless Loop, `138 BPM`, `~45 s`):**
   > `"Instrumental urgent high-energy climactic video game battle soundtrack, 138 BPM, D Phrygian, distorted analog synth bass ostinato, relentless driving percussion with metallic anvil hits and resonant drums, soaring bright crystalline lead synth arpeggios and warm brass-synth stabs, runaway ancient rune reactor meltdown energy, chaotic exhilarating tension, clean seamless loop, no vocals, no lyrics"`
4. **`victory` (One-Shot Sting, `~5 s`):**
   > `"Instrumental triumphant ancient sci-fantasy video game victory fanfare stinger, 5 seconds, bright shimmering major-ninth chord swell on warm analog brass synth, sparkling crystalline rune arpeggio resolving cleanly with resonant bronze bell shimmer and warm sub-bass hit, crisp decay tail, no vocals"`
5. **`defeat` (One-Shot Sting, `~4 s`):**
   > `"Instrumental wry mysterious video game defeat stinger, 4 seconds, descending warm analog synth chord powering down like an ancient rune simulator resetting, gentle muted marimba cadence and soft metallic chime tail, playful bittersweet tone, no vocals"`

### 4.3 Light Procedural SFX Tweaks (`content/audio.ron`)
- Keep all elemental chaos SFX (blasts, fire, acid, lightning, hover, footsteps) as-is.
- Nudge `ui_hover` / `ui_click` / `ui_page` slightly toward **carved stone-and-crystal rune chimes** (resonant bandpass ping + tactile bronze click), and voice the new **`ultimate_cast`** patch as a **charged ancient monolith chord + crackling arc + crystalline ring** (`priority: 95`, ducks ambience 400 ms).

---

## 5. Title Evaluation — Does "Brimstroke" Still Fit? *(Operator Decision Needed)*

**Honest Creative Verdict:** **Provisional title `"Brimstroke"` no longer cleanly fits the new world — I recommend considering a rename before launch, while leaving the call 100% to the operator** (zero unilateral renames; crate/folder names remain title-neutral `spellpaint`).
- *Why:* `"Brimstone"` carries strong gothic/occult hellfire baggage from the retired "occult noir" theme, and `"stroke"` leans toward "painting app" rather than "ancient-rune Artificer Simulator" (especially after shifting to 5+2 Runic Spellcraft).

### Proposed Candidates (Operator Pick)
1. **Top Pick — `Runebreak`** *(2 syllables, punchy, distinctive)*
   - Captures both halves of the backstory in one electric word: **ancient Runes** + **breaking the limits of power** inside the Simulator (shattering arenas, breaking physics, wildly OP chain reactions). Zero gothic/noir baggage and distinct from RuneScape/Minecraft.
2. **Alternative A — `Runework`**
   - Echoes the operator's exact phrasing (*"construct spells for all manner of work — especially the fun sorts of work"*). Warm, tactile, Artificer-craft forward (*Clockwork* meets ancient magic).
3. **Alternative B — `Artifex`**
   - Bold, mythic single-word title centering the **Artificer** class and post-civilization wonder (sits naturally beside *Noita*, *Tunic*, *Sable*).
4. **Alternative C — Keep `Brimstroke`**
   - Zero rebranding churn (already live on `brimstroke.fly.dev` and `github.com/intendednull/brimstroke`) if the operator already feels attached to the fiery alchemy + brushstroke energy.

---

## 6. Ready-to-Commit Doc Update Snippets (For Opus PM)

### Replacement Opening Paragraph for `AGENTS.md`
> **What it is:** a free, turn-based 2D browser PvP party sandbox. *Noita*-style reactive falling-sand world, *Worms*-style move/aim/cast turns with a short live retreat window, and **Artificers** who craft modular **5+2 Spellbooks** from ancient **Runes** and test the limits of their power inside a **Runic Simulator**. Look and sound: **"post-civilization runic artifice"** — weathered ruins, salvaged bronze, and glowing ancient runes backed by warm synth-acoustic music. Provisional title **Brimstroke** *(title review open)*; crate and folder names stay title-neutral.

### Key Alignment Notes for `docs/creative-design.md` & `docs/ui-and-audio-spec.md`
- Replace all `"occult noir"` / `"1930s gaslamp"` / `"noir jazz"` aesthetic framing with **Post-Civilization Runic Artifice & The Simulator** (§0–§4 above).
- Replace `"Wizard"` → **`Artificer`**, `"Wand"` → **`Spell`** (`5 Standard + 2 Ultimate`), `"Spellforge"` → **`Spellcraft`**, `"Alchemy Lab"` → **`Trial Lab`**, `"Wardrobe Wand"` → **`Focus`**, `"Occultist-1234"` → **`Artificer-1234`**.
- Adopt updated `content/theme.ron` / `content/render.ron` palette hexes, Simulator corner-bracket border, procedural 7×7/9×9 pixel Rune glyphs, and new synth-acoustic music prompts (§1, §3, §4).
