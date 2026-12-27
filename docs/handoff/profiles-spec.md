# Profiles & optional cloud save: technical spec

Author: Fable (technical designer, `b08eb958`), 2026-12-12. Status: **spec, nothing built.**
Owner of this file: Fable, except §6, which is Neon's (`ae3cb452`) to fill in.

## 0. Decisions this spec implements

Operator decisions (via the Concierge and the lead, 2026-12-12):

1. **Phase A (`Prof-1`) then Phase C (`Prof-2`).** Real browser persistence and a portable
   `.artificers` profile file first; then optional cloud save on Tigris with an anonymous sync key.
   No database. No OAuth or passkeys now.
2. **No browser-side encryption.** Profiles are stored as plaintext. Profiles hold no personal data
   beyond display names: the player's own, and the display names of players or gallery authors
   credited on creations the player saved from them (§2.2).
3. **Artificers profiles are local to the current origin.** A different host cannot read the
   previous host's browser storage. Changing the database name or storage keys can also make
   previous data inaccessible. File compatibility is defined by the profile reader. See
   [Artificers names](artificer-spec.md#12-artificers-names).
4. **Progression is honor-system.** All gameplay is unlocked from the first tick. Grimoire Feats and
   lifetime stats live in the profile and are identical for guests and synced players. Editing the
   file to unlock things is allowed.
5. **Gates.** The sync-key auth and `/api/profile` get a critical security review before shipping
   (§8). The Tigris bucket and credentials are provisioned through the Concierge when Phase C is
   ready; credentials move as file paths and Fly secrets only.

Fixed properties, both phases:

- **No `SIM_VERSION` or `PROTO_VERSION` change.** Profiles never enter a match: the lobby already
  carries each seat's skin and spellbook. (Party sharing, §10.4, is a later unit with its own
  `PROTO_VERSION` bump.)
- **Accounts stay optional.** Every feature except cross-device sync works for a guest, offline.
- **One format, one merge.** The exported file, the browser store and the cloud object are the same
  bytes. File import, another open tab and cloud sync all use the same merge function.

Out of scope: showing a title or seat colour to other players (a lobby protocol change, to schedule
separately), sign-in providers, sharing a profile itself between players (sharing creations is
§10), recovery of a lost sync key.

## 1. Data model and caps

A profile is a set of **items** (creations), a few **fields** (single values), **stats** and
**feats**.

| Part | Content | Cap |
| :--- | :--- | :--- |
| Items: spellbooks | `content::spellbook_bytes(book)`: `[SPELLBOOK_FORMAT = 2] ++ postcard(sim::Spellbook)`, the 5+2 form of `docs/handoff/artificer-spec.md` §4. A book with painted or non-default items is `[3] ++ postcard(SpellbookDoc { book, looks })` (`content::items`, `docs/handoff/items-spec.md` §2); the writer uses the lowest format that holds the book. **Item looks are stored here, in the book's own item, never in a field**: they then follow the book through merge, conflict copies, slots, deletion and sharing (Fable, 2026-12-14). A `looks` that fails validation is dropped and the book is kept | 128 live, 4 KiB each |
| Items: skins | the skin document bytes (see "Item byte forms" below) | 64 live, 16 KiB each |
| Items: maps | the level document bytes (see "Item byte forms" below) | 64 live, 1 MiB each |
| Fields | display name, synced settings, selections (§2.3) | 32 fields, 4 KiB each |
| Stats | `(StatId, u64)` pairs | 256 |
| Feats | `(FeatId, earned_ms)` pairs | 256 |
| Tombstones (deleted items) | envelope without bytes | 512 |
| **Whole profile, encoded** | | **4 MiB (4 194 304 bytes)** |

A typical profile is 20–100 KB. Share codes, PNG export and share bundles (§10) are the ways to
give a creation to another player.

**Item byte forms.** Two rules, so that no stored item ever needs a migration that loses data:
every item's bytes start with a format version, and every item codec and validator lives in
`content`, because the relay must run the same validation for share uploads (§10.3) and the
gallery and may not depend on `ui`.

- **Spellbooks** meet both rules through `content::spellbook_bytes` / `spellbook_from_bytes`.
- **Skins: the Wardrobe model, moved into `content` behind a format byte** (Neon's final ruling,
  2026-12-12, after comparing both models). Four layers (hat 16×10, robe 12×12, Focus 10×4,
  tombstone 12×14); each pixel is a value 0..=31: `0` transparent, `1..=24` the curated
  occult-noir palette, `25..=31` seven custom RGB colours stored with the skin; an epitaph of at
  most 32 characters; the 40 % core-opacity rule. The shipped Wardrobe keeps using the first
  custom colour only; the other six can be opened in the editor later with no format change.
  - The form is `[SKIN_FORMAT = 2] ++ postcard{layers, custom: [[u8; 3]; 7], epitaph}`, with the
    codec and validator in `content::skin`. It replaces both `ui::docs::SkinDoc::to_bytes()`
    (interim, unversioned, one custom RGBA colour) and `content`'s format-1 skin (a free
    16-colour palette), which was never wired to the UI and is retired.
  - The curated palette's 24 **indices are frozen** like module ids (§2.5): a colour may be
    retuned, never reordered or removed. A skin's validity never depends on the RGB values.
- **Maps:** `content::LevelData::to_blob()` (`LEVEL_FORMAT`, at most 1 MiB). `ui::docs::LevelDoc`
  stays the editor's working document, but its `to_bytes()` form, also interim and unversioned,
  is no longer stored or shared. `crates/client/src/play.rs` already converts between the two.
