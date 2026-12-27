//! Portable `.artificers` profile & share-bundle codec, validation, and deterministic merge
//! (`docs/handoff/profiles-spec.md` §1–§4, §6.1, §10.1–§10.2; `docs/handoff/artificer-spec.md` §12).
//!
//! Pure and I/O-free: bytes in, bytes out, no filesystem, browser storage, network, or clock
//! access. Both the client (browser/native persistence, file export/import, cloud sync, share
//! links) and the relay (short-link share bundle validation) share this module.
//!
//! Zero personal data lives in this format beyond display names (the player's own display name
//! and optional creator credits on saved creations). Sync keys, seat tokens, device-local
//! settings, key bindings, and replays never enter a profile or share bundle.

mod codec;
mod merge;
#[cfg(test)]
mod tests;
mod validate;
pub(crate) mod xxh3;

use serde::{Deserialize, Serialize};

use crate::share::{from_postcard_exact, to_postcard};

pub use codec::{
    Decoded, EncodeError, ProfileError, decode, decode_inline_share, encode, encode_bundle,
    encode_inline_share,
};
pub use merge::{
    Base, ConflictCopy, FieldConflict, MergeMode, MergeReport, field_content_hash, import_bundle,
    item_content_hash, merge, merge_with_mode,
};
pub use validate::{
    EntryKind, ImportReport, SkipReason, SkippedEntry, decode_stored_book, encode_stored_book,
    spellbook_item_bytes, valid_display_name, valid_item_name, valid_provenance,
    validate_item_content,
};
pub use xxh3::xxh3_64;

// -------------------------------------------------------------------------------------- constants

/// Container magic bytes (profiles-spec §2.1, artificer-spec §12).
pub const PROFILE_MAGIC: [u8; 4] = *b"ARPF";
/// Current container format version (profiles-spec §2.1).
pub const PROFILE_FORMAT: u16 = 1;
/// Container flag value for a full profile (`flags = 0`).
pub const FLAG_PROFILE: u16 = 0x0000;
/// Container flag bit 0: items-only share bundle, zero stats/feats/settings/PII (§10.1).
pub const FLAG_BUNDLE: u16 = 0x0001;
/// Container header length in bytes: 4 (magic) + 2 (format) + 2 (flags) + 4 (body_len).
pub const PROFILE_HEADER_LEN: usize = 12;
/// Container trailing `xxh3_64` checksum length in bytes.
pub const PROFILE_CHECKSUM_LEN: usize = 8;
/// Total fixed container framing overhead (`PROFILE_HEADER_LEN + PROFILE_CHECKSUM_LEN`).
pub const PROFILE_OVERHEAD_LEN: usize = PROFILE_HEADER_LEN + PROFILE_CHECKSUM_LEN;
/// Maximum encoded `.artificers` profile or bundle size: 4 MiB (profiles-spec §1, §2.1).
pub const PROFILE_MAX_BYTES: usize = 4 * 1024 * 1024;
/// File extension for exported profiles and share bundles (artificer-spec §12).
pub const PROFILE_FILE_EXT: &str = "artificers";
/// Domain separator for profile content-addressed / cloud object hashes (profiles-spec §7.1,
/// artificer-spec §12).
pub const PROFILE_HASH_DOMAIN: &str = "artificers-profile-v1";

/// Recommended upper length (chars) for inline `#share=` links before falling back to short/file
/// (§10.2).
pub const INLINE_SHARE_TARGET_CHARS: usize = 2_000;
/// Maximum accepted inline `#share=` base64url fragment length in characters (§10.2).
pub const INLINE_SHARE_MAX_CHARS: usize = 8_192;
/// Maximum inflated byte length for an inline `#share=` bundle (§10.2: 64 KiB).
pub const INLINE_SHARE_MAX_INFLATED: usize = 64 * 1024;

