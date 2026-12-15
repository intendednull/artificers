//! Binary container encoder & untrusted decoder for `.artificers` profiles and share bundles
//! (`profiles-spec.md` §2.1, §2.2, §3, §10.1, §10.2).

use core::fmt;
use core::marker::PhantomData;

use serde::Deserialize;
use serde::de::{Deserializer, Error as _, SeqAccess, Visitor};
use sim::Tables;

use crate::share::{b64_decode, b64_encode, deflate, to_postcard};

use super::validate::{
    ImportReport, valid_item_name, valid_provenance, valid_tombstone_name, validate_body_entries,
};
use super::xxh3::xxh3_64;
use super::{
    ContentStamp, FLAG_BUNDLE, FLAG_PROFILE, FieldEntry, INLINE_SHARE_MAX_CHARS,
    INLINE_SHARE_MAX_INFLATED, Item, MAX_FEATS, MAX_FIELD_BYTES, MAX_FIELDS, MAX_STATS,
    MAX_TOTAL_ITEMS, PROFILE_FORMAT, PROFILE_HEADER_LEN, PROFILE_MAGIC, PROFILE_MAX_BYTES,
    PROFILE_OVERHEAD_LEN, Profile, ProfileBody, TOMBSTONE_TTL_MS,
};

/// Result of decoding an untrusted `.artificers` container (§3).
///
/// Full profiles and share bundles are strictly distinguished at the container level and never
/// coerced into one another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decoded {
    Profile(Profile),
    Bundle(Vec<Item>),
}

/// Whole-container failure returned by [`decode`] or [`decode_inline_share`] (§3 steps 1–3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileError {
    /// Input or declared length exceeds the size cap (4 MiB for `.artificers`, 8192 chars / 64 KiB
    /// inflated for inline `#share=` links).
    TooLarge,
    /// Magic header does not match `ARPF`.
    NotAProfile,
    /// Input ended before the full header, declared body, and 8-byte checksum.
    Truncated,
    /// Trailing `xxh3_64` checksum did not match the preceding bytes.
    Checksum,
    /// Container `format` is newer than [`PROFILE_FORMAT`] (made by a newer version of the game).
    NewerFormat(u16),
    /// Invalid header flags/version, bad postcard encoding, trailing bytes, count cap overflow,
    /// non-canonical ordering, duplicate keys/ids, or violated bundle restrictions.
    Malformed,
}

impl fmt::Display for ProfileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ProfileError::TooLarge => write!(f, "profile exceeds maximum size"),
            ProfileError::NotAProfile => write!(f, "not a .artificers profile file"),
            ProfileError::Truncated => write!(f, "profile file is truncated"),
            ProfileError::Checksum => write!(f, "profile file checksum mismatch"),
            ProfileError::NewerFormat(v) => {
                write!(
                    f,
                    "profile format {v} was made by a newer version of the game"
                )
            }
            ProfileError::Malformed => write!(f, "profile file is malformed"),
        }
    }
}

/// Why [`encode`] or [`encode_bundle`] refused to emit bytes (§3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// Collection count or per-entry byte length exceeds §1 caps (profile is over quota).
    OverCap,
    /// Encoded container exceeds 4 MiB ([`PROFILE_MAX_BYTES`]).
    TooLarge,
    /// Duplicate field key, item id, stat id, or feat id.
    DuplicateId,
    /// An entry broke structural invariants (bad name, invalid tombstone, bad provenance, or a
    /// tombstone passed into a bundle).
    InvalidEntry,
}

impl fmt::Display for EncodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EncodeError::OverCap => write!(f, "profile exceeds collection or entry caps"),
            EncodeError::TooLarge => write!(f, "encoded profile exceeds 4 MiB"),
            EncodeError::DuplicateId => write!(f, "profile contains duplicate keys or ids"),
            EncodeError::InvalidEntry => write!(f, "profile contains an invalid entry"),
        }
    }
}

/// Bounded deserialization mirror of [`ProfileBody`] (identical postcard layout) that rejects
/// oversized collection lengths before allocating.
#[derive(Deserialize)]
struct WireProfileBody {
    profile_id: [u8; 16],
    stamp: ContentStamp,
    written_ms: u64,
    #[serde(deserialize_with = "deserialize_bounded_vec::<_, _, MAX_FIELDS>")]
    fields: Vec<FieldEntry>,
    #[serde(deserialize_with = "deserialize_bounded_vec::<_, _, MAX_TOTAL_ITEMS>")]
    items: Vec<Item>,
    #[serde(deserialize_with = "deserialize_bounded_vec::<_, _, MAX_STATS>")]
    stats: Vec<(u16, u64)>,
    #[serde(deserialize_with = "deserialize_bounded_vec::<_, _, MAX_FEATS>")]
    feats: Vec<(u16, u64)>,
}

