# Crafted items: contract spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12, with Neon's (`ae3cb452`) templates,
anvil scene and effects. Status: **locked, nothing built.** This file is the detail behind
`docs/handoff/artificer-spec.md` §13.

**SIM 34 update.** The unnamed layouts below remain readable and keep their original field order. Books with any per-shortcut title use `[4] ++ postcard(SpellbookDoc)` and the `arb4.` prefix, with or without custom paint. Removing the last override restores the lowest applicable format. The old book layout in formats 2 and 3 ends after Swift. The new one adds seven strings, empty for automatic titles. See [the format overview](../tech-architecture.md#36-ugc-formats).

## 0. Decisions

| Decision | By |
| :--- | :--- |
| An Artificer crafts **items** (jewelry and armor) and sets runes into them; the item casts the spell. Seven items: five regular, two Legendary. Items can be pixel-painted. In Spellcraft the Artificer hammers the item on an anvil. Items show effects driven by their runes | operator |
| **Slots 5 and 6 are the Legendary slots.** Item type and sprite are free in every slot; "Make Legendary" swaps an item into slot 5 or 6. No mask in `Spellbook`. Revisited only if the operator asks for a mask before `SB-0` | lead, Fable, Neon |
| Sprites are **16×16** in the skin's pixel encoding, at least 16 opaque pixels | lead, Neon |
| **"Rune"** is the player-facing word for a module, in copy and ids; Rust types and `content/modules.ron` keep `Module` | lead |
| Painted items ship later as an additive unit; nothing is reserved in `SB-0` or `Prof-1` | Fable, lead |

**Unchanged by all of this:** the sim, `sim::Spellbook`, `SIM_VERSION`, replays, the profile
format, and the keys (`1`–`5`, `6`/`E`, `7`/`R`).

## 1. What is needed before the items unit

Three small rules in units that are already scheduled:

1. **`SB-1`, decoder rule:** `content::spellbook_from_bytes` accepts every earlier spellbook
   format it can up-convert without loss. Then `arb2.` codes and stored format-2 books keep
   working when format 3 arrives.
2. **`Codec-1`, reusable pixels:** the indexed-pixel codec and validator are built as one piece
   that takes a width and height: values `0` transparent, `1..=24` the frozen curated palette,
   `25..=31` seven custom RGB colours (profiles-spec §1). Skins use it for their four layers;
   items will use it at 16×16.
3. **`SB-3`, wording and swap:** all copy says "rune", and the ids are `card.craft.rune.*` and
   `slot.craft.rune.*`. "★ Make Legendary" (`btn.craft.toggle_legendary`) can ship here already,
   because it only reorders the book (§3).

## 2. Stored form: spellbook format 3

```rust
// content
pub const SPELLBOOK_FORMAT: u8 = 3;
pub struct SpellbookDoc { pub book: sim::Spellbook, pub looks: Option<ItemLooks> }
pub struct ItemLooks    { pub custom: [[u8; 3]; 7], pub items: [ItemLook; 7] }   // index = slot
pub struct ItemLook     { pub kind: u8, pub pixels: Option<Vec<u8>> }            // 256 values when painted
```

- Bytes: `[3] ++ postcard(SpellbookDoc)`. Share code `arb3.` + hex.
- **The encoder writes the lowest format that can hold the document.** A book whose seven items
  are all the default template for their slot, unpainted, has `looks: None` and is written as
  format 2, byte for byte as today. Unpainted books therefore stay small, stay readable by older
  builds and still deduplicate against older copies.
- `sim::Spellbook` is not touched. `validate_spellbook` reads `book` only.
- **Validation of `looks`** (in `content`, with the `Codec-1` pixel validator): each `kind` is a
  known template; a painted item has exactly 256 values, each at most 31, with at least 16 not
  transparent. No decompression happens inside an item.
- **A `looks` that fails validation is dropped and the book is kept**, with a note in the import
  report. Bad art must not cost a player the build. "Fails" here means broken pixels: a painted
  item without exactly 256 values, a value above 31, or fewer than 16 opaque pixels.
- **An unknown `kind` is not a failure in a stored profile** (Fable, 2026-12-14). It means a newer
  build made the book. The reader (`content::profile::decode`) keeps the item's bytes exactly as
  they are and lists the item as "needs attention"; it never rewrites or strips them, or an old
  tab would erase art saved by a new one (profiles-spec §2.2: a reader writes back what it does
  not know). Every item's pixels are still checked, the unknown one included, and broken pixels
  in any of them still drop the `looks`.
  **The rule for a client is preservation, and it may meet it in either of two ways:** shelve
  the book, or open it for editing with the slot's default template drawn in place of the
  unknown item, while keeping that item's raw `kind` and pixels and writing them back on every
  save that does not repaint that same item (`decode_stored_book` / `encode_stored_book`).
  Before the first template beyond `kind` 11 ships, a client that takes the second way must mark
  such an item in the editor as made in a newer version, so a player does not paint over art
  they cannot see.
  In a share bundle or share code, which is a one-time import, an unknown `kind` drops the
  `looks` and keeps the book, as above.
- Sizes: a painted item is 256 bytes; a fully painted book is about 2 KB, inside the 4 KiB cap of
  a profile spellbook item. A book with more than one or two painted items no longer fits an
  inline `#share=` link and goes by short link or file (profiles-spec §10.2).
- If items ever get a player-typed name, it goes in `ItemLook`, never in `Spellbook`.

**Templates (`kind`, append-only; Neon):**

| `kind` | Template | Default for |
| :--- | :--- | :--- |
| 0 | Signet Ring | slot 1 |
| 1 | Amulet | slot 2 |
| 2 | Gauntlet | slot 3 |
| 3 | Circlet | slot 4 |
| 4 | Pauldron | slot 5 |
| 5 | Mantle | slot 6 (Legendary 1) |
| 6 | Talisman | slot 7 (Legendary 2) |
| 7 | Brooch | |
| 8 | Bracer | |
| 9 | Buckler | |
| 10 | Lantern | |
| 11 | Mask | |

Any template or custom art may sit in any slot. The template sprites are bundled content; their
source and license are recorded (AGENTS rule 10). The ids join `content/frozen_ids.ron`.

## 3. Legendary items

- An item is Legendary because it is in slot 5 or 6. Nothing else marks it.
- **"★ Make Legendary"** on a regular item asks which of the two Legendary items to swap with,
  then exchanges the two slots completely: `kind`, pixels and runes. The book is stored in the
  new order.
- The item moved down may hold runes a regular slot does not allow (an `ultimate_only` rune, or
  more than 10 points). **Nothing is removed silently.** `validate_spellbook` reports
  `err.craft.ultimate_only` or `err.craft.spell_over_budget` as usual, and
  `btn.craft.strip_apex` ("Strip Apex Runes") fixes it in one tap.
- A swap needs no format: it works on a format-2 book too.

## 4. In a match

- The looks travel as a **cosmetic blob referenced by hash**, like the skin:
  `[LOOKS_FORMAT = 1] ++ postcard(ItemLooks)`, at most 2 KiB. Clients validate it; a seat whose
  blob is missing or invalid shows templates. The sim never reads it.
- The seat's match data gains the hash (a field beside the skin hash) and the lobby gains the
  matching operation. That is a `PROTO_VERSION` bump in the unit that builds it. The lobby state
  grows by one hash per seat, which keeps it small in large rooms.
- **Saving a build from a match or the Party shelf** (`replays-and-inspect-spec.md` §1) builds
  the `SpellbookDoc` from the seat's spellbook and its looks blob, so the art comes with the
  runes, under the same `Provenance::Player` credit.
- Bots, LLM observations, the cast log and replays do not use looks. A replay embeds the looks
  blobs it references, like skins.

## 5. Presentation (Neon; `client`, `ui`, no stored data)

- **Anvil scene** in `screen.spellcraft`: a 128×96 nearest-sampled pane showing the player's
  Artificer skin swinging a hammer onto an anvil that holds the current item, with an
  `anvil_strike` sound, sparks and a rune ring when a rune is edited or the book is saved. It
  shares the pane with the test box.
- **Painter:** `btn.craft.paint_item` turns the right pane into a 16×16 painter that reuses the
  Wardrobe tools.
- **Rune effects, three channels,** computed on the client from the slot's compiled runes:
  (A) an elemental surface aura; (B) three to six micro-particles (embers, acid droplets, fumes,
  frost glints, small arcs, fuse sparks); (C) an accent for modifiers and triggers (orbiting rune
  dots, homing ticks, a gravity pulse). In the HUD dock an icon shows at most three subtle pixels
  of effect and pauses while on cooldown.
- The effects are a function of the runes alone, so they are identical for every viewer and need
  no data, no protocol and no sim support.

## 6. Units

| Unit | Content | Rough size |
| :--- | :--- | :--- |
| **Items-1** content | format 3, `ItemLooks`, the encoder rule, validation, template sprites, tests and fuzz | 1 week |
| **Items-2** ui + client | painter, anvil scene, dock and inspect icons, rune effects, suites | 2 weeks |
| **Items-3** room | looks blob by hash in a match, save-with-art from inspect and Party | 3–4 days |

After `Codec-1` (the pixel codec) and `SB-3`. Independent of `Prof-1`, Lives and the play modes.
The Gallery, when it ships, draws a book's seven icons in its card and validates `looks` with the
same code.

## 7. Unverified

- Sizes are rough estimates.
- Whether seven effect-animated icons in the dock cost anything measurable on a phone.