// Collection and per-entry caps (profiles-spec §1).
pub const MAX_SPELLBOOKS: usize = 128;
pub const MAX_SKINS: usize = 64;
pub const MAX_MAPS: usize = 64;
pub const MAX_SPELLBOOK_BYTES: usize = 4 * 1024;
pub const MAX_SKIN_BYTES: usize = 16 * 1024;
pub const MAX_MAP_BYTES: usize = 1024 * 1024;
pub const MAX_FIELDS: usize = 32;
pub const MAX_FIELD_BYTES: usize = 4 * 1024;
pub const MAX_STATS: usize = 256;
pub const MAX_FEATS: usize = 256;
pub const MAX_TOMBSTONES: usize = 512;
/// Hard ceiling on total entries in `ProfileBody::items` (all live caps + tombstone cap).
pub const MAX_TOTAL_ITEMS: usize = MAX_SPELLBOOKS + MAX_SKINS + MAX_MAPS + MAX_TOMBSTONES;

/// Maximum item display name length in Unicode scalar values (§2.2).
pub const ITEM_NAME_MAX: usize = 32;
/// Maximum player display name length in Unicode scalar values (§2.3, §6.4).
pub const DISPLAY_NAME_MAX: usize = 16;
/// Maximum provenance author / player name length in Unicode scalar values (§2.2).
pub const PROVENANCE_NAME_MAX: usize = 16;

/// Timestamps more than 24 hours ahead of `now_ms` are clamped to `now_ms` on decode (§3).
pub const FUTURE_CLOCK_SKEW_MS: u64 = 24 * 60 * 60 * 1_000;
/// Tombstones older than 180 days are dropped at encode time (§4).
pub const TOMBSTONE_TTL_MS: u64 = 180 * 24 * 60 * 60 * 1_000;

// --------------------------------------------------------------------------------- field registry

/// Field key 1: player display name (UTF-8, 1–16 chars, no control chars; §2.3).
pub const FIELD_DISPLAY_NAME: u16 = 1;
/// Field key 2: [`SyncedSettings`] postcard bytes (§2.3, §2.4).
pub const FIELD_SYNCED_SETTINGS: u16 = 2;
/// Field key 3: active title (`FeatId` as `u16` LE; `0` = none; §2.3).
pub const FIELD_ACTIVE_TITLE: u16 = 3;
/// Field key 4: default spellbook item id (16 bytes; §2.3).
pub const FIELD_DEFAULT_SPELLBOOK: u16 = 4;
/// Field key 5: equipped skin item id (16 bytes; §2.3).
pub const FIELD_EQUIPPED_SKIN: u16 = 5;
/// Field key 6: [`CodexLayout`], the order of the player's spellbooks (§2.3). Older builds keep it
/// unread.
pub const FIELD_CODEX: u16 = 6;
/// First byte of [`FIELD_CODEX`].
const CODEX_LAYOUT_FORMAT: u8 = 1;

// --------------------------------------------------------------------------- stats & feats (§6.1)

/// Append-only lifetime stat identifier (§5.3, §6.1).
pub type StatId = u16;
/// Append-only Grimoire Feat identifier (§5.3, §6.1).
pub type FeatId = u16;

/// How a stat merges across devices (§4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatKind {
    /// With a merge base: `base + (local - base).max(0) + (remote - base).max(0)`; without a
    /// base: `local.max(remote)`.
    Sum,
    /// Always `local.max(remote)`. Also used for unknown future stat ids.
    Max,
}

pub const STAT_MATCHES_PLAYED: StatId = 1;
pub const STAT_MATCHES_WON: StatId = 2;
pub const STAT_BIGGEST_TURN_DMG: StatId = 3;
pub const STAT_CHAIN_EXPLOSIONS: StatId = 4;
pub const STAT_SELF_KOS: StatId = 5;

/// Returns the merge rule for `id` (profiles-spec §4 & §6.1). Unknown ids default to `Max`.
pub const fn stat_kind(id: StatId) -> StatKind {
    match id {
        STAT_MATCHES_PLAYED | STAT_MATCHES_WON | STAT_CHAIN_EXPLOSIONS | STAT_SELF_KOS => {
            StatKind::Sum
        }
        STAT_BIGGEST_TURN_DMG => StatKind::Max,
        _ => StatKind::Max,
    }
}