impl From<WireProfileBody> for ProfileBody {
    fn from(w: WireProfileBody) -> Self {
        ProfileBody {
            profile_id: w.profile_id,
            stamp: w.stamp,
            written_ms: w.written_ms,
            fields: w.fields,
            items: w.items,
            stats: w.stats,
            feats: w.feats,
        }
    }
}

fn deserialize_bounded_vec<'de, D, T, const MAX: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct BoundedVecVisitor<T, const MAX: usize>(PhantomData<T>);

    impl<'de, T: Deserialize<'de>, const MAX: usize> Visitor<'de> for BoundedVecVisitor<T, MAX> {
        type Value = Vec<T>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "a sequence of at most {MAX} elements")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            if let Some(hint) = seq.size_hint()
                && hint > MAX
            {
                return Err(A::Error::custom("sequence exceeds cap"));
            }
            let init_cap = seq.size_hint().unwrap_or(0).min(MAX).min(64);
            let mut out = Vec::with_capacity(init_cap);
            while let Some(elem) = seq.next_element()? {
                if out.len() >= MAX {
                    return Err(A::Error::custom("sequence exceeds cap"));
                }
                out.push(elem);
            }
            Ok(out)
        }
    }

    deserializer.deserialize_seq(BoundedVecVisitor::<T, MAX>(PhantomData))
}

/// Encodes a [`Profile`] into canonical `.artificers` container bytes (`flags = 0`; §2.1, §2.2,
/// §3, §4).
///
/// Tombstones older than 180 days relative to `now_ms` are dropped before encoding (§4). Entries
/// are canonically sorted by key/id so equal profiles encode to equal bytes. Refuses to produce
/// bytes if any cap is exceeded or any entry breaks structural invariants.
pub fn encode(profile: &Profile, now_ms: u64) -> Result<Vec<u8>, EncodeError> {
    let mut canonical = ProfileBody {
        profile_id: profile.profile_id,
        stamp: profile.stamp,
        written_ms: profile.written_ms,
        fields: profile.fields.clone(),
        items: profile
            .items
            .iter()
            .filter(|i| !(i.deleted && now_ms.saturating_sub(i.updated) > TOMBSTONE_TTL_MS))
            .cloned()
            .collect(),
        stats: profile.stats.clone(),
        feats: profile.feats.clone(),
    };

    canonical.fields.sort_by_key(|f| f.key);
    if canonical.fields.windows(2).any(|w| w[0].key == w[1].key) {
        return Err(EncodeError::DuplicateId);
    }
    canonical.items.sort_by_key(|i| i.id);
    if canonical.items.windows(2).any(|w| w[0].id == w[1].id) {
        return Err(EncodeError::DuplicateId);
    }
    canonical.stats.sort_by_key(|&(id, _)| id);
    if canonical.stats.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err(EncodeError::DuplicateId);
    }
    canonical.feats.sort_by_key(|&(id, _)| id);
    if canonical.feats.windows(2).any(|w| w[0].0 == w[1].0) {
        return Err(EncodeError::DuplicateId);
    }

    check_encode_caps(&canonical)?;
    frame_container(&canonical, FLAG_PROFILE)
}

/// Encodes a slice of live items as a canonical `FLAG_BUNDLE` (items-only) `.artificers` share
/// bundle (§10.1).
///
/// By construction a bundle carries zero display name, settings, stats, feats, profile id,
/// tombstones, or slots. Item ids are assigned `0, 1, 2…` big-endian in order; `provenance`
/// travels with each item.
pub fn encode_bundle(
    items: &[Item],
    stamp: ContentStamp,
    written_ms: u64,
) -> Result<Vec<u8>, EncodeError> {
    let mut normalized = Vec::with_capacity(items.len());
    for (idx, item) in items.iter().enumerate() {
        if item.deleted {
            return Err(EncodeError::InvalidEntry);
        }
        let mut copy = item.clone();
        copy.id = (idx as u128).to_be_bytes();
        copy.slot = None;
        copy.deleted = false;
        normalized.push(copy);
    }

    let body = ProfileBody {
        profile_id: [0u8; 16],
        stamp,
        written_ms,
        fields: Vec::new(),
        items: normalized,
        stats: Vec::new(),
        feats: Vec::new(),
    };

    check_encode_caps(&body)?;
    frame_container(&body, FLAG_BUNDLE)
}