- **Unit `Codec-1`** (PM: after SB-0..SB-3, beside `Prof-1`'s pure half, before its storage half)
  makes the switch. The model saves and loads the `content` forms. Share-code text for skins and
  maps becomes the same `<prefix>.<hex>` wrapper over the canonical bytes that spellbooks use,
  with the current prefixes `ars2` and `arl1`. Unsupported codes receive a clear message.
  The earlier map import exception is recorded in artificer-spec §12. The PNG
  skin cartridge follows the new model (a foreign colour snaps to the nearest palette entry or
  takes a free custom slot). Tech §3.6 is corrected to match. **If the unit changes the bytes of
  any blob that travels in a room (the skin blob does), it bumps `PROTO_VERSION`,** so a stale tab
  is refused at `Hello` instead of failing to decode another player's skin.

**Never in a profile, the file or the cloud object:** the sync key, the relay seat token
(`artificers.seat.v1`), device-local settings (§2.4), key bindings (`artificers.keys.v1`,
`docs/handoff/seats-and-keys-spec.md` §2), replays. Replays have their own device-local library
and their own file type (`docs/handoff/replays-and-inspect-spec.md`).

## 2. The `.artificers` format (version 1)

### 2.1 Container

All integers little-endian.

| Offset | Size | Field |
| :--- | :--- | :--- |
| 0 | 4 | magic `ARPF` |
| 4 | 2 | `format: u16` = 1 |
| 6 | 2 | `flags: u16`: bit 0 = `BUNDLE` (a share bundle, §10.1); all other bits 0. A reader accepts 0 or 1 and rejects any other value |
| 8 | 4 | `body_len: u32` |
| 12 | `body_len` | `postcard(ProfileBody)` |
| 12 + `body_len` | 8 | `xxh3_64` of every byte before it |

The total length must equal `20 + body_len` exactly and be at most 4 MiB. The checksum detects a
truncated or damaged file. It is not a security feature.

### 2.2 Body

```rust
pub struct ProfileBody {
    pub profile_id: [u8; 16],   // random, minted once per profile; a label, not an identity
    pub stamp: ContentStamp,    // the build that wrote these bytes
    pub written_ms: u64,
    pub fields: Vec<FieldEntry>,
    pub items: Vec<Item>,
    pub stats: Vec<(u16, u64)>, // StatId → value
    pub feats: Vec<(u16, u64)>, // FeatId → earned_ms (earliest wins)
}
pub struct ContentStamp { pub sim_version: u32, pub content_hash: u64 }
pub struct FieldEntry { pub key: u16, pub updated: u64, pub bytes: Vec<u8> }
pub struct Item {
    pub id: [u8; 16],           // random, stable for the life of the creation
    pub kind: ItemKind,         // Spellbook = 0, Skin = 1, Map = 2
    pub slot: Option<u8>,       // where the current fixed-slot UI shows it; None = library only
    pub name: String,           // ≤ 32 chars, no control characters
    pub updated: u64,           // ms since the Unix epoch, strictly increasing per item
    pub deleted: bool,          // tombstone; `bytes` must then be empty
    pub stamp: ContentStamp,    // content the bytes were last validated against
    pub provenance: Option<Provenance>, // where a creation that is not the player's own came from
    pub bytes: Vec<u8>,
}
pub enum Provenance {
    /// Downloaded or remixed from the Community Gallery.
    Gallery { id: [u8; 32], author: String },   // content address; author 1–16 chars
    /// Saved from another player in a match or from the Party shelf.
    Player { name: String },                    // that player's display name, 1–16 chars
}
```

**`provenance` (in format 1; operator 2026-12-12, PM 2026-12-12):** `None` for the player's own
creations. Both variants exist from format 1 so neither the gallery nor match saves need a format
change. It is validated on read like any untrusted field (the text is 1–16 characters with no
control characters), kept unchanged through merge, export and import, and counted as part of the
item's content for change detection.

- **`Gallery`**: `id` is the gallery's content address (SHA-256) of the published item this one
  was downloaded from. `author` is a copy of the publisher's display name at download time, kept
  so the credit shows offline. `Prof-1` never creates this variant; the gallery units do.
- **`Player`**: `name` is the display name of the player the item was saved from, shown as
  "Saved from <name>" (Neon). It is set by the saving client in exactly two places, both of which
  already show that name on screen: the in-match inspect card and cast log, and the Party shelf.
  A share link or file from a friend cannot set it, because a bundle never names its sender (§10.1).
- **One parent, and the first credit stands.** An item that already carries a `provenance` keeps
  it when it is saved again from someone else; `Player` is set only when there was none. Editing
  an item keeps its `provenance`, which then reads as "remixed from".
- **The text is display text and nothing else.** A file edit can forge it, so the relay never
  reads `author` or `name`. When a remix is published the relay takes the credit from its own
  index entry for a `Gallery` id and gives none for `Player`.
- A conflict copy (§4) carries the same `provenance` as the item it was copied from. A tombstone
  carries `None`.
- A `provenance` that fails validation is cleared to `None` and the item is kept (listed in the
  `ImportReport`): a bad credit string must not cost the player the creation.

**Canonical encoding:** `fields` sorted by `key`, `items` by `id`, `stats` and `feats` by id, no
duplicate keys or ids. Equal profiles therefore encode to equal bytes, which sync relies on.

**Extending without a format bump:** new fields, stats and feats get new numeric ids. A reader keeps
entries it does not know and writes them back unchanged. Anything else (a new struct member, a new
`ItemKind`) is `format` 2 with a migration; a reader refuses a `format` newer than its own with
"made by a newer version of the game".

**A new item byte format also needs the container `format` bump** (Fable, 2026-12-14), for
example a spellbook format 4 or a skin format 3. An older build cannot keep an item it cannot
parse: it skips it. If the profile's `stamp` happens to equal that build's (a deploy that changed
code but not `SIM_VERSION` or the content hash), the older build's browser store would take the
save for a damaged one of its own and offer "Start fresh" (§5.1). With the bump it reports
"made by a newer version", keeps the stored bytes and only offers the download. Spellbook
format 3 needed no bump because it shipped before any build stored profiles. Additions inside
an item that old readers keep untouched, such as a new item template `kind`
(`docs/handoff/items-spec.md` §2), need none.

### 2.3 Field registry

| Key | Meaning | Bytes |
| :--- | :--- | :--- |
| 1 | display name | UTF-8, 1–16 chars, no control characters (same rule as `proto` seat names) |
| 2 | synced settings | `ui::docs::SyncedSettings::to_bytes()` (§2.4) |
| 3 | active title | `FeatId` as `u16` LE; 0 = none |
| 4 | default spellbook | item id, 16 bytes |
| 5 | equipped skin | item id, 16 bytes |
| 6 | the player's list of spellbooks | `content::profile::CodexLayout`: format byte 1, then the places in order (item id, or the name of an unchanged ready-made book), the ready-made books the player removed, and the equipped book. A live spellbook that it doesn't mention follows at the end of the list. An older build keeps the field unread. In a merge it is not one value: the order, the removed ready-made books and the equipped book are compared with the base each on their own, and places follow their book by the merge's report if a conflict gives it a new id. A build that cannot read a newer form leaves it untouched |
| 7+ | unassigned | Keys are permanent once a build writes them. A new key is added to this table, with Fable's approval of its semantics, before any code uses it. §6 claims none. A field holds one value for the whole profile; data that belongs to a creation goes in that item (§1) |

### 2.4 Synced and device-local settings

`ui::docs::Settings` splits in two:

- **`SyncedSettings`** (in the profile): `master`, `sfx`, `ambience`, `muted`, `colorblind`,
  `outline`, `reduced_flash`.
- **`DeviceSettings`** (browser storage key `artificers.device.v1`, never in a profile): `bloom`,
  `rain`, `film_grain`, `shake`, `scale`, plus the mobile quality tier, pixel-scale cap, layout
  override and the three Party Auto-Share toggles (§10.4).

Signing in on a phone must never change how the game looks on a desktop. Neon may move a setting
between the two lists in §6.

### 2.5 Content stamps and stable ids

Spellbooks refer to modules, utilities and materials by index, and maps store material ids. A
content edit that reorders any of those would silently change what a saved creation means. Two
rules prevent that:

1. **Indices are append-only.** A new file `content/frozen_ids.ron` lists, in order, the id string
   at each module, utility and material index, and the 24 curated skin-palette entries (§1). A
   `content` test fails if the compiled tables
   disagree with the list at any frozen index. Adding at the end is fine; removing or reordering is
   not (retire an entry in place when that is first needed). This also protects share codes
   already in players' hands.
2. **Re-validate on a stamp mismatch.** When an item's `stamp.content_hash` differs from the running
   build's, the loader runs the item's validator again (§3). An item that no longer validates is
   **kept** and marked "needs attention" in memory; it is shown, can be opened and fixed, and cannot
   be taken into a match. On a successful save the item gets the current stamp. The model's present
   behaviour of replacing an invalid stored book with a default is removed, because it destroys the
   player's book.

## 3. Reading untrusted bytes

Every profile that is not the one this tab just wrote is untrusted: an imported file, the cloud
object, the browser store. One function reads all three:

```rust
// in `content::profile`
pub enum Decoded { Profile(Profile), Bundle(Vec<Item>) }
pub fn decode(bytes: &[u8], tables: &Tables, now_ms: u64) -> Result<(Decoded, ImportReport), ProfileError>;
pub enum ProfileError { TooLarge, NotAProfile, Truncated, Checksum, NewerFormat(u16), Malformed }
```

The browser store, a profile file and the cloud object must decode to `Decoded::Profile`; a share
link, a shared file and a party fetch must decode to `Decoded::Bundle` (§10). The wrong one is
refused, never converted.

Order of checks, each before the next allocates anything:

1. Length ≤ 4 MiB, ≥ 20; magic; `format`; `flags` is 0 or 1; `20 + body_len == len`; checksum.
2. `postcard` decode of the body with **no trailing bytes**.
3. Counts against §1; canonical order; no duplicate ids or keys. For a bundle, also the
   restrictions of §10.1.
4. Per entry: lengths against §1; `name` and display name length and no control characters;
   `deleted ⇒ bytes.is_empty() && provenance.is_none()`; the text in a `provenance` (`author` or
   `name`): length and no control characters (on failure only the `provenance` is cleared, §2.2); `updated` later than `now + 24 h` is clamped to `now` (a device
   with a wrong clock must not win every merge forever).
5. Per live item, its `content` validator: `spellbook_from_bytes` (which runs
   `validate_spellbook`), and the skin and level decoders of §1 "Item byte forms". Known fields are
   parsed with their own validators. A spellbook item may be format 2 or format 3 (§1), under the
   same 4 KiB cap and with the same verdict on its `book`. A kept format 3 book whose `looks` fail
   validation (broken pixels; an unknown template `kind` in a stored profile is kept untouched
   and marked "needs attention", items-spec §2), or are absent or default, is rewritten to its canonical format 2 bytes; dropped
   looks are listed in `ImportReport::cleared_looks`. Every copy of the item therefore converges
   on the same bytes, and the rewrite counts as a local change in a merge (§4).

Failure handling: steps 1–3 reject the whole input with a `ProfileError`. A failure in step 4 or 5
drops **that entry only** and records it in `ImportReport { kept, skipped: Vec<(kind, name, reason)> }`,
except the stamp-mismatch case of §2.5, which keeps the item. The UI shows the report.

Requirements: `decode` never panics, never allocates more than a small multiple of the input
length, and always terminates. `encode` refuses to produce bytes over any cap.

**Tests (format tests in `content`, merge tests in `ui`; run by `scripts/ci.sh`):**

- Round trip: `decode(encode(p)) == p` for generated profiles, including one at every cap.
- **Mutation fuzz:** from a corpus of valid files, at least 50 000 seeded mutations per CI run (bit
  flips, truncation at every offset of a small file, length and count fields set to 0, 1, cap, cap+1
  and `u32::MAX`, duplicated and reordered entries, random tails). Each must return without panic
  inside a time bound; a mutated file that is accepted must re-encode and decode to the same value.
- One hand-written case per `ProfileError` variant and per skip reason.
- If the flake gains `cargo-fuzz`, add a target on `decode`; it does not replace the seeded test.

## 4. Merge

```rust
pub fn merge(local: &Profile, remote: &Profile, base: Option<&Base>, now_ms: u64,
             new_id: &mut dyn FnMut() -> [u8; 16]) -> (Profile, MergeReport);
pub struct Base { pub items: BTreeMap<[u8; 16], u64>, pub fields: BTreeMap<u16, u64>, pub stats: BTreeMap<u16, u64> }
```

`Base` is what both sides agreed on at the last successful sync with that remote: a hash per item
(`xxh3_64` over kind, name, deleted, provenance and bytes), a hash per field and the stat values. It is `None`
for a file import and for a first link.

**Items**, by id:

| Local | Remote | Result |
| :--- | :--- | :--- |
| present | absent | keep local |
| absent | present | keep remote |
| same content | same content | keep one; `updated` = the later |
| changed since base | unchanged since base | local |
| unchanged since base | changed since base | remote |
| tombstone | edited (or the reverse) | the edit wins; nothing is copied |
| both changed, or no base and they differ | | **conflict copy**: the later `updated` keeps the id and slot (tie: the larger content hash). The other is added as a new item with `new_id()`, `slot: None`, the same name plus `" (copy)"`, and is listed in `MergeReport.copies`. |

Then, over the merged set:

- **Duplicates:** two live items of the same kind with identical bytes, name and `provenance` but different ids
  collapse: the smaller id survives and the other becomes a tombstone. (Two devices that made the
  same conflict copy converge this way.)
  Two that one side holds together are kept, because the player made both.
- **Slots:** if several live items of one kind claim the same slot, the latest `updated` keeps it
  and the others become `slot: None`. They stay in the library.
- **Tombstones** older than 180 days are dropped at encode time. A device offline for longer may
  bring a deleted item back; that is the safe direction.

**Fields:** in a sync, the later `updated` wins. In a **file import** local fields always win and
the file only fills fields this device has never set: importing a backup or a friend's file must
not rename the player. If both changed since base (or there is no base and they
differ), the pair is also listed in `MergeReport.field_conflicts` so the UI may ask "Keep This
Device / Keep Cloud" (Neon, §6). Without an answer the later one stands.

**Stats:** the registry gives each stat a kind. A **sum** stat (matches played, matches won) merges
with a base as `base + (local − base) + (remote − base)`, each difference floored at 0, so matches
played on two devices both count; without a base, the maximum. A **max** stat (biggest turn
damage) always merges as the maximum. An unknown stat id merges as the maximum. **Feats:** union,
earliest `earned_ms`.

**Caps:** merge never drops a live item to fit a cap. If the result exceeds §1 the profile is
**over quota**: it stays complete in memory and in the browser store, export and cloud upload are
refused with a clear message, and the player trims or exports single items. Import skips and
reports the items that would exceed a cap. Creations that this profile never had come before those that the player
deleted here, so merging a file again after making room brings what was missing.
A backup that one file cannot hold is exported in several, each a complete profile file. Each takes its own press and has
its own result. Every part carries field 6, and the list keeps the place of a book that the profile has never had, so the
order in which they are restored doesn't matter.

`merge` is pure and deterministic apart from `new_id`. Tests: every row of the table; commutativity
up to conflict-copy ids (`merge(a,b)` and `merge(b,a)` hold the same contents); idempotence
(`merge(m, remote)` after a sync changes nothing); the property that **no live item's bytes present
in either input are absent from the output**; stats arithmetic; slot collisions.

## 5. Phase A (`Prof-1`): persistence, export, import, grimoire

### 5.1 Browser persistence

Today the client builds its shell on `MemStorage`; creations are lost on reload. Replace it:

- **Working copy in memory.** A new `ui::shell::ProfileStorage` implements the existing `Storage`
  trait over an in-memory `Profile`, mapping the model's keys to the profile: `settings` ↔ field 2
  plus `DeviceSettings`, `skin` ↔ the skin item named by field 5, `codex` ↔ all spellbook items in the
  order of field 6, `map.N` ↔ the map item with `slot: Some(N)`. The model keeps working unchanged
  until Neon's UI in §6 lands.
- **Store:** IndexedDB, database `artificers`, object store `kv`, keys `profile.v1` (the encoded
  profile as bytes) and `profile.rev` (a counter). One small JS module does the reads and writes
  and holds no state of its own, like `audio.js`.
- **Load before input.** The read is asynchronous. The view accepts no input until it has
  completed, then feeds the model its `Loaded` actions. If it has not completed in 2 s, or
  IndexedDB is unavailable (some private modes), the session runs in memory only and Settings →
  Profile says so.
- **Never write unless the initial read succeeded** (found a profile, or found none). A failed read
  followed by a write would replace the player's data with an empty profile.
- **Write-behind:** 500 ms after the last change, and on `visibilitychange → hidden` and `pagehide`.
- **Other tabs:** every write is compare-and-swap on `profile.rev` inside one transaction. If the
  counter moved, the tab decodes the stored bytes (§3), merges them (§4) with its last-written
  state as the base, and retries. Two tabs never overwrite each other.
- `navigator.storage.persist()` is requested once, after the first creation is saved. It is a
  request; browsers may refuse. Safari may evict site storage after a period without visits
  (stated from memory; verify on a device), which is why Settings → Profile offers a backup.
- Tests: `MemStorage` stays.
- **Native desktop** (operator, 2026-12-12): every persistent item, including the seat token, the
  device record, keybinds and the quality tier, goes through one request-and-poll interface in
  `crates/client/src/profile_store.rs`. `Prof-1` builds the browser side; the file side is `Nat-3`
  (`docs/handoff/native-spec.md` §4). No other module touches `localStorage`, IndexedDB or the
  filesystem for player data.
- Storage keys in use after this phase: IndexedDB `profile.v1`, `profile.rev`; `localStorage`
  `artificers.seat.v1` (existing), `artificers.device.v1`, and in Phase C `artificers.sync.v1`.

### 5.2 Export and import

- **Export** encodes the profile and offers it as `artificers-<display name>-<yyyy-mm-dd>.artificers`.
  Where `navigator.canShare({files})` is true (phones), use `navigator.share` so the player can
  save to Files or send it to themselves; otherwise an `<a download>` click. An over-quota profile
  cannot be exported whole (§4).
- **Import** opens a hidden `<input type="file">`, refuses a file over 4 MiB before reading it,
  decodes (§3), and shows Neon's preview modal with the `ImportReport`. **Merge** is the default
  and runs §4 with no base, so a creation that differs from the local one of the same id is kept as
  a copy. **Replace All** is a separate, confirmed choice. Cancel changes nothing.
- Both `navigator.share` and the file picker need a live user gesture, and Bevy handles a click a
  frame later. CLIP's paste button has the same constraint and works; reuse its pattern and test on
  a real iPhone. On iOS do not set `accept` on the file input: an unknown extension can make files
  unselectable. Validation is by content, not by name.
- A profile file is data from a stranger. Importing one must not be able to change device
  settings, the sync key or the seat token, and it cannot: none of them is in the format.

### 5.3 Stats and feats

- A pure `ui::profile::grimoire::Tracker` consumes the client's `SimEvent` stream and the set of
  local seats, and at `SimEvent::MatchEnded` returns stat increments and newly earned feats. No
  sim, protocol or relay involvement; nothing is reported to anyone.
- Counts only matches that reached `MatchEnded` with a local human seat. Sandbox, spectating and
  replays never count. Whether bot matches and hot-seat matches count is Neon's call (§6); my
  default is that bot matches count and a hot-seat match counts as played but earns nothing else.
- `StatId` and `FeatId` are `u16`, append-only, declared in one registry in `ui` with their display
  strings. Unknown ids in a profile are preserved.
- Honor-system by decision: there is no validation of stats or feats beyond the caps.

### 5.4 Files and sequencing

| Area | Files |
| :--- | :--- |
| Format, caps, `encode`, `decode`, fuzz | new `crates/content/src/profile.rs` (PM decision, 2026-12-12: the relay runs the same decoder and must not depend on `ui`) |
| Merge, `import_bundle` | new `crates/ui/src/profile/{mod,merge}.rs` |
| Grimoire | new `crates/ui/src/profile/grimoire.rs` |
| Storage adapter | `crates/ui/src/shell.rs` (`ProfileStorage`), `crates/ui/src/docs.rs` (settings split) |
| Settings → Profile UI | `crates/ui/src/model/*`, `crates/ui/src/ids/registry.rs`, `crates/client/src/ui_view/*`, UA spec, suites (after §6) |
| Browser store, export, import | new `crates/client/src/{profile_store.rs, profile_store.js}` |
| Frozen ids | `content/frozen_ids.ron`, a test in `crates/content` |

`Mob-2` owns `crates/ui/**` and `ui_view/{core,layout,view,theme,mod}.rs` while it runs. The new
`crates/content/src/profile.rs`, `crates/ui/src/profile/**` files and the `content` test overlap
nothing, and start once the 5+2 spellbook form exists (`artificer-spec.md` §9); the
adapter, the settings split and the Settings → Profile UI should follow the `Mob-2` merge. PM to
sequence. Dependencies (PM-owned): `web-sys` features for IndexedDB, files and share, or the JS
module instead; nothing else new (`xxhash-rust` and `postcard` are already in the workspace).

### 5.5 Done when

`scripts/ci.sh` green including the §3 and §4 tests; a browser test that creates a spellbook, a
skin and a map, reloads, and finds them; a two-tab test where each tab saves a different creation
and both survive; export then import into a fresh browser profile reproduces the profile; import of
a file with one corrupt item keeps the rest and reports the one; desktop Suites A–F unchanged.

## 6. Neon's section: Settings → Profile, copy, and Grimoire Feats

*Neon's (`ae3cb452`) block of 2026-12-12, inserted as sent. Where it and §1–§5 or §7 disagree, §6.4
says which holds. Items Neon has not yet answered are listed in §6.5.*

### 6.1 Honor-system Grimoire Feats (10 feats, no `sim`/`proto` change)

Evaluated client-side from the existing `SimEvent` stream (`crates/sim/src/event.rs`) and `UiModel`
match state during **non-Sandbox matches** where `local_seat` is a player. Stored plainly in the
profile; identical for guests and synced profiles; no mechanical unlocks. `FeatId` is the `#` column.

| # | Slug | Display name | Description | Trigger | Keepsake |
| :-: | :--- | :--- | :--- | :--- | :--- |
| 1 | `first_blood` | **Initiate of Ash** | Complete your first duel (win or lose). | `MatchEnded` with a local player seat. | Title: `the Initiate` |
| 2 | `chain_alchemist` | **Chain Alchemist** | Trigger a 50+ damage chain in a single turn. | In a turn with `TurnBegan.seat == local_seat`: sum of `Damage.amount` on enemy wizards `>= 50` **and** `>= 2` `Explosion` events in that turn. | Title: `Chain Alchemist` |
| 3 | `oiled_inferno` | **Black Lamp Inferno** | Ignite an Oiled rival in a flash inferno. | `Damage { cause: DamageCause::Inferno }` on an enemy wizard during `local_seat`'s turn. | Title: `of the Black Lamp` |
| 4 | `storm_conductor` | **Copper-Wire Mystic** | Shock a rival with a lightning arc or charged liquid. | `Damage { kind: DamageKind::Shock }` on an enemy wizard during `local_seat`'s turn. | Title: `Storm-Bound` |
| 5 | `vat_dissolver` | **Apothecary's Bane** | Deal 25+ Acid corrosion damage to rivals in one match. | Match sum of `Damage { kind: DamageKind::Corrode }` on enemy wizards during `local_seat`'s turns `>= 25`. | Title: `of the Acid Vat` |
| 6 | `abyss_drop` | **Gravity's Witness** | Send a rival into the abyss for a Ring-Out KO. | `RingOut` on an enemy wizard during `local_seat`'s turn. | Epitaph preset: `"Mind the drop."` |
| 7 | `last_spark` | **Last Spark** | Win a duel with 15 HP or less remaining. | `MatchEnded { outcome: Win(local_team) }` with the local wizard's final `hp` in `1..=15`. | Title: `the Unquenched` |
| 8 | `tide_survivor` | **Tide-Walker** | Win a duel after Sudden Death begins. | `MatchEnded { outcome: Win(local_team) }` after at least one `SimEvent::SuddenDeath` in the match. | Title: `Tide-Walker` |
| 9 | `own_worst_enemy` | **Own Worst Enemy** | Knock yourself out on your own turn. | `Knockout` or `RingOut` on the local wizard during `TurnBegan.seat == local_seat`. | Epitaph preset: `"It worked in rehearsal."` |
| 10 | `master_forger` | **Grimoire Author** | Win a duel wielding a custom Spellforge book. | `MatchEnded { outcome: Win(local_team) }` while the local seat used a custom book (`BookSel::Custom(_)`). | Title: `Grimoire Author` |

**Lifetime stats** (`StatId`, kind): 1 `matches_played` (sum), 2 `matches_won` (sum),
3 `biggest_turn_dmg` (max), 4 `chain_explosions` (sum), 5 `self_kos` (sum).

**Where titles and epitaphs appear:** the selected title shows on the Title profile pill
(`Morgana, Chain Alchemist`) and the Post-Match winner/row card (kept off the in-match HUD roster so
names stay crisp). Earned epitaph presets appear as one-tap chips in Pixel Wardrobe beside
`input.wardrobe.epitaph`. Newly earned feats show a subtle brass line on `modal.post_match`
(`"New Feat: Chain Alchemist"`).

### 6.2 Settings → Profile and modals: `UiQaId`s, copy, layout

**Entry points (no Title or Lobby nag).** The existing bottom-right profile pill on Title
(`badge.title.profile_preview`, made a button or paired with `btn.title.profile`, whichever keeps
`suite_a_title_settings.json` cleanest) opens `modal.settings` on `tab.settings.profile`. No
"Sign In" button on Title or Lobby. `modal.settings` gains a fifth tab **Profile**
(`tab.settings.profile`, after Controls).

**Phase A (`Prof-1`)**, inside `tab.settings.profile`:

- Identity: `input.profile.display_name` ("Display Name"; shared with the Lobby Create/Join default
  name; uses the keyboard bar on touch) and `select.profile.title` ("Title": "None" plus earned
  titles).
- Summary and feats: `readout.profile.summary` (e.g. "3 Spellbooks · 2 Maps · 1 Wardrobe · 4/10
  Feats · Best Turn 64 dmg") and `list.profile.feats` (scrollable; name, one-line description,
  earned brass check or muted lock; no hover tooltips).
- File: `btn.profile.export` ("Export Profile (.artificers)") → `toast.profile.exported` ("Profile
  exported"); `btn.profile.import` ("Import Profile") opens the file picker, validates, and opens
  `modal.profile_import`; on failure `err.profile.import_invalid` ("Could not read profile file —
  check that it is a valid .artificers export.").
- `modal.profile_import`: `readout.profile_import.summary` ("Found 2 Spellbooks, 1 Map, 1 Wardrobe,
  4 Feats (from Morgana)"); `btn.profile_import.merge` ("Merge (Recommended)", the brass primary
  button); `btn.profile_import.replace` ("Replace All", muted crimson, two-tap confirm "Replace
  All?" with the warning "Replaces your local spellbooks, maps, and wardrobe.");
  `btn.profile_import.cancel` ("Cancel").

**Phase C (`Prof-2`)**, a quiet card `panel.profile.sync_card` at the bottom of the tab:

- **Off (default):** heading "Cloud Sync (Optional)"; `readout.profile.sync_note`: "Play free
  without an account, or turn on Cloud Sync to carry creations across devices using an anonymous
  sync key (no email or password). Profile files are stored unencrypted on our server — don't put
  private info in names or epitaphs."; `btn.profile.sync_enable` ("Turn On Cloud Sync");
  `btn.profile.sync_link_existing` ("Link Existing Key") opens `modal.profile_sync_link`.
- **On:** `badge.profile.sync_status` ("Synced", "Syncing…", "Offline — saved locally"; never
  blocks play); `btn.profile.sync_now` ("Sync Now"); `btn.profile.sync_link_device` ("Link Another
  Device") opens `modal.profile_sync_link`; `btn.profile.sync_sign_out` ("Sign Out") opens
  `modal.profile_sign_out` with `btn.profile_sign_out.keep_local` ("Keep Local Copy
  (Recommended)"), `btn.profile_sign_out.clear_local` ("Clear This Device", for shared computers)
  and `btn.profile_sign_out.cancel`; `btn.profile.sync_delete` ("Delete Cloud Data") opens the
  two-step `modal.profile_delete_cloud` ("Permanently deletes your synced profile from our server
  and unlinks all devices. Local copies stay on this device.") with
  `btn.profile_delete.export_first` ("Export Backup First"), `btn.profile_delete.confirm` ("Delete
  Cloud Data") and `btn.profile_delete.cancel`.
- **`modal.profile_sync_link`**, share side (when synced): `canvas.profile_sync.qr` (QR of
  `{origin}/#sync={key}`, drawn locally); `readout.profile_sync.link` (masked; the full link is
  copied on click); `btn.profile_sync.copy_link` ("Share Link" through Web Share on mobile, "Copy
  Sync Link" on desktop → `toast.profile.sync_copied`); amber warning "Anyone with this link can
  edit your synced profile — keep it private."
- **`modal.profile_sync_link`**, connect side (also opened and prefilled by a `#sync=<key>` URL):
  `input.profile_sync.key`, `btn.profile_sync.paste_key` ("Paste"), `btn.profile_sync.connect`
  ("Connect"), `err.profile_sync.invalid` ("Invalid or unknown sync key."),
  `btn.profile_sync.close` ("Close").
- **`modal.profile_sync_conflict`**: only when a single-value field (display name, title, wardrobe
  skin) diverged on two devices. `readout.profile_conflict.summary` (e.g. "Your Wardrobe look
  changed on both this device and the cloud."), `btn.profile_conflict.keep_local` ("Keep This
  Device"), `btn.profile_conflict.keep_cloud` ("Keep Cloud"). Spellbooks and maps keep both and
  feats union with no prompt.

### 6.3 Desktop and `CompactTouch` layout

- **Desktop (1280×720):** `modal.settings` 680 px wide with a scrollable body: a two-column
  identity row, a two-column feats list (2×5), Export and Import side by side, the Cloud Sync card
  at the bottom.
- **`CompactTouch` (844×390, 800×360):** `modal.settings` at `min(580 px, 90vw − safe insets)` with
  a vertically scrolling body: single-column rows, every button, tab, input and select at least
  44×44 CSS px, no hover tooltips, text fields through the keyboard bar, Export and Copy Sync Link
  through `navigator.share` when available.

### 6.4 Technical notes on §6 (Fable)

Where Neon's block and the rest of this spec differ, this is what holds:

1. **Display name is 1–16 characters, not 20.** It is the default lobby seat name, and the room
   rejects names over 16 (`proto` `valid_name`). Raising it means changing the room rule on the
   relay and every client together; ask the PM if 20 matters.
2. **The file picker accepts `.artificers` only, and sets no filter on iOS** (§5.2). The format is
   binary; there is no `.json` form.
3. **Import "Merge" follows §4:** creations that differ are kept as copies, feats union, stats merge
   by kind, and the local display name and title are kept (the file only fills fields never set on
   this device). That is what Neon's button text describes.
4. **`input.profile_sync.key` reports a masked `value` in `UiSnapshot`** (§7.1): the model holds the
   real text, the snapshot shows `ark1-…` with the rest hidden. Same for `readout.profile_sync.link`.
5. **The prefilled connect panel is the confirmation required by §7.2**, provided nothing happens
   until the player presses Connect and the panel says what Connect does. Suggested line: "This
   device's creations will be merged into that cloud save."
6. **"Unlinks all devices" is made true by §7.5:** a device that finds its cloud save gone turns
   cloud save off and never re-creates it.
7. **Titles on the Post-Match card are the local player's only.** Other players' titles are not
   sent to anyone today; showing them is the lobby protocol change left out of scope in §0.
8. **Feat and stat ids** are the numbers above; the slugs are for code and tests.
9. **`last_spark` reads the local wizard's HP from the client's own sim at `MatchEnded`;** with
   several wizards per seat, use the highest HP among the local seat's standing wizards.

### 6.5 Still open for Neon

1. **Library** for items with `slot: None` (conflict copies, imported extras): ids and layout. The
   merge rules need at least a per-kind list with Move to slot, Export and Delete.
2. Ids and copy for: the "needs attention" marker (§2.5), the over-quota message (§4), the "not
   saved on this device" notice (§5.1), the import report of skipped items (§3), the backup nudge,
   "cloud save was deleted on another device" (§7.5), `Cloud save full`, `Cloud copy unreadable`,
   and Reset sync key.
3. **What counts:** bot matches, hot-seat matches (several local seats), conceded matches. Until
   answered: bot matches count; a hot-seat match counts toward `matches_played` only; a conceded
   match counts as played and lost.
4. **Settings split** (§2.4): confirm or change the two lists.
5. Where the privacy notice (§7.8) is linked from the Cloud Sync card.

## 7. Phase C (`Prof-2`): cloud save

### 7.1 Sync key

- **Form:** 20 random bytes (160 bits) from `crypto.getRandomValues`, written as `ark1-` followed by
  32 Crockford base32 characters. Decoding is case-insensitive, maps `I`/`L` to `1` and `O` to `0`,
  and ignores hyphens and spaces; exactly 32 symbols must remain.
- **It is a bearer secret:** whoever has it can read, replace and delete that cloud profile. There
  is no recovery if it is lost on every device; the exported file is the backstop. The UI must say
  both things.
- **On the wire:** only ever in the request header `Authorization: Bearer ark1-…`, over HTTPS.
  **Never** in a path, a query string, a request or response body, a log line, an error message or
  an analytics event.
- **On the server:** the relay computes
  `object_id = hex(SHA-256("artificers-profile-v1" ‖ 0x00 ‖ key_bytes))` and uses the object
  `profiles/v1/<object_id>`. It stores nothing else and keeps no table of keys. The bucket therefore
  holds hashes of keys, not keys: someone who can list the bucket cannot write to any profile.
- **On the device:** `localStorage` key `artificers.sync.v1` holds the key, the last `ETag` and the
  merge base. It is device-local and is never exported.
- **Never in a snapshot:** `UiSnapshot`, `view_state` and screenshots taken by walkers must not
  contain a real key. The Link a device node reports a masked value; the QR is drawn by the view
  from shell state.
- **Reset sync key:** mint a new key, `PUT` the profile under it with `If-None-Match: *`, then
  `DELETE` the old object. Other devices must be linked again.

### 7.2 Link a device

- The first device shows a QR code and a copyable link `https://<origin>/#sync=ark1-…`. The key is
  in the **fragment**, which browsers do not send to servers and do not put in `Referer`.
- The QR is generated locally. No third-party QR service or script.
- On load, a client that finds `#sync=` removes it from the address bar at once
  (`history.replaceState`), validates the form, and shows a **confirmation dialog** before doing
  anything. It never links silently. Reason: a link made by someone else would otherwise merge this
  device's creations into *their* cloud profile.
- On confirm: store the key, run a first sync with no base (§7.5). Nothing local is lost; conflicts
  become copies.
- `#sync=` is handled before `#p2p=` and `?room=`; a URL carrying both a sync key and a room is
  refused.

### 7.3 API

Served by the relay on the public listener. Stateless: any Machine can answer any request.

| Request | Preconditions | Success | Other answers |
| :--- | :--- | :--- | :--- |
| `GET /api/profile/status` | none, no auth | `200 {"enabled": bool, "max_bytes": 4194304}` | |
| `GET /api/profile` | optional `If-None-Match` | `200` bytes, `ETag`, `Last-Modified`; `304` | `404` no profile |
| `PUT /api/profile` | exactly one of `If-Match: <etag>` or `If-None-Match: *`; body ≤ 4 MiB | `200`/`201` with the new `ETag` | `412` precondition failed, `413` too large, `428` no precondition, `507` storage full (creation only) |
| `DELETE /api/profile` | | `204`, also when nothing existed | |

All: `401` for a missing or malformed `Authorization` header, `429` with `Retry-After` when rate
limited, `503` when cloud save is disabled, the store is unreachable, or too many profile requests
are in flight. Error bodies are `{"error": "<code>"}` and never echo input. Every response carries
`Cache-Control: no-store` and `X-Content-Type-Options: nosniff`; profile bodies are
`application/octet-stream`.

- **The server never parses a profile.** It stores and returns opaque bytes under a size cap.
  Validation is the client's job on every read (§3). The cap, not the content, is the abuse control.
- **No cookies and no CORS headers.** The credential is a header a browser will not attach
  cross-site, so there is no CSRF surface. As defence in depth, `PUT` and `DELETE` carrying an
  `Origin` header that is not the relay's own origin are refused with `403`.
- **Store interface:**

```rust
pub trait ProfileStore: Send + Sync {
    async fn get(&self, id: &ObjectId) -> Result<Option<Stored>, StoreError>;      // bytes, etag, last_modified
    async fn put(&self, id: &ObjectId, bytes: Bytes, cond: Cond) -> Result<String, PutError>; // new etag
    async fn delete(&self, id: &ObjectId) -> Result<(), StoreError>;
    async fn usage(&self) -> Result<Usage, StoreError>;                             // objects, bytes
}
pub enum Cond { IfMatch(String), IfNoneMatch }
pub enum PutError { Precondition, Store(StoreError) }
```

  `MemStore` (tests, `scripts/relay-local.sh`, CI) and `S3Store` (Tigris). With no bucket
  configured the relay runs `enabled: false` and the client hides the cloud card. CI never needs a
  credential.
- `ObjectId` is built only from the hex of a hash. No part of an object key comes from user input.

### 7.4 Tigris and dependencies

- **Provisioning (Concierge):** a private bucket attached to the app. Per Fly's documentation (read
  2026-12-12), `fly storage create` sets `BUCKET_NAME`, `AWS_ENDPOINT_URL_S3`, `AWS_ACCESS_KEY_ID`
  and `AWS_SECRET_ACCESS_KEY` as app secrets; region is `auto`. The relay reads exactly those.
  A lifecycle rule expires objects under `profiles/` 400 days after last modification.
- **To confirm at provisioning, before the security review:** the bucket's location type gives
  strongly consistent conditional writes (two concurrent `PUT`s with the same `If-Match`: exactly
  one succeeds); `If-None-Match: *` on `PUT` creates only; the lifecycle rule is in place.
- **Compare-and-swap** is the store's own `If-Match` / `If-None-Match` on `PutObject`; the relay
  passes the `ETag` through as an opaque string.
- **Dependencies (PM-owned, on `main`):** SHA-256 and HMAC (RustCrypto `sha2`, `hmac`); an HTTPS
  client for the relay using `rustls` with the `aws-lc-rs` provider and `webpki-roots`, as `net`'s
  `wss` feature already does (`reqwest` is already a workspace dependency; otherwise extend
  `net::http_native`); request signing (AWS Signature V4) either hand-written for the four
  operations used, tested against AWS's published vectors, or a small signing crate. Requirements:
  no OpenSSL, the musl static build still passes, licenses recorded (AGENTS rule 10). A QR encoder
  for the client. This revises the tech spec's "relay has no TLS crate".
- **Outbound hygiene:** certificate verification on; 10 s timeout; the response read from the store
  is capped at 4 MiB plus headers; store errors are logged without request headers.

### 7.5 Client sync

State: the working profile, `etag`, and `base` (§4) from the last successful sync.

1. `GET` with `If-None-Match: etag`. `304`: remote = base. `404`: there is no remote.
2. A `200` body is **untrusted**: decode it with §3. If it is unreadable, do not overwrite it:
   show `Cloud copy unreadable` (or "update the game" for `NewerFormat`) and offer an explicit
   "Replace cloud copy with this device".
3. `merged = merge(local, remote, base)`. Adopt `merged` locally.
4. If `encode(merged)` differs from the remote bytes: `PUT` with `If-Match: etag`, or
   `If-None-Match: *` after a `404`. On `412` go to 1, at most three times, then back off.
5. On success record the new `etag` and `base`.

- **When:** at startup, 5 s after the last local change, on a manual "Sync now", and when the page
  becomes visible. At most one `PUT` per 30 s. Never blocks play; failures leave the status at
  `Offline — saved locally` and retry later.
- **Refresh:** if `Last-Modified` is older than 30 days, `PUT` the unchanged profile once, so an
  active player's object never reaches the 400-day expiry.
- **Over quota** (§4): no upload; status `Cloud save full`.
- **A `404` on a device that has synced before** (it holds an `etag`) means the cloud save was
  deleted from another device. The client turns cloud save off on this device, keeps the local
  profile, and says so. It must **not** re-create the object; otherwise Delete Cloud Data would be
  undone by the next device that syncs. Only Turn On Cloud Sync and Reset sync key create objects.
- **Connecting an existing key** (pasted, or from `#sync=`) requires a `200`. A `404` there is
  `err.profile_sync.invalid`; it never creates a profile.
- **Turn off cloud save:** forget the key and the base; local data stays unless the player chooses
  otherwise. **Delete cloud data:** `DELETE`, then the same.

### 7.6 Abuse controls

All limiter state is in memory, per Machine, and bounded (an LRU of at most 10 000 entries). It
resets when a Machine stops; that is accepted.

| Control | Value | Answer |
| :--- | :--- | :--- |
| Body size | 4 MiB, enforced while reading, not after | `413` |
| Body read timeout | 15 s | connection closed |
| Profile requests in flight per Machine | 8 (two 4 MiB buffers each on a 256 MB Machine) | `503` |
| Per profile: `PUT` | 6 per minute, 200 per day | `429` |
| Per profile: `GET` | 30 per minute | `429` |
| Per IP, all profile requests | 60 per minute | `429` |
| Per IP, new profiles | 5 per day | `429` |
| Bucket circuit breaker | creation refused above 4 GiB or 50 000 objects | `507` |
| Inactive expiry | 400 days without a write (bucket lifecycle rule) | object removed |

- The client IP is the `Fly-Client-IP` header **only when running on Fly** (`FLY_APP_NAME` set);
  otherwise the socket's peer address. IPv6 addresses are limited per /64.
- The circuit breaker reads usage by listing `profiles/v1/`, at most once per 6 hours per Machine,
  and only when a creating `PUT` arrives with a stale figure. Existing profiles keep working when
  it is open.
- `RELAY_PROFILE_ENABLED=0` turns the whole API off at once (status reports `enabled: false`).
- The profile API must not be able to starve rooms: its in-flight cap and limits are separate from
  the WebSocket path.

### 7.7 Files and tests

New `crates/relay/src/profile/{mod,store,s3,limits}.rs`; new `crates/client/src/cloud.rs` (and a JS
module if `fetch` is done there); sync state and status in `crates/ui/src/profile/sync.rs`; UI per
§6.8. Tests: the API against `MemStore` for every row of §7.3 and §7.6; a concurrency test (two
`PUT`s, one `If-Match`, exactly one wins); a two-client convergence test (two profiles edited
offline, both sync, both end with identical bytes and every creation present); a log-capture test
asserting no `ark1-` and no `Authorization` value ever appears in relay output; a browser e2e for
Turn on → Link a device → edit on both → converge.

### 7.8 Privacy notice (text for Neon to place and polish)

> **Cloud save is optional.** If you turn it on, we store one file for you: your display name, your
> spellbooks, skins and maps (with the display name of whoever you saved one from, as a credit),
> your sound and accessibility settings, and your stats and feats. It
> is stored as-is, not encrypted, on Tigris object storage through Fly.io. We do not ask for or
> store an email address, a real name or a password. Your sync key is the only way in; anyone who
> has it can read, change or delete your cloud save, and we cannot recover it for you. Our servers
> see your IP address when you connect, use it for rate limiting, and it may appear in short-lived
> server logs. A cloud save that is not updated for about 13 months is deleted automatically. You
> can export your profile or delete your cloud save at any time in Settings → Profile.

The words "short-lived" and "about 13 months" must match what is actually configured; the review
(§8) checks both.

## 8. Critical security review checklist (before `Prof-2` ships)

Reviewer: a session that did not write the code, given the code and this spec, not the author's
summary. Every item needs evidence (a test name, a command and its output, or a line reference).

**Key handling**
1. Keys come from `crypto.getRandomValues`, 160 bits; no other randomness source.
2. The key appears in no URL path or query, no body, no log, no error text, no toast other than the
   deliberate Link a device display, no exported file, no `UiSnapshot`, `view_state` or walker
   screenshot. The log-capture test exists and passes.
3. `#sync=` is stripped from the address bar before anything else runs, is confirmed by the player
   before linking, and a malformed value is ignored without error detail.
4. Turn off, Reset and Delete each leave no key behind in `localStorage`.

**Server**
5. `Authorization` parsing is strict; any malformed value is `401` with no detail.
6. Object keys are built only from the hash; no user-controlled path component.
7. The body cap is enforced while streaming; the in-flight cap and read timeout work; a slow or
   oversized upload cannot hold memory beyond the stated bound.
8. Compare-and-swap holds under concurrency, against `MemStore` in CI and against the real bucket
   once (§7.4).
9. Every limit in §7.6 is tested; limiter memory is bounded; `Fly-Client-IP` is trusted only on Fly.
10. No cookies, no CORS headers, `Origin` check on `PUT`/`DELETE`, `no-store` on every response.
11. `DELETE` removes the object and a following `GET` is `404`.
12. A panic or store error cannot print request headers or bodies.
13. Room traffic is unaffected under a profile-request flood (a load test with both).

**Client**
14. The cloud object and imported files go through §3 and the mutation fuzz passes; a hostile
    profile cannot panic the tab, exhaust memory or change device-local state.
15. Merge never loses a live creation (the §4 property test) and never uploads an over-quota profile.
16. An unreadable cloud copy is never overwritten without an explicit player action.
17. No user string reaches `innerHTML` or an equivalent in any JS module.
18. Evaluate a `Content-Security-Policy` for the static responses (at least `default-src 'self'`
    plus what wasm and the relay socket need); adopt it or record why not.

**Secrets, dependencies, operations**
19. Bucket credentials exist only as Fly secrets; none in the repo, the image, CI logs or docs;
    `gitleaks` clean on the range.
20. Outbound TLS verifies certificates; no OpenSSL in the tree; musl build passes; new dependency
    licenses recorded.
21. The lifecycle rule and the bucket's consistency setting are confirmed on the real bucket.
22. `RELAY_PROFILE_ENABLED=0` disables the API and the client degrades cleanly.
23. The privacy notice matches the implementation (what is stored, log retention, expiry).

## 9. Unverified, to settle during the work

- Safari's storage eviction behaviour and whether `navigator.storage.persist()` helps there.
- `navigator.share` with files and a programmatic file-picker click one frame after the tap on iOS.
- Tigris: consistency of conditional writes for the chosen bucket type; `If-None-Match: *` on
  `PutObject`; lifecycle rule syntax. Fly's and Tigris's documentation says these exist; none has
  been exercised by us.
- Exact crate choices and feature names for the HTTPS client and signing (PM).
- Real profile sizes: the 20–100 KB figure is an estimate from codec sizes, not a measurement.

## 10. Sharing: 1-click share, party sharing, unified library

Added 2026-12-12 (operator, via the lead). Players share one creation or a whole library with one
click from wherever it is shown, as a link that imports into the recipient's library after a
confirmation. Publishing to the Community Gallery stays a separate, deliberate step. Decisions
recorded: the bundle flag and the format code in `content` (PM); short links are unlisted, not
private, with a 90-day expiry (lead).

One thing carries every kind of share: the **share bundle**. An inline link, a short link, a
shared file and a party fetch all hold the same bytes and use the same decoder, caps, validators
and fuzz corpus as the profile.

### 10.1 Share bundle

- The container of §2.1 with `flags = 1` (`BUNDLE`).
- A bundle is a `ProfileBody` restricted to items: `profile_id` all zero; `fields`, `stats` and
  `feats` empty; no tombstones; every `slot: None`; item ids are 0, 1, 2… in order (as big-endian
  numbers in the 16 bytes). Anything else is `Malformed`.
- So a bundle **cannot carry** a display name, settings, stats, feats, a profile id or a sync key.
  "Share whole profile" is a bundle of every live item, not the profile file. A share says
  nothing about its sender by construction and can never hand someone feats.
- `provenance` (§2.2) travels with each item. So a bundle can carry the display name of **another**
  player or gallery author as a credit, never the sender's own: the sender's own creations have
  none.

```rust
// in `ui::profile`
pub fn import_bundle(local: &Profile, bundle: &[Item], now_ms: u64,
                     new_id: &mut dyn FnMut() -> [u8; 16]) -> (Profile, ImportReport);
```

- Every imported item gets a fresh `new_id()`, so a share can never overwrite or conflict by id.
- An item identical to a live local one (kind, bytes, name and `provenance`: the duplicate rule of
  §4) is skipped and reported as already in the library.
- `updated` is set to `now_ms`; `slot` stays `None`.
- An item that fails its validator is skipped and listed. Unlike the player's own stored items
  (§2.5), a stranger's broken item is not kept.
- Items that would exceed a cap of §1 are skipped and listed. Nothing local is ever evicted.

### 10.2 Links

| Form | When | Shape |
| :--- | :--- | :--- |
| Inline | the whole link is at most 2 000 characters (about 1.4 KB of compressed bundle) | `https://<origin>/#share=<base64url(deflate(bundle))>`, unpadded |
| Short | larger, and the share API is available | `https://<origin>/#s=<id>`, `id` = 26 Crockford base32 characters |
| File | larger, and there is no share API (before `Prof-2`, offline, P2P-only, or 429/503/507) | the bundle as a `.artificers` file through `navigator.share({files})` or a download, behind the same button |

- An inline link holds one spellbook (about 300 characters), one skin (about 700) or roughly ten
  spellbooks. Maps are 3–25 KB and always take the short or file route.
- Both link forms use the fragment, so neither the payload nor the id is in the page request. The
  client removes it with `history.replaceState` before anything else, as for `#sync=` (§7.2).
- Reader limits: an inline fragment longer than 8 192 characters, or one that inflates past
  64 KiB, is refused.
- Recipient: decode as untrusted (§3), require `Decoded::Bundle` (a full profile is refused with
  `err.share.not_a_bundle`), show Neon's `modal.share_import` with the `ImportReport`, and write
  nothing before the player confirms. "Add & Equip" is offered for a single item only. A
  `hashchange` that arrives during a match is held until the player is back in a menu.
- One click is exact for the inline and file routes. A short link needs an upload first, and a
  browser may refuse the clipboard or the share sheet once the click's activation has lapsed; the
  button then asks for a second tap (§10.8).

### 10.3 Short-link API (`Share-3`, built with `Prof-2`)

Same origin, same store client and same review as §7. The same endpoint also stores replay
containers for `#r=` links, validated by the replay rules instead of the bundle rules
(`docs/handoff/replays-and-inspect-spec.md` §5 and §9).

| Request | Result |
| :--- | :--- |
| `POST /api/share`, body = a bundle, at most 4 MiB | 201 (or 200 if it already existed) with `{ "id": "…" }`; 400 not a valid bundle; 413; 429; 503; 507 |
| `GET /api/share/<id>` | 200 with the bundle bytes; 404 expired or removed; 429 |

- **Upload:** the relay streams the body under the cap, decodes it fully with `content::profile`,
  requires `BUNDLE`, **rejects the whole upload if any item is invalid**, re-encodes it
  canonically, and stores `shares/v1/<hex id>` with `If-None-Match: *`. The id is the first 128
  bits of SHA-256 of the canonical bytes, so equal content gives an equal link and an upload is
  idempotent. Because only valid game content is accepted, the bucket cannot serve as a general
  file host.
- **Download:** `Cache-Control: public, max-age=31536000, immutable`,
  `X-Content-Type-Options: nosniff`, `Content-Type: application/octet-stream`,
  `Content-Disposition: attachment`. The bucket is private; the relay serves the bytes.
- **No auth, cookies or CORS.** A short link is **unlisted, not private**: there is no listing
  endpoint, and an id cannot be guessed without already holding the content, but anyone who has
  the link can fetch it.
- **Expiry:** 90 days by last-modified (lifecycle rule). Sharing content whose object is older
  than 30 days rewrites it, which renews the 90 days.
- **Abuse controls:** per IP 10 uploads an hour, 30 a day and 32 MiB a day; 120 downloads a
  minute; 4 uploads in flight per Machine; a breaker at 2 GiB or 20 000 objects under `shares/`
  (507, and the client falls back to the file route); `RELAY_SHARE_ENABLED=0` turns the API off.
- **Takedown:** the operator tool planned for the gallery gains `share rm <id>` and a deny list.
  Content addressing makes the deny list hold: the same bytes always map to the same id.
- **Dependency:** `relay → content` (PM-approved for this unit; record it in tech §1 then).

### 10.4 Party sharing (`Share-2`, lobby only)

A player may advertise chosen libraries to the room; others browse them and fetch single items on
demand. **It cannot use the existing blob path:** `ClientMsg::Blob` stores each blob in the room
and pushes it to every connection as soon as it completes, which is the eager behaviour this must
avoid. It needs new messages and a `PROTO_VERSION` bump of its own (5, after the 5+2 bump to 4).

```rust
pub struct ShelfEntry { pub kind: ItemKind, pub hash: BlobHash, pub size: u32, pub name: String }

// client → sequencer
Shelf     { kind: ItemKind, reset: bool, entries: Vec<ShelfEntry> }   // ≤ 16 a frame (fits MAX_MSG)
ShelfGet  { owner: SeatId, hash: BlobHash }
ShelfPart { req: u16, offset: u32, bytes: Vec<u8>, last: bool }       // answers a ShelfWant; a blob-sized frame

// sequencer → client
Shelf     { owner: SeatId, kind: ItemKind, reset: bool, entries: Vec<ShelfEntry> }
ShelfWant { req: u16, hash: BlobHash }                                // to the owner only
ShelfPart { hash: BlobHash, offset: u32, bytes: Vec<u8>, last: bool } // to the requester only
ShelfFail { hash: BlobHash }
```

- **Catalog:** at most 64 entries of each kind per connection, the most recently updated first.
  `reset` clears that kind before the entries are added. An entry's `hash` and `size` describe the
  blob of the next point.
- **The fetched blob is a one-item share bundle**, so the name and `provenance` travel with it and
  the receiver uses `decode` and `import_bundle` exactly as for a link. On "Save to Mine" an item
  that arrived with no `provenance` gets `Player { name }` with the owner's display name (§2.2).
- **The sequencer stores catalogs, never blobs.** It forwards parts from the owner to the
  requester and enforces: lobby phase only; the hash is in that owner's catalog; total bytes at
  most the entry's `size`, which is at most the kind's cap plus the bundle overhead; one fetch in
  flight per requester; 20 fetches a minute and 8 MiB per 5 minutes per requester; two uploads in
  flight per owner; a fetch unfinished after 30 s fails with `ShelfFail`.
- **Inert in a match.** `Start` drops every catalog and cancels every fetch; shelf frames outside
  the lobby are refused. Clients advertise again on return to the lobby. Catalogs are not part of
  the drain handoff (tech §4.5).
- **The same over the relay and P2P,** because both run `RoomCore`. Under P2P the host's browser
  forwards, protected by the same caps.
- **Receipt:** check the size and the `BlobHash`, then decode and validate. `BlobHash` is `xxh3`:
  it catches damage, not forgery. Safety comes from the validators.
- **A fetched item is a Party item in memory.** It is saved only by "Save to Mine"
  (`import_bundle`). Equipping without saving uses paths that exist today: a spellbook through
  `SetSpellbook`, a skin through the skin blob, a map (admin only) through `Blob` and `SetLevel`.
  Nothing new is on the wire at match start.
- **A preview is a fetch.** The catalog carries no thumbnails; the client fetches an item when it
  is selected and renders it.
- **Settings:** three toggles (spellbooks, Artificers, maps), **device-local**
  (`artificers.device.v1`, §2.4) and off by default. An opt-in to show one's library must not
  switch itself on for another device through sync. The catalog shows item names to everyone in
  the room, spectators included, and the toggle copy must say so.

### 10.5 Unified library browser

One Bevy-free `ui::library` model per kind (spellbooks, Artificers, maps) over four sources:
Default (content tables), Mine (the profile), Party (catalog entries: not fetched, fetching,
ready, failed) and Community (the gallery API, absent until the gallery ships). "Already in Mine"
across sources uses the duplicate rule of §4. Neon's `modal.library_browser` and
`modal.library_detail` are its view. It needs no storage or protocol beyond §10.1–10.4.

### 10.6 Units

| Unit | Needs | Content |
| :--- | :--- | :--- |
| **Share-1** | `Prof-1` | bundle, `import_bundle`, inline links, file route, `modal.share_import`, library browser with Default and Mine |
| **Share-2** | `Prof-1`; `PROTO_VERSION` 5 | shelf messages in `RoomCore`, the Party source, the three toggles |
| **Share-3** | `Prof-2` (Tigris, security review) | `/api/share`, short links, takedown |

`Prof-1`'s pure part must already accept `flags` 0 or 1 and return `Decoded` (§3), so that
`Share-1` adds no format change.

### 10.7 Additions to the §8 review (for `Share-3`, and `Share-2` where marked)

24. `POST /api/share` enforces the size cap while streaming and never buffers an oversized body.
25. An upload is stored only after a full decode, with every item valid, and what is stored is the
    relay's own canonical re-encoding, never the client's bytes.
26. A full profile (`flags = 0`) is refused by `/api/share`, by a share link and by a party fetch.
27. Per-IP upload and download limits, the breaker and `RELAY_SHARE_ENABLED=0` are tested.
28. Download responses carry `nosniff`, `attachment` and an octet-stream type; nothing is served
    inline from a share.
29. The deny list blocks both download and re-upload of removed content.
30. Request and response bodies are never logged; ids may be.
31. (`Share-2`) The sequencer refuses shelf frames outside the lobby, forwards at most the
    advertised size, holds no blob after a fetch ends, and applies the per-requester and
    per-owner caps over both the relay and P2P.
32. Fragments (`#share=`, `#s=`) are removed from the address bar before any network request, and
    nothing is written to the profile before the confirmation.

### 10.8 UX decisions (Neon, 2026-12-12)

- **Whole-library share:** `btn.profile.share_all` reads **Share All Creations**, with the subcopy
  "Spellbooks, Artificers & Maps — no settings or sync key". It stays distinct from
  **Export Profile (.artificers)**, the full backup of §5.2.
- **Skipped items:** `readout.share_import.skipped` in `modal.share_import`, shown only when
  something was skipped: "N already in your library (skipped).", "M invalid item(s) skipped
  (names).", or both in one line.
- **Short-link button, three states on the same button, no extra modal:** "Preparing…" (disabled)
  while uploading; on success back to "Share" with the toast "Share link copied!" or the native
  share sheet; if the activation lapsed, **Tap to Share Link** (where `navigator.share` exists) or
  **Tap to Copy Link** for 15 s, and that fresh tap copies or shares synchronously.
- **Party card:** name, size badge or kind glyph, a `Party · <friend>` pill and "Tap to preview".
  No empty thumbnail frame, because the catalog has no thumbnails.
- **Party detail (`modal.library_detail`):** *fetching* shows a skeleton and "Loading preview from
  <friend>…" with Equip and Save to Mine disabled; *loaded* shows the preview with Equip (maps:
  admin only, guests see "Host picks map"), Save to Mine, Share, Remix; *failed* shows "Could not
  load from <friend> — they may have left the room." with Retry and Close.
- **Toggles (`panel.profile.auto_share`):** heading **Party Auto-Share (This Device)**; subcopy
  "Off by default and saved on this device only. While in a Lobby, lets everyone in the room
  (including spectators) see names and try up to 64 recent items from each enabled library.
  Clears when a match starts."; toggles Share my Spellbooks, Share my Artificers, Share my Maps.

### 10.9 Unverified

- The 2 000-character inline limit follows Discord's message limit as remembered; not re-checked
  against other chat apps.
- Clipboard and share-sheet behaviour after an asynchronous upload on iOS Safari.
- Bundle overhead per item (envelope plus container) is a few tens of bytes by construction; not
  measured.