/// Cosmetic keepsake unlocked by a Grimoire Feat (honor-system, no mechanical unlock; §6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeatKeepsake {
    Title(&'static str),
    Epitaph(&'static str),
}

/// Static metadata for one Grimoire Feat (§6.1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatMeta {
    pub id: FeatId,
    pub slug: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    pub keepsake: FeatKeepsake,
}

pub const FEAT_FIRST_BLOOD: FeatId = 1;
pub const FEAT_CHAIN_ALCHEMIST: FeatId = 2;
pub const FEAT_OILED_INFERNO: FeatId = 3;
pub const FEAT_STORM_CONDUCTOR: FeatId = 4;
pub const FEAT_VAT_DISSOLVER: FeatId = 5;
pub const FEAT_ABYSS_DROP: FeatId = 6;
pub const FEAT_LAST_SPARK: FeatId = 7;
pub const FEAT_TIDE_SURVIVOR: FeatId = 8;
pub const FEAT_OWN_WORST_ENEMY: FeatId = 9;
pub const FEAT_MASTER_FORGER: FeatId = 10;

/// All 10 honor-system Grimoire Feats defined in `profiles-spec.md` §6.1.
pub const ALL_FEATS: [FeatMeta; 10] = [
    FeatMeta {
        id: FEAT_FIRST_BLOOD,
        slug: "first_blood",
        name: "Initiate of Ash",
        description: "Complete your first duel (win or lose).",
        keepsake: FeatKeepsake::Title("the Initiate"),
    },
    FeatMeta {
        id: FEAT_CHAIN_ALCHEMIST,
        slug: "chain_alchemist",
        name: "Chain Alchemist",
        description: "Trigger a 50+ damage chain in a single turn.",
        keepsake: FeatKeepsake::Title("Chain Alchemist"),
    },
    FeatMeta {
        id: FEAT_OILED_INFERNO,
        slug: "oiled_inferno",
        name: "Black Lamp Inferno",
        description: "Ignite an Oiled rival in a flash inferno.",
        keepsake: FeatKeepsake::Title("of the Black Lamp"),
    },
    FeatMeta {
        id: FEAT_STORM_CONDUCTOR,
        slug: "storm_conductor",
        name: "Copper-Wire Mystic",
        description: "Shock a rival with a lightning arc or charged liquid.",
        keepsake: FeatKeepsake::Title("Storm-Bound"),
    },
    FeatMeta {
        id: FEAT_VAT_DISSOLVER,
        slug: "vat_dissolver",
        name: "Apothecary's Bane",
        description: "Deal 25+ Acid corrosion damage to rivals in one match.",
        keepsake: FeatKeepsake::Title("of the Acid Vat"),
    },
    FeatMeta {
        id: FEAT_ABYSS_DROP,
        slug: "abyss_drop",
        name: "Gravity's Witness",
        description: "Send a rival into the abyss for a Ring-Out KO.",
        keepsake: FeatKeepsake::Epitaph("Mind the drop."),
    },
    FeatMeta {
        id: FEAT_LAST_SPARK,
        slug: "last_spark",
        name: "Last Spark",
        description: "Win a duel with 15 HP or less remaining.",
        keepsake: FeatKeepsake::Title("the Unquenched"),
    },
    FeatMeta {
        id: FEAT_TIDE_SURVIVOR,
        slug: "tide_survivor",
        name: "Tide-Walker",
        description: "Win a duel after Sudden Death begins.",
        keepsake: FeatKeepsake::Title("Tide-Walker"),
    },
    FeatMeta {
        id: FEAT_OWN_WORST_ENEMY,
        slug: "own_worst_enemy",
        name: "Own Worst Enemy",
        description: "Knock yourself out on your own turn.",
        keepsake: FeatKeepsake::Epitaph("It worked in rehearsal."),
    },
    FeatMeta {
        id: FEAT_MASTER_FORGER,
        slug: "master_forger",
        name: "Grimoire Author",
        description: "Win a duel wielding a custom Spellcraft book.",
        keepsake: FeatKeepsake::Title("Grimoire Author"),
    },
];