fn check_encode_caps(body: &ProfileBody) -> Result<(), EncodeError> {
    if body.fields.len() > MAX_FIELDS
        || body.stats.len() > MAX_STATS
        || body.feats.len() > MAX_FEATS
        || body.item_counts().exceeds_any_cap()
    {
        return Err(EncodeError::OverCap);
    }
    for f in &body.fields {
        if f.bytes.len() > MAX_FIELD_BYTES {
            return Err(EncodeError::OverCap);
        }
    }
    for item in &body.items {
        if item.deleted {
            if !item.bytes.is_empty() || item.provenance.is_some() {
                return Err(EncodeError::InvalidEntry);
            }
            if !valid_tombstone_name(&item.name) {
                return Err(EncodeError::InvalidEntry);
            }
        } else {
            if !valid_item_name(&item.name) {
                return Err(EncodeError::InvalidEntry);
            }
            if item.bytes.len() > item.kind.max_bytes() {
                return Err(EncodeError::OverCap);
            }
            if let Some(ref prov) = item.provenance
                && !valid_provenance(prov)
            {
                return Err(EncodeError::InvalidEntry);
            }
        }
    }
    Ok(())
}

fn frame_container(body: &ProfileBody, flags: u16) -> Result<Vec<u8>, EncodeError> {
    let payload = to_postcard(body);
    let total_len = PROFILE_OVERHEAD_LEN
        .checked_add(payload.len())
        .ok_or(EncodeError::TooLarge)?;
    if total_len > PROFILE_MAX_BYTES {
        return Err(EncodeError::TooLarge);
    }
    let body_len = u32::try_from(payload.len()).map_err(|_| EncodeError::TooLarge)?;

    let mut out = Vec::with_capacity(total_len);
    out.extend_from_slice(&PROFILE_MAGIC);
    out.extend_from_slice(&PROFILE_FORMAT.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&body_len.to_le_bytes());
    out.extend_from_slice(&payload);
    let checksum = xxh3_64(&out);
    out.extend_from_slice(&checksum.to_le_bytes());
    Ok(out)
}