/// Looks up static metadata for a known Grimoire Feat id (`1..=10`).
pub const fn feat_meta(id: FeatId) -> Option<&'static FeatMeta> {
    if id >= 1 && (id as usize) <= ALL_FEATS.len() {
        Some(&ALL_FEATS[(id as usize) - 1])
    } else {
        None
    }
}

// ------------------------------------------------------------------------------- synced settings

/// Number of colorblind palette modes (`Default`, `Deuteranopia`, `Protanopia`, `Tritanopia`).
pub const COLORBLIND_MODE_COUNT: u8 = 4;

/// Audio and accessibility settings synced inside a profile (field key 2; `profiles-spec.md`
/// §2.4).
///
/// Strictly excludes device-local graphics/layout/party-share settings (`bloom`, `rain`,
/// `film_grain`, `shake`, `scale`, `instant_movement`, mobile quality tier, pixel-scale cap, layout override, and
/// Party Auto-Share toggles), which live in `artificers.device.v1` and never enter a profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncedSettings {
    /// Master volume (`0..=100`).
    pub master: u8,
    /// Sound effects volume (`0..=100`).
    pub sfx: u8,
    /// Ambience volume (`0..=100`).
    pub ambience: u8,
    pub muted: bool,
    /// Index into colorblind modes (`0..4`).
    pub colorblind: u8,
    /// Outline width in px (`1` or `2`).
    pub outline: u8,
    pub reduced_flash: bool,
}

impl Default for SyncedSettings {
    fn default() -> Self {
        SyncedSettings {
            master: 80,
            sfx: 80,
            ambience: 60,
            muted: false,
            colorblind: 0,
            outline: 1,
            reduced_flash: false,
        }
    }
}

impl SyncedSettings {
    pub fn is_valid(&self) -> bool {
        self.master <= 100
            && self.sfx <= 100
            && self.ambience <= 100
            && self.colorblind < COLORBLIND_MODE_COUNT
            && (1..=2).contains(&self.outline)
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        to_postcard(self)
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<SyncedSettings> {
        let s: SyncedSettings = from_postcard_exact(bytes)?;
        s.is_valid().then_some(s)
    }
}

// ------------------------------------------------------------------------------- list of books

/// One place in the player's list of spellbooks.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexPlace {
    /// The stored spellbook. `None` is a ready-made book that the player has not changed.
    pub item: Option<[u8; 16]>,
    /// Name of the ready-made book this is or was made from.
    pub origin: Option<String>,
}

/// Order of the player's spellbooks, with the ready-made ones among them.
///
/// Books that it does not mention are not lost: they follow at the end of the list. That is how
/// books arrive from an older build, another tab or an imported backup.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CodexLayout {
    pub places: Vec<CodexPlace>,
    /// Ready-made books that the player removed.
    pub removed: Vec<String>,
    /// The equipped book.
    pub chosen: CodexPlace,
}

impl CodexLayout {
    /// `None` if the list would not fit a field.
    pub fn to_bytes(&self) -> Option<Vec<u8>> {
        let mut out = vec![CODEX_LAYOUT_FORMAT];
        out.extend(to_postcard(self));
        (out.len() <= MAX_FIELD_BYTES).then_some(out)
    }

    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        match bytes.split_first()? {
            (&CODEX_LAYOUT_FORMAT, body) => from_postcard_exact(body),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------------------------- data model

/// Build stamp tying a stored creation or profile to the content tables it was validated against
/// (§2.2, §2.5).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct ContentStamp {
    pub sim_version: u32,
    pub content_hash: u64,
}

impl ContentStamp {
    /// Stamp for the current `SIM_VERSION` and compiled `tables`.
    pub fn current(tables: &crate::Tables) -> Self {
        ContentStamp {
            sim_version: sim::SIM_VERSION,
            content_hash: tables.content_hash,
        }
    }
}

/// Creation kind stored in a profile or share bundle (§2.2).
///
/// Postcard encodes discriminants `Spellbook = 0`, `Skin = 1`, `Map = 2`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum ItemKind {
    Spellbook = 0,
    Skin = 1,
    Map = 2,
}

impl ItemKind {
    /// Maximum number of live items of this kind in one profile (§1).
    pub const fn max_live(self) -> usize {
        match self {
            ItemKind::Spellbook => MAX_SPELLBOOKS,
            ItemKind::Skin => MAX_SKINS,
            ItemKind::Map => MAX_MAPS,
        }
    }

    /// Maximum byte length of a single live item's payload (§1).
    pub const fn max_bytes(self) -> usize {
        match self {
            ItemKind::Spellbook => MAX_SPELLBOOK_BYTES,
            ItemKind::Skin => MAX_SKIN_BYTES,
            ItemKind::Map => MAX_MAP_BYTES,
        }
    }
}

/// Optional attribution for a creation that is not the player's own (§2.2).
///
/// Display text only — never used for authentication or trust. A `provenance` that fails
/// validation on read is cleared to `None` while keeping the creation.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Provenance {
    /// Downloaded or remixed from the Community Gallery (`id` = SHA-256 content address; `author`
    /// = 1–16 chars, no control chars).
    Gallery { id: [u8; 32], author: String },
    /// Saved from another player in a match or from the Party shelf (`name` = 1–16 chars, no
    /// control chars).
    Player { name: String },
}

/// One single-value profile field entry (§2.2, §2.3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldEntry {
    pub key: u16,
    pub updated: u64,
    pub bytes: Vec<u8>,
}

/// One creation (or tombstone) inside a profile or share bundle (§2.2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Item {
    /// Random stable id for the life of the creation (in bundles: `0, 1, 2…` big-endian).
    pub id: [u8; 16],
    pub kind: ItemKind,
    /// Optional fixed UI slot; `None` = library only. Always `None` in bundles and tombstones.
    pub slot: Option<u8>,
    /// Display name (≤ 32 chars, no control chars).
    pub name: String,
    /// Milliseconds since Unix epoch.
    pub updated: u64,
    /// Tombstone marker; when `true`, `bytes` must be empty and `provenance` must be `None`.
    pub deleted: bool,
    /// Content tables stamp the item's bytes were last validated against.
    pub stamp: ContentStamp,
    /// Where a creation not authored by this player came from.
    pub provenance: Option<Provenance>,
    /// Canonical creation bytes (`[SPELLBOOK_FORMAT] ++ postcard`, canonical skin, or `LevelBlob`).
    pub bytes: Vec<u8>,
}

/// Wire body and in-memory document for a Artificers profile (`profiles-spec.md` §2.2).
///
/// Canonical encoding sorts `fields` by `key`, `items` by `id`, `stats` by stat id, and `feats`
/// by feat id, with no duplicates.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileBody {
    /// Random label minted once per profile (not an identity; all zero in a `BUNDLE`).
    pub profile_id: [u8; 16],
    /// Build stamp that wrote these bytes.
    pub stamp: ContentStamp,
    pub written_ms: u64,
    pub fields: Vec<FieldEntry>,
    pub items: Vec<Item>,
    /// `(StatId, value)` pairs.
    pub stats: Vec<(u16, u64)>,
    /// `(FeatId, earned_ms)` pairs (earliest wins on merge).
    pub feats: Vec<(u16, u64)>,
}

/// Primary alias matching `profiles-spec.md` §3–§4.
pub type Profile = ProfileBody;

/// Live item counts plus tombstone count in a [`Profile`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ItemCounts {
    pub spellbooks: usize,
    pub skins: usize,
    pub maps: usize,
    pub tombstones: usize,
}

impl ItemCounts {
    pub const fn live_for(self, kind: ItemKind) -> usize {
        match kind {
            ItemKind::Spellbook => self.spellbooks,
            ItemKind::Skin => self.skins,
            ItemKind::Map => self.maps,
        }
    }

    pub const fn exceeds_any_cap(self) -> bool {
        self.spellbooks > MAX_SPELLBOOKS
            || self.skins > MAX_SKINS
            || self.maps > MAX_MAPS
            || self.tombstones > MAX_TOMBSTONES
    }
}