/// Decodes and validates untrusted `.artificers` bytes (profile file, browser store, cloud object,
/// or share bundle) in the exact order of `profiles-spec.md` §3.
///
/// Panic-free, bounded-memory, and always terminates. Failures in steps 1–3 reject the whole
/// container with [`ProfileError`]; failures in steps 4–5 drop only the offending entry and
/// record it in [`ImportReport`] (except a content-rule failure on a profile item with a
/// `content_hash` stamp mismatch, which is kept and listed in `report.needs_attention` per §2.5).
/// A stored Format 3 spellbook whose only looks problem is a template `kind` from a newer build
/// is kept byte for byte and also listed in `report.needs_attention` (`items-spec.md` §2).
pub fn decode(
    bytes: &[u8],
    tables: &Tables,
    now_ms: u64,
) -> Result<(Decoded, ImportReport), ProfileError> {
    // Step 1: length, magic, format, flags, exact framing, checksum — zero allocations.
    if bytes.len() > PROFILE_MAX_BYTES {
        return Err(ProfileError::TooLarge);
    }
    if bytes.len() >= PROFILE_MAGIC.len() {
        if bytes[..4] != PROFILE_MAGIC {
            return Err(ProfileError::NotAProfile);
        }
    } else if !PROFILE_MAGIC.starts_with(bytes) {
        return Err(ProfileError::NotAProfile);
    } else {
        return Err(ProfileError::Truncated);
    }
    if bytes.len() < PROFILE_OVERHEAD_LEN {
        return Err(ProfileError::Truncated);
    }

    let format = u16::from_le_bytes([bytes[4], bytes[5]]);
    if format > PROFILE_FORMAT {
        return Err(ProfileError::NewerFormat(format));
    }
    if format == 0 {
        return Err(ProfileError::Malformed);
    }

    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    if flags != FLAG_PROFILE && flags != FLAG_BUNDLE {
        return Err(ProfileError::Malformed);
    }
    let is_bundle = flags == FLAG_BUNDLE;

    let body_len = u32::from_le_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]) as usize;
    let expected_len = PROFILE_OVERHEAD_LEN
        .checked_add(body_len)
        .ok_or(ProfileError::TooLarge)?;
    if expected_len > PROFILE_MAX_BYTES {
        return Err(ProfileError::TooLarge);
    }
    if bytes.len() < expected_len {
        return Err(ProfileError::Truncated);
    }
    if bytes.len() > expected_len {
        return Err(ProfileError::Malformed);
    }

    let payload_end = PROFILE_HEADER_LEN + body_len;
    let stored_checksum = u64::from_le_bytes([
        bytes[payload_end],
        bytes[payload_end + 1],
        bytes[payload_end + 2],
        bytes[payload_end + 3],
        bytes[payload_end + 4],
        bytes[payload_end + 5],
        bytes[payload_end + 6],
        bytes[payload_end + 7],
    ]);
    if xxh3_64(&bytes[..payload_end]) != stored_checksum {
        return Err(ProfileError::Checksum);
    }

    // Step 2: postcard decode with no trailing bytes and bounded outer sequences.
    let payload = &bytes[PROFILE_HEADER_LEN..payload_end];
    let wire: WireProfileBody = match postcard::take_from_bytes(payload) {
        Ok((v, [])) => v,
        _ => return Err(ProfileError::Malformed),
    };
    let mut body = ProfileBody::from(wire);

    // Step 3: §1 counts, strict canonical order (no duplicates), and §10.1 bundle restrictions.
    if body.fields.len() > MAX_FIELDS
        || body.stats.len() > MAX_STATS
        || body.feats.len() > MAX_FEATS
        || body.item_counts().exceeds_any_cap()
    {
        return Err(ProfileError::Malformed);
    }
    if !body.fields.windows(2).all(|w| w[0].key < w[1].key)
        || !body.items.windows(2).all(|w| w[0].id < w[1].id)
        || !body.stats.windows(2).all(|w| w[0].0 < w[1].0)
        || !body.feats.windows(2).all(|w| w[0].0 < w[1].0)
    {
        return Err(ProfileError::Malformed);
    }
    if is_bundle {
        if body.profile_id != [0u8; 16]
            || !body.fields.is_empty()
            || !body.stats.is_empty()
            || !body.feats.is_empty()
        {
            return Err(ProfileError::Malformed);
        }
        for (idx, item) in body.items.iter().enumerate() {
            if item.deleted || item.slot.is_some() || item.id != (idx as u128).to_be_bytes() {
                return Err(ProfileError::Malformed);
            }
        }
    }

    // Steps 4 & 5: per-entry lengths, names, provenance, clock clamp, and content validators.
    let report = validate_body_entries(&mut body, is_bundle, tables, now_ms);

    let decoded = if is_bundle {
        Decoded::Bundle(body.items)
    } else {
        Decoded::Profile(body)
    };
    Ok((decoded, report))
}

/// Wraps canonical `FLAG_BUNDLE` bytes as an unpadded base64url-deflate inline `#share=` payload
/// (`profiles-spec.md` §10.2).
pub fn encode_inline_share(bundle_bytes: &[u8]) -> Result<String, ProfileError> {
    if bundle_bytes.len() > INLINE_SHARE_MAX_INFLATED {
        return Err(ProfileError::TooLarge);
    }
    let encoded = b64_encode(&deflate(bundle_bytes));
    if encoded.len() > INLINE_SHARE_MAX_CHARS {
        return Err(ProfileError::TooLarge);
    }
    Ok(encoded)
}

/// Decodes and validates an untrusted inline `#share=<fragment>` payload with hard input
/// (8 192 chars) and inflate (64 KiB) bounds (`profiles-spec.md` §10.2).
///
/// Rejects full profiles (`flags = 0`) with [`ProfileError::Malformed`].
pub fn decode_inline_share(
    fragment: &str,
    tables: &Tables,
    now_ms: u64,
) -> Result<(Vec<Item>, ImportReport), ProfileError> {
    let trimmed = fragment.trim();
    if trimmed.is_empty() {
        return Err(ProfileError::Malformed);
    }
    if trimmed.len() > INLINE_SHARE_MAX_CHARS {
        return Err(ProfileError::TooLarge);
    }
    let compressed = b64_decode(trimmed, INLINE_SHARE_MAX_CHARS).ok_or(ProfileError::Malformed)?;
    let inflated =
        miniz_oxide::inflate::decompress_to_vec_with_limit(&compressed, INLINE_SHARE_MAX_INFLATED)
            .map_err(|err| match err.status {
                miniz_oxide::inflate::TINFLStatus::HasMoreOutput => ProfileError::TooLarge,
                _ => ProfileError::Malformed,
            })?;
    let (decoded, report) = decode(&inflated, tables, now_ms)?;
    match decoded {
        Decoded::Bundle(items) => Ok((items, report)),
        Decoded::Profile(_) => Err(ProfileError::Malformed),
    }
}