impl Profile {
    /// Counts live items per kind and tombstones.
    pub fn item_counts(&self) -> ItemCounts {
        let mut c = ItemCounts::default();
        for item in &self.items {
            if item.deleted {
                c.tombstones += 1;
            } else {
                match item.kind {
                    ItemKind::Spellbook => c.spellbooks += 1,
                    ItemKind::Skin => c.skins += 1,
                    ItemKind::Map => c.maps += 1,
                }
            }
        }
        c
    }

    /// Returns `true` if the profile exceeds any §1 collection or encoded-size cap (taking
    /// tombstone expiry at `now_ms` into account).
    pub fn is_over_quota(&self, now_ms: u64) -> bool {
        matches!(
            encode(self, now_ms),
            Err(EncodeError::OverCap | EncodeError::TooLarge)
        )
    }

    /// Looks up a field entry by key.
    pub fn field(&self, key: u16) -> Option<&FieldEntry> {
        self.fields.iter().find(|f| f.key == key)
    }

    /// Returns the player's display name (field 1), if set and valid.
    pub fn display_name(&self) -> Option<&str> {
        let entry = self.field(FIELD_DISPLAY_NAME)?;
        let s = core::str::from_utf8(&entry.bytes).ok()?;
        valid_display_name(s).then_some(s)
    }

    /// Returns the player's [`SyncedSettings`] (field 2), if set and valid.
    pub fn synced_settings(&self) -> Option<SyncedSettings> {
        SyncedSettings::from_bytes(&self.field(FIELD_SYNCED_SETTINGS)?.bytes)
    }

    /// Returns the active title [`FeatId`] (field 3), or `None` if unset or `0`.
    pub fn active_title(&self) -> Option<FeatId> {
        let bytes = &self.field(FIELD_ACTIVE_TITLE)?.bytes;
        if bytes.len() != 2 {
            return None;
        }
        let id = u16::from_le_bytes([bytes[0], bytes[1]]);
        (id != 0).then_some(id)
    }

    /// Returns the default spellbook item id (field 4), if set and 16 bytes.
    pub fn default_spellbook(&self) -> Option<[u8; 16]> {
        self.field(FIELD_DEFAULT_SPELLBOOK)?
            .bytes
            .as_slice()
            .try_into()
            .ok()
    }

    /// Returns the equipped skin item id (field 5), if set and 16 bytes.
    pub fn equipped_skin(&self) -> Option<[u8; 16]> {
        self.field(FIELD_EQUIPPED_SKIN)?
            .bytes
            .as_slice()
            .try_into()
            .ok()
    }

    /// Returns the order of the player's spellbooks (field 6), if set and readable.
    pub fn codex_layout(&self) -> Option<CodexLayout> {
        CodexLayout::from_bytes(&self.field(FIELD_CODEX)?.bytes)
    }

    /// Returns a lifetime stat value, or `0` if absent.
    pub fn stat(&self, id: StatId) -> u64 {
        self.stats
            .iter()
            .find(|&&(k, _)| k == id)
            .map_or(0, |&(_, v)| v)
    }

    /// Returns the timestamp when `id` was earned, if present.
    pub fn feat_earned_ms(&self, id: FeatId) -> Option<u64> {
        self.feats.iter().find(|&&(k, _)| k == id).map(|&(_, t)| t)
    }

    /// Returns `true` if the profile has earned feat `id`.
    pub fn has_feat(&self, id: FeatId) -> bool {
        self.feat_earned_ms(id).is_some()
    }

    /// Bitmask of the 10 built-in Grimoire Feats (§6.1): bit `id - 1` is set for `id` in `1..=10`.
    pub fn known_feat_bitmask(&self) -> u16 {
        let mut mask = 0u16;
        for &(id, _) in &self.feats {
            if (1..=10).contains(&id) {
                mask |= 1u16 << (id - 1);
            }
        }
        mask
    }

    /// Extracts all live items (stripped of `slot`) ready for [`encode_bundle`] ("Share All
    /// Creations", §10.1 & §10.8).
    pub fn to_bundle_items(&self) -> Vec<Item> {
        self.items
            .iter()
            .filter(|i| !i.deleted)
            .map(|i| {
                let mut copy = i.clone();
                copy.slot = None;
                copy
            })
            .collect()
    }
}
