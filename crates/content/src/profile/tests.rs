//! Comprehensive unit, boundary, merge-property, and deterministic mutation-fuzz tests for
//! `content::profile` (`profiles-spec.md` §1–§4, §6.1, §10.1–§10.2).

use std::collections::BTreeSet;

use sim::{MatId, SpellRef, Spellbook, Tables};

use crate::items::{
    ITEM_KIND_COUNT, ItemCodecError, ItemLooks, ItemLooksError, SPELLBOOK_FORMAT_ITEMS,
    SpellbookDoc, encode_spellbook_doc, validate_item_looks,
};
use crate::level::{
    LEVEL_FORMAT, LevelData, LevelMeta, LevelTheme, SuddenDeathDefault, WindProfile,
};
use crate::share::{SPELLBOOK_FORMAT, deflate, to_postcard};
use crate::skin::{CUSTOM_SLOTS, Skin};
use crate::{builtin, compile, load, spellbooks};

use super::codec::encode_inline_share;
use super::validate::ItemContentVerdict;
use super::xxh3::xxh3_64;
use super::*;

// ------------------------------------------------------------------------------- test fixtures

fn test_tables() -> Tables {
    compile(&load(&builtin::files()).unwrap()).unwrap()
}

fn valid_spellbook(tables: &Tables, name: &str) -> Spellbook {
    let mut b = tables.default_spellbook.clone();
    b.name = name.into();
    b
}

fn valid_spellbook_bytes(tables: &Tables, name: &str) -> Vec<u8> {
    spellbook_item_bytes(&valid_spellbook(tables, name))
}

fn valid_skin(epitaph: &str) -> Skin {
    let mut custom = [[0u8; 3]; CUSTOM_SLOTS];
    for (i, c) in custom.iter_mut().enumerate() {
        *c = [(i * 15) as u8, (i * 11) as u8, (i * 7) as u8];
    }
    let mut s = Skin::with_custom(custom);
    s.robe.fill(1);
    s.hat.fill(2);
    s.tombstone.fill(3);
    s.epitaph = epitaph.into();
    assert!(s.validate().is_ok());
    s
}

fn valid_skin_bytes(epitaph: &str) -> Vec<u8> {
    valid_skin(epitaph).to_canonical().unwrap()
}

fn valid_map(title: &str) -> LevelData {
    let (w, h) = (256u16, 160u16);
    let mut cells = vec![MatId(0); usize::from(w) * usize::from(h)];
    // Stone (id 2) in rows 112..160 => 48/160 = 30% density (in 12..=72%).
    for c in &mut cells[112 * usize::from(w)..] {
        *c = MatId(2);
    }
    LevelData {
        meta: LevelMeta {
            format: LEVEL_FORMAT,
            title: title.into(),
            author: "tester".into(),
            theme: LevelTheme::CopperFoundry,
            gravity_pct: 100,
            wind_profile: WindProfile::Calm,
            sudden_death: SuddenDeathDefault::LavaTide,
            spawns: vec![[64, 111], [192, 111]],
        },
        w,
        h,
        cells,
    }
}

fn valid_map_bytes(title: &str) -> Vec<u8> {
    valid_map(title).to_blob().unwrap()
}

fn make_id(n: u128) -> [u8; 16] {
    n.to_be_bytes()
}

#[allow(clippy::too_many_arguments)]
fn make_item(
    id: u128,
    kind: ItemKind,
    name: &str,
    slot: Option<u8>,
    updated: u64,
    stamp: ContentStamp,
    provenance: Option<Provenance>,
    bytes: Vec<u8>,
) -> Item {
    Item {
        id: make_id(id),
        kind,
        slot,
        name: name.into(),
        updated,
        deleted: false,
        stamp,
        provenance,
        bytes,
    }
}

fn make_tombstone(id: u128, kind: ItemKind, name: &str, updated: u64, stamp: ContentStamp) -> Item {
    Item {
        id: make_id(id),
        kind,
        slot: None,
        name: name.into(),
        updated,
        deleted: true,
        stamp,
        provenance: None,
        bytes: Vec::new(),
    }
}

/// Crafts a raw container frame with a valid `xxh3_64` checksum (bypassing `encode` checks) so
/// decoder error paths and per-entry skip paths can be tested directly.
fn raw_container(format: u16, flags: u16, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(PROFILE_OVERHEAD_LEN + payload.len());
    out.extend_from_slice(&PROFILE_MAGIC);
    out.extend_from_slice(&format.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    let cksum = xxh3_64(&out);
    out.extend_from_slice(&cksum.to_le_bytes());
    out
}

fn resign_container(buf: &mut [u8]) {
    if buf.len() >= PROFILE_OVERHEAD_LEN {
        let end = buf.len() - PROFILE_CHECKSUM_LEN;
        let cksum = xxh3_64(&buf[..end]);
        buf[end..].copy_from_slice(&cksum.to_le_bytes());
    }
}

struct XorShift64(u64);

impl XorShift64 {
    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn next_usize(&mut self, bound: usize) -> usize {
        if bound == 0 {
            0
        } else {
            (self.next_u64() as usize) % bound
        }
    }
}

// ------------------------------------------------------------------------------- XXH3-64 checks

#[test]
fn xxh3_64_matches_official_vectors_and_workspace_xxhash_rust() {
    // Official XXH3_64bits reference values (seed = 0, default secret).
    assert_eq!(xxh3_64(b""), 0x2d06_8005_38d3_94c2);
    assert_eq!(xxh3_64(&[0u8]), 0xc44b_dff4_074e_ecdb);

    // Every short tier (1..=3, 4..=8) is sensitive to every byte and length.
    let mut short_hashes = BTreeSet::new();
    for sample in [
        &b"a"[..],
        &b"b"[..],
        &b"ab"[..],
        &b"abc"[..],
        &b"abcd"[..],
        &b"abcde"[..],
        &b"abcdef"[..],
        &b"abcdefg"[..],
        &b"abcdefgh"[..],
    ] {
        assert!(short_hashes.insert(xxh3_64(sample)));
    }

    // Cross-check 9..=16 tier directly against `sim::sim_id` (uses workspace `xxhash-rust` on
    // 12 bytes).
    for h in [0u64, 1, 42, 0xDEAD_BEEF_CAFE_BABE, u64::MAX] {
        let mut bytes = [0u8; 12];
        bytes[..4].copy_from_slice(&sim::SIM_VERSION.to_le_bytes());
        bytes[4..].copy_from_slice(&h.to_le_bytes());
        assert_eq!(xxh3_64(&bytes), sim::sim_id(h));
    }

    // Cross-check 17..=128, 129..=240, 241..=1024, and >1024 multi-block tiers directly against
    // `Tables::compute_content_hash` (uses workspace `xxhash-rust`).
    let mut tiny = Tables::minimal();
    tiny.materials.clear();
    tiny.modules.clear();
    tiny.utilities.clear();
    tiny.blasts.clear();
    tiny.calamities.clear();
    tiny.sfx_classes.clear();
    for pad_len in [0usize, 80, 160, 400, 1200, 5000] {
        let mut t = tiny.clone();
        if pad_len > 0 {
            t.sfx_classes.push("x".repeat(pad_len));
        }
        let expected = t.compute_content_hash();
        t.content_hash = 0;
        let encoded = postcard::to_allocvec(&t).unwrap();
        assert_eq!(
            xxh3_64(&encoded),
            expected,
            "XXH3_64 mismatch against xxhash-rust for Tables payload len={}",
            encoded.len()
        );
    }

    let mut tables = test_tables();
    let expected_hash = tables.compute_content_hash();
    tables.content_hash = 0;
    let encoded = postcard::to_allocvec(&tables).unwrap();
    assert!(encoded.len() > 1024, "expected multi-block tables payload");
    assert_eq!(xxh3_64(&encoded), expected_hash);
}

// ------------------------------------------------------------------------------- round-trip tests

#[test]
fn full_profile_round_trip_canonical_and_accessors() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    let settings = SyncedSettings {
        master: 75,
        sfx: 90,
        ambience: 45,
        muted: false,
        colorblind: 2,
        outline: 2,
        reduced_flash: true,
    };

    let book_id = make_id(10);
    let skin_id = make_id(20);
    let map_id = make_id(30);

    let profile = Profile {
        profile_id: [0xAB; 16],
        stamp,
        written_ms: now,
        // Intentionally unsorted to verify canonicalization.
        fields: vec![
            FieldEntry {
                key: 99, // unknown future field must round-trip untouched
                updated: now - 50,
                bytes: vec![1, 2, 3, 4],
            },
            FieldEntry {
                key: FIELD_EQUIPPED_SKIN,
                updated: now - 10,
                bytes: skin_id.to_vec(),
            },
            FieldEntry {
                key: FIELD_DEFAULT_SPELLBOOK,
                updated: now - 20,
                bytes: book_id.to_vec(),
            },
            FieldEntry {
                key: FIELD_ACTIVE_TITLE,
                updated: now - 30,
                bytes: FEAT_CHAIN_ALCHEMIST.to_le_bytes().to_vec(),
            },
            FieldEntry {
                key: FIELD_SYNCED_SETTINGS,
                updated: now - 40,
                bytes: settings.to_bytes(),
            },
            FieldEntry {
                key: FIELD_DISPLAY_NAME,
                updated: now - 5,
                bytes: b"Morgana".to_vec(),
            },
        ],
        items: vec![
            make_item(
                30,
                ItemKind::Map,
                "Foundry Pit",
                Some(0),
                now - 100,
                stamp,
                Some(Provenance::Gallery {
                    id: [0x55; 32],
                    author: "Vesper".into(),
                }),
                valid_map_bytes("Foundry Pit"),
            ),
            make_item(
                20,
                ItemKind::Skin,
                "Cinder Robes",
                None,
                now - 200,
                stamp,
                Some(Provenance::Player {
                    name: "Alaric".into(),
                }),
                valid_skin_bytes("Burn bright."),
            ),
            make_item(
                10,
                ItemKind::Spellbook,
                "Pyre Grimoire",
                Some(0),
                now - 300,
                stamp,
                None,
                valid_spellbook_bytes(&tables, "Pyre Grimoire"),
            ),
            make_tombstone(5, ItemKind::Spellbook, "Old Book", now - 1_000, stamp),
        ],
        stats: vec![
            (999, 77), // unknown future stat preserved
            (STAT_SELF_KOS, 3),
            (STAT_CHAIN_EXPLOSIONS, 14),
            (STAT_BIGGEST_TURN_DMG, 88),
            (STAT_MATCHES_WON, 9),
            (STAT_MATCHES_PLAYED, 15),
        ],
        feats: ALL_FEATS
            .iter()
            .rev()
            .map(|f| (f.id, now - u64::from(f.id) * 1000))
            .chain(core::iter::once((777, now - 42))) // unknown future feat preserved
            .collect(),
    };

    let bytes = encode(&profile, now).unwrap();
    assert_eq!(&bytes[0..4], &PROFILE_MAGIC);
    assert_eq!(u16::from_le_bytes([bytes[4], bytes[5]]), PROFILE_FORMAT);
    assert_eq!(u16::from_le_bytes([bytes[6], bytes[7]]), FLAG_PROFILE);
    assert_eq!(PROFILE_HASH_DOMAIN, "artificers-profile-v1");

    let (decoded, report) = decode(&bytes, &tables, now).unwrap();
    assert_eq!(report.kept, 3);
    assert!(report.skipped.is_empty());
    assert!(report.cleared_provenance.is_empty());
    assert!(report.needs_attention.is_empty());

    let Decoded::Profile(got) = decoded else {
        panic!("expected Decoded::Profile");
    };

    // Re-encoding the decoded canonical profile produces byte-for-byte identical output.
    assert_eq!(encode(&got, now).unwrap(), bytes);

    // Verify accessors and all 10 Grimoire Feats.
    assert_eq!(got.display_name(), Some("Morgana"));
    assert_eq!(got.synced_settings(), Some(settings));
    assert_eq!(got.active_title(), Some(FEAT_CHAIN_ALCHEMIST));
    assert_eq!(got.default_spellbook(), Some(book_id));
    assert_eq!(got.equipped_skin(), Some(skin_id));
    assert_eq!(got.field(99).unwrap().bytes, vec![1, 2, 3, 4]);
    assert_eq!(got.stat(STAT_MATCHES_PLAYED), 15);
    assert_eq!(got.stat(STAT_BIGGEST_TURN_DMG), 88);
    assert_eq!(got.stat(999), 77);
    assert_eq!(got.known_feat_bitmask(), 0b11_1111_1111);
    assert!(got.has_feat(777));
    assert_eq!(ALL_FEATS.len(), 10);
    for meta in &ALL_FEATS {
        assert_eq!(feat_meta(meta.id), Some(meta));
    }
    assert_eq!(feat_meta(0), None);
    assert_eq!(feat_meta(11), None);
    assert_eq!(
        got.items
            .iter()
            .find(|i| i.id == map_id)
            .unwrap()
            .provenance,
        Some(Provenance::Gallery {
            id: [0x55; 32],
            author: "Vesper".into()
        })
    );
}

#[test]
fn bundle_and_inline_share_round_trip() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    let items = vec![
        make_item(
            999,
            ItemKind::Spellbook,
            "Starter Ignis",
            Some(2), // must be stripped to None in bundle
            now,
            stamp,
            Some(Provenance::Player {
                name: "Sable".into(),
            }),
            valid_spellbook_bytes(&tables, "Starter Ignis"),
        ),
        make_item(
            123,
            ItemKind::Skin,
            "Ash Cloak",
            Some(0),
            now,
            stamp,
            Some(Provenance::Gallery {
                id: [0x11; 32],
                author: "Orin".into(),
            }),
            valid_skin_bytes("Dust to dust"),
        ),
    ];

    let bundle_bytes = encode_bundle(&items, stamp, now).unwrap();
    assert_eq!(
        u16::from_le_bytes([bundle_bytes[6], bundle_bytes[7]]),
        FLAG_BUNDLE
    );

    let (decoded, report) = decode(&bundle_bytes, &tables, now).unwrap();
    assert_eq!(report.kept, 2);
    assert!(report.skipped.is_empty());
    let Decoded::Bundle(got) = decoded else {
        panic!("expected Decoded::Bundle");
    };
    assert_eq!(got.len(), 2);
    assert_eq!(got[0].id, 0u128.to_be_bytes());
    assert_eq!(got[1].id, 1u128.to_be_bytes());
    assert_eq!(got[0].slot, None);
    assert_eq!(got[1].slot, None);
    assert_eq!(
        got[0].provenance,
        Some(Provenance::Player {
            name: "Sable".into()
        })
    );
    assert_eq!(
        got[1].provenance,
        Some(Provenance::Gallery {
            id: [0x11; 32],
            author: "Orin".into()
        })
    );

    // Inline #share= link round-trip.
    let frag = encode_inline_share(&bundle_bytes).unwrap();
    assert!(frag.len() <= INLINE_SHARE_TARGET_CHARS);
    let (inline_items, inline_report) = decode_inline_share(&frag, &tables, now).unwrap();
    assert_eq!(inline_items, got);
    assert_eq!(inline_report.kept, 2);

    // Inline share must refuse a full profile (flags = 0).
    let prof = Profile {
        profile_id: [1; 16],
        stamp,
        written_ms: now,
        ..Profile::default()
    };
    let prof_bytes = encode(&prof, now).unwrap();
    let prof_frag = encode_inline_share(&prof_bytes).unwrap();
    assert_eq!(
        decode_inline_share(&prof_frag, &tables, now),
        Err(ProfileError::Malformed)
    );
}

#[test]
fn inline_share_rejects_oversized_and_zip_bomb() {
    let tables = test_tables();
    let now = 1_800_000_000_000u64;

    // Fragment > 8192 chars rejected before inflating.
    let huge_frag = "A".repeat(INLINE_SHARE_MAX_CHARS + 1);
    assert_eq!(
        decode_inline_share(&huge_frag, &tables, now),
        Err(ProfileError::TooLarge)
    );

    // Deflate zip bomb: 256 KiB of zeros deflates to ~260 bytes, well inside 8192 chars,
    // but exceeds INLINE_SHARE_MAX_INFLATED (64 KiB).
    let bomb_raw = vec![0u8; 256 * 1024];
    let bomb_compressed = deflate(&bomb_raw);
    let bomb_frag = crate::share::b64_encode(&bomb_compressed);
    assert!(bomb_frag.len() < 1024);
    assert_eq!(
        decode_inline_share(&bomb_frag, &tables, now),
        Err(ProfileError::TooLarge)
    );
}

// ------------------------------------------------------------------------------- cap boundaries

#[test]
fn cap_boundaries_exact_and_overflow() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    let book_bytes = valid_spellbook_bytes(&tables, "Cap Book");
    let skin_bytes = valid_skin_bytes("cap");
    let map_bytes = valid_map_bytes("Cap Map");

    // Build a profile sitting at EVERY single §1 cap simultaneously.
    let mut items = Vec::new();
    let mut next_id = 1u128;
    for i in 0..MAX_SPELLBOOKS {
        items.push(make_item(
            next_id,
            ItemKind::Spellbook,
            &format!("Book {i}"),
            None,
            now,
            stamp,
            None,
            book_bytes.clone(),
        ));
        next_id += 1;
    }
    for i in 0..MAX_SKINS {
        items.push(make_item(
            next_id,
            ItemKind::Skin,
            &format!("Skin {i}"),
            None,
            now,
            stamp,
            None,
            skin_bytes.clone(),
        ));
        next_id += 1;
    }
    for i in 0..MAX_MAPS {
        items.push(make_item(
            next_id,
            ItemKind::Map,
            &format!("Map {i}"),
            None,
            now,
            stamp,
            None,
            map_bytes.clone(),
        ));
        next_id += 1;
    }
    for i in 0..MAX_TOMBSTONES {
        items.push(make_tombstone(
            next_id,
            ItemKind::Spellbook,
            &format!("Dead {i}"),
            now,
            stamp,
        ));
        next_id += 1;
    }

    let fields: Vec<FieldEntry> = (0..MAX_FIELDS)
        .map(|i| FieldEntry {
            key: 100 + i as u16,
            updated: now,
            bytes: vec![i as u8; 8],
        })
        .collect();
    let stats: Vec<(u16, u64)> = (0..MAX_STATS).map(|i| (100 + i as u16, i as u64)).collect();
    let feats: Vec<(u16, u64)> = (0..MAX_FEATS)
        .map(|i| (100 + i as u16, now - i as u64))
        .collect();

    let full = Profile {
        profile_id: [0x77; 16],
        stamp,
        written_ms: now,
        fields,
        items,
        stats,
        feats,
    };

    let bytes = encode(&full, now).unwrap();
    assert!(bytes.len() <= PROFILE_MAX_BYTES);
    let (decoded, report) = decode(&bytes, &tables, now).unwrap();
    assert_eq!(report.kept, MAX_SPELLBOOKS + MAX_SKINS + MAX_MAPS);
    assert!(report.skipped.is_empty());
    let Decoded::Profile(got) = decoded else {
        panic!("expected Profile");
    };
    assert_eq!(got, full);

    // Every cap + 1 must fail both `encode` (OverCap) and raw `decode` (Malformed).
    let mut over_books = full.clone();
    over_books.items.push(make_item(
        99_001,
        ItemKind::Spellbook,
        "Extra Book",
        None,
        now,
        stamp,
        None,
        book_bytes.clone(),
    ));
    assert_eq!(encode(&over_books, now), Err(EncodeError::OverCap));
    assert!(over_books.is_over_quota(now));
    assert_eq!(
        decode(
            &raw_container(PROFILE_FORMAT, FLAG_PROFILE, &to_postcard(&over_books)),
            &tables,
            now
        ),
        Err(ProfileError::Malformed)
    );

    let mut over_skins = full.clone();
    over_skins.items.push(make_item(
        99_002,
        ItemKind::Skin,
        "Extra Skin",
        None,
        now,
        stamp,
        None,
        skin_bytes,
    ));
    assert_eq!(encode(&over_skins, now), Err(EncodeError::OverCap));

    let mut over_maps = full.clone();
    over_maps.items.push(make_item(
        99_003,
        ItemKind::Map,
        "Extra Map",
        None,
        now,
        stamp,
        None,
        map_bytes,
    ));
    assert_eq!(encode(&over_maps, now), Err(EncodeError::OverCap));

    let mut over_tombs = full.clone();
    over_tombs.items.push(make_tombstone(
        99_004,
        ItemKind::Map,
        "Extra Tomb",
        now,
        stamp,
    ));
    assert_eq!(encode(&over_tombs, now), Err(EncodeError::OverCap));

    let mut over_fields = full.clone();
    over_fields.fields.push(FieldEntry {
        key: 999,
        updated: now,
        bytes: vec![1],
    });
    assert_eq!(encode(&over_fields, now), Err(EncodeError::OverCap));
    assert_eq!(
        decode(
            &raw_container(PROFILE_FORMAT, FLAG_PROFILE, &to_postcard(&over_fields)),
            &tables,
            now
        ),
        Err(ProfileError::Malformed)
    );

    let mut over_stats = full.clone();
    over_stats.stats.push((999, 1));
    assert_eq!(encode(&over_stats, now), Err(EncodeError::OverCap));

    let mut over_feats = full.clone();
    over_feats.feats.push((999, now));
    assert_eq!(encode(&over_feats, now), Err(EncodeError::OverCap));

    // Whole container > 4 MiB rejected before any allocation.
    let over_4mib = vec![0u8; PROFILE_MAX_BYTES + 1];
    assert_eq!(
        decode(&over_4mib, &tables, now),
        Err(ProfileError::TooLarge)
    );
}

#[test]
fn tombstone_180_day_expiry_at_encode_time() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 2 * TOMBSTONE_TTL_MS;

    let profile = Profile {
        profile_id: [3; 16],
        stamp,
        written_ms: now,
        items: vec![
            // Older than 180 days: dropped on encode.
            make_tombstone(
                1,
                ItemKind::Spellbook,
                "Ancient",
                now - TOMBSTONE_TTL_MS - 1,
                stamp,
            ),
            // Exactly 180 days old: kept.
            make_tombstone(
                2,
                ItemKind::Spellbook,
                "Boundary",
                now - TOMBSTONE_TTL_MS,
                stamp,
            ),
            // Live item older than 180 days: NEVER dropped.
            make_item(
                3,
                ItemKind::Spellbook,
                "Old Live",
                None,
                now - TOMBSTONE_TTL_MS - 999_999,
                stamp,
                None,
                valid_spellbook_bytes(&tables, "Old Live"),
            ),
        ],
        ..Profile::default()
    };

    let bytes = encode(&profile, now).unwrap();
    let (Decoded::Profile(got), _) = decode(&bytes, &tables, now).unwrap() else {
        panic!("expected Profile");
    };
    let ids: Vec<[u8; 16]> = got.items.iter().map(|i| i.id).collect();
    assert_eq!(ids, vec![make_id(2), make_id(3)]);
}

// ------------------------------------------------------------------ error & skip reason coverage

#[test]
fn every_profile_error_variant_has_hand_written_case() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    let valid = Profile {
        profile_id: [1; 16],
        stamp,
        written_ms: now,
        ..Profile::default()
    };
    let good_bytes = encode(&valid, now).unwrap();

    // TooLarge: buffer > 4 MiB, and declared body_len > 4 MiB.
    assert_eq!(
        decode(&vec![b'R'; PROFILE_MAX_BYTES + 1], &tables, now),
        Err(ProfileError::TooLarge)
    );
    let mut bad_len = good_bytes.clone();
    bad_len[8..12].copy_from_slice(&(PROFILE_MAX_BYTES as u32).to_le_bytes());
    assert_eq!(decode(&bad_len, &tables, now), Err(ProfileError::TooLarge));

    // NotAProfile: bad magic (both >=4 bytes and <4 bytes).
    assert_eq!(
        decode(b"NOPE0123456789012345", &tables, now),
        Err(ProfileError::NotAProfile)
    );
    assert_eq!(decode(b"XYZ", &tables, now), Err(ProfileError::NotAProfile));

    // Truncated: empty, partial magic, <20 bytes, and shorter than body_len.
    assert_eq!(decode(b"", &tables, now), Err(ProfileError::Truncated));
    assert_eq!(
        decode(&PROFILE_MAGIC[..2], &tables, now),
        Err(ProfileError::Truncated)
    );
    assert_eq!(
        decode(&good_bytes[..19], &tables, now),
        Err(ProfileError::Truncated)
    );
    assert_eq!(
        decode(&good_bytes[..good_bytes.len() - 1], &tables, now),
        Err(ProfileError::Truncated)
    );

    // Checksum: single bit flip in payload.
    let mut bad_cksum = good_bytes.clone();
    bad_cksum[12] ^= 0x01;
    assert_eq!(
        decode(&bad_cksum, &tables, now),
        Err(ProfileError::Checksum)
    );

    // NewerFormat(2): format = 2.
    let newer = raw_container(2, FLAG_PROFILE, &to_postcard(&valid));
    assert_eq!(
        decode(&newer, &tables, now),
        Err(ProfileError::NewerFormat(2))
    );

    // Malformed: format = 0.
    let fmt0 = raw_container(0, FLAG_PROFILE, &to_postcard(&valid));
    assert_eq!(decode(&fmt0, &tables, now), Err(ProfileError::Malformed));

    // Malformed: reserved flag bit set (0x0002).
    let bad_flags = raw_container(PROFILE_FORMAT, 0x0002, &to_postcard(&valid));
    assert_eq!(
        decode(&bad_flags, &tables, now),
        Err(ProfileError::Malformed)
    );

    // Malformed: trailing byte after container.
    let mut extra_tail = good_bytes.clone();
    extra_tail.push(0);
    assert_eq!(
        decode(&extra_tail, &tables, now),
        Err(ProfileError::Malformed)
    );

    // Malformed: trailing postcard byte inside body (with valid container checksum).
    let mut trailing_pc = to_postcard(&valid);
    trailing_pc.push(0x42);
    let with_trailing = raw_container(PROFILE_FORMAT, FLAG_PROFILE, &trailing_pc);
    assert_eq!(
        decode(&with_trailing, &tables, now),
        Err(ProfileError::Malformed)
    );

    // Malformed: unsorted / duplicate stats.
    let unsorted = Profile {
        stats: vec![(2, 10), (1, 5)],
        ..valid.clone()
    };
    assert_eq!(
        decode(
            &raw_container(PROFILE_FORMAT, FLAG_PROFILE, &to_postcard(&unsorted)),
            &tables,
            now
        ),
        Err(ProfileError::Malformed)
    );

    // Malformed: bundle with non-zero profile_id, fields, stats, feats, tombstone, slot, or bad id.
    let bad_bundle_pid = Profile {
        profile_id: [1; 16],
        ..Profile::default()
    };
    assert_eq!(
        decode(
            &raw_container(PROFILE_FORMAT, FLAG_BUNDLE, &to_postcard(&bad_bundle_pid)),
            &tables,
            now
        ),
        Err(ProfileError::Malformed)
    );

    let bad_bundle_stats = Profile {
        stats: vec![(1, 1)],
        ..Profile::default()
    };
    assert_eq!(
        decode(
            &raw_container(PROFILE_FORMAT, FLAG_BUNDLE, &to_postcard(&bad_bundle_stats)),
            &tables,
            now
        ),
        Err(ProfileError::Malformed)
    );

    let bad_bundle_slot = Profile {
        items: vec![make_item(
            0,
            ItemKind::Spellbook,
            "Slotted",
            Some(0),
            now,
            stamp,
            None,
            valid_spellbook_bytes(&tables, "Slotted"),
        )],
        ..Profile::default()
    };
    assert_eq!(
        decode(
            &raw_container(PROFILE_FORMAT, FLAG_BUNDLE, &to_postcard(&bad_bundle_slot)),
            &tables,
            now
        ),
        Err(ProfileError::Malformed)
    );

    let bad_bundle_id = Profile {
        items: vec![make_item(
            5, // must be 0!
            ItemKind::Spellbook,
            "Wrong Id",
            None,
            now,
            stamp,
            None,
            valid_spellbook_bytes(&tables, "Wrong Id"),
        )],
        ..Profile::default()
    };
    assert_eq!(
        decode(
            &raw_container(PROFILE_FORMAT, FLAG_BUNDLE, &to_postcard(&bad_bundle_id)),
            &tables,
            now
        ),
        Err(ProfileError::Malformed)
    );
}

#[test]
fn per_entry_skip_reasons_provenance_clearing_stamp_mismatch_and_clock_clamp() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let stale_stamp = ContentStamp {
        sim_version: stamp.sim_version,
        content_hash: stamp.content_hash ^ 0xFFFF,
    };
    let now = 1_800_000_000_000u64;

    // An invalid spellbook (unknown rune -> breaks `validate_spellbook`, yet structurally valid
    // postcard).
    let mut bad_rules_book = valid_spellbook(&tables, "Broken Book");
    bad_rules_book.spells[0] = SpellRef(vec![sim::ModuleRef {
        module: u8::MAX,
        material: None,
    }]);
    let bad_rules_book_bytes = spellbook_item_bytes(&bad_rules_book);

    // An invalid transparent skin (fails `Skin::validate()`).
    let blank_skin_bytes = Skin::blank().to_canonical().unwrap();

    let raw_profile = Profile {
        profile_id: [9; 16],
        stamp,
        written_ms: now,
        fields: vec![
            // Bad display name (control char) -> InvalidName
            FieldEntry {
                key: FIELD_DISPLAY_NAME,
                updated: now,
                bytes: b"Bad\x07Name".to_vec(),
            },
            // Bad SyncedSettings (master = 200) -> MalformedBytes
            FieldEntry {
                key: FIELD_SYNCED_SETTINGS,
                updated: now,
                bytes: SyncedSettings {
                    master: 200,
                    ..SyncedSettings::default()
                }
                .to_bytes(),
            },
            // Oversized unknown field -> TooLarge
            FieldEntry {
                key: 50,
                updated: now,
                bytes: vec![0u8; MAX_FIELD_BYTES + 1],
            },
            // Valid unknown field with future timestamp (> now + 24h) -> kept & clamped to now
            FieldEntry {
                key: 51,
                updated: now + FUTURE_CLOCK_SKEW_MS + 5_000,
                bytes: vec![7, 8],
            },
        ],
        items: vec![
            // 1: valid item (kept)
            make_item(
                1,
                ItemKind::Spellbook,
                "Good Book",
                Some(0),
                now + FUTURE_CLOCK_SKEW_MS + 99, // future clock -> clamped to now
                stamp,
                None,
                valid_spellbook_bytes(&tables, "Good Book"),
            ),
            // 2: bad item name (control char) -> skipped InvalidName
            make_item(
                2,
                ItemKind::Spellbook,
                "Bad\nName",
                None,
                now,
                stamp,
                None,
                valid_spellbook_bytes(&tables, "Good Book"),
            ),
            // 3: oversized spellbook bytes -> skipped TooLarge
            make_item(
                3,
                ItemKind::Spellbook,
                "Huge Book",
                None,
                now,
                stamp,
                None,
                vec![0u8; MAX_SPELLBOOK_BYTES + 1],
            ),
            // 4: invalid tombstone (non-empty bytes) -> skipped InvalidTombstone
            Item {
                id: make_id(4),
                kind: ItemKind::Skin,
                slot: None,
                name: "Bad Tomb".into(),
                updated: now,
                deleted: true,
                stamp,
                provenance: None,
                bytes: vec![1, 2, 3],
            },
            // 5: malformed spellbook bytes -> skipped MalformedBytes
            make_item(
                5,
                ItemKind::Spellbook,
                "Corrupt Book",
                None,
                now,
                stamp,
                None,
                vec![99, 1, 2, 3],
            ),
            // 6: invalid rules with MATCHING stamp -> skipped InvalidContent
            make_item(
                6,
                ItemKind::Spellbook,
                "Same Stamp Bad",
                None,
                now,
                stamp,
                None,
                bad_rules_book_bytes.clone(),
            ),
            // 7: invalid rules with STALE stamp -> KEPT & flagged needs_attention (§2.5)
            make_item(
                7,
                ItemKind::Spellbook,
                "Stale Stamp Bad",
                None,
                now,
                stale_stamp,
                None,
                bad_rules_book_bytes.clone(),
            ),
            // 8: valid item with invalid provenance -> KEPT with provenance cleared (§2.2)
            make_item(
                8,
                ItemKind::Skin,
                "Bad Credit Skin",
                None,
                now,
                stamp,
                Some(Provenance::Player {
                    name: "evil\x00name".into(),
                }),
                valid_skin_bytes("still valid"),
            ),
            // 9: transparent skin with matching stamp -> skipped InvalidContent
            make_item(
                9,
                ItemKind::Skin,
                "Ghost Skin",
                None,
                now,
                stamp,
                None,
                blank_skin_bytes,
            ),
        ],
        stats: Vec::new(),
        feats: Vec::new(),
    };

    let bytes = raw_container(PROFILE_FORMAT, FLAG_PROFILE, &to_postcard(&raw_profile));
    let (Decoded::Profile(got), report) = decode(&bytes, &tables, now).unwrap() else {
        panic!("expected Profile");
    };

    // Kept: items 1, 7 (needs_attention), 8 (cleared provenance).
    assert_eq!(report.kept, 3);
    let kept_ids: Vec<[u8; 16]> = got.items.iter().map(|i| i.id).collect();
    assert_eq!(kept_ids, vec![make_id(1), make_id(7), make_id(8)]);
    assert_eq!(report.needs_attention, vec![make_id(7)]);
    assert_eq!(report.cleared_provenance, vec![make_id(8)]);
    assert_eq!(got.items[2].provenance, None);

    // Future timestamps clamped to `now`.
    assert_eq!(got.items[0].updated, now);
    assert_eq!(got.fields.len(), 1);
    assert_eq!(got.fields[0].key, 51);
    assert_eq!(got.fields[0].updated, now);

    // Every SkipReason from decode is represented.
    let reasons: BTreeSet<SkipReason> = report.skipped.iter().map(|s| s.reason).collect();
    assert!(reasons.contains(&SkipReason::TooLarge));
    assert!(reasons.contains(&SkipReason::InvalidName));
    assert!(reasons.contains(&SkipReason::InvalidTombstone));
    assert!(reasons.contains(&SkipReason::MalformedBytes));
    assert!(reasons.contains(&SkipReason::InvalidContent));

    // In a BUNDLE, stale-stamp invalid items MUST be dropped, NEVER kept (§10.1).
    let raw_bundle = Profile {
        profile_id: [0; 16],
        stamp,
        written_ms: now,
        items: vec![make_item(
            0,
            ItemKind::Spellbook,
            "Stranger Broken",
            None,
            now,
            stale_stamp,
            None,
            bad_rules_book_bytes,
        )],
        ..Profile::default()
    };
    let bundle_bytes = raw_container(PROFILE_FORMAT, FLAG_BUNDLE, &to_postcard(&raw_bundle));
    let (Decoded::Bundle(b_items), b_report) = decode(&bundle_bytes, &tables, now).unwrap() else {
        panic!("expected Bundle");
    };
    assert!(b_items.is_empty());
    assert!(b_report.needs_attention.is_empty());
    assert_eq!(b_report.skipped.len(), 1);
    assert_eq!(b_report.skipped[0].reason, SkipReason::InvalidContent);
}

// ------------------------------------------------------------------------------- merge tests (§4)

#[test]
fn merge_table_all_rows_stats_feats_slots_and_dedup() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 2_000_000_000_000u64;

    let b1 = valid_spellbook_bytes(&tables, "Book 1");
    let b2 = valid_spellbook_bytes(&tables, "Book 2");
    let b3 = valid_spellbook_bytes(&tables, "Book 3");
    let b4 = valid_spellbook_bytes(&tables, "Book 4");
    let s1 = valid_skin_bytes("one");
    let s2 = valid_skin_bytes("two");

    // Common base state.
    let base_profile = Profile {
        profile_id: [1; 16],
        stamp,
        written_ms: now - 10_000,
        fields: vec![
            FieldEntry {
                key: FIELD_DISPLAY_NAME,
                updated: now - 10_000,
                bytes: b"BaseName".to_vec(),
            },
            FieldEntry {
                key: FIELD_ACTIVE_TITLE,
                updated: now - 10_000,
                bytes: 1u16.to_le_bytes().to_vec(),
            },
        ],
        items: vec![
            // id 3: same content on both
            make_item(
                3,
                ItemKind::Spellbook,
                "Same",
                Some(0),
                now - 10_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 4: local edits, remote unchanged -> local wins
            make_item(
                4,
                ItemKind::Spellbook,
                "LocalEdit",
                None,
                now - 10_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 5: local unchanged, remote deletes -> remote tombstone wins
            make_item(
                5,
                ItemKind::Spellbook,
                "RemoteDel",
                None,
                now - 10_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 6: local deletes, remote edits -> edit wins, no copy
            make_item(
                6,
                ItemKind::Spellbook,
                "DelVsEdit",
                None,
                now - 10_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 7: both edit -> conflict copy!
            make_item(
                7,
                ItemKind::Skin,
                "12345678901234567890123456789012", // max 32 chars!
                Some(0),
                now - 10_000,
                stamp,
                Some(Provenance::Player { name: "Nyx".into() }),
                s1.clone(),
            ),
        ],
        stats: vec![
            (STAT_MATCHES_PLAYED, 10),
            (STAT_BIGGEST_TURN_DMG, 50),
            (900, 12), // unknown stat -> max
        ],
        feats: vec![(FEAT_FIRST_BLOOD, now - 10_000)],
    };
    let base = Base::from_profile(&base_profile);

    let local = Profile {
        profile_id: [1; 16],
        stamp,
        written_ms: now - 5_000,
        fields: vec![
            FieldEntry {
                key: FIELD_DISPLAY_NAME,
                updated: now - 4_000,
                bytes: b"LocalName".to_vec(),
            },
            FieldEntry {
                key: FIELD_ACTIVE_TITLE,
                updated: now - 10_000,
                bytes: 1u16.to_le_bytes().to_vec(),
            },
        ],
        items: vec![
            // id 1: local only
            make_item(
                1,
                ItemKind::Spellbook,
                "LocalOnly",
                Some(1),
                now - 5_000,
                stamp,
                None,
                b2.clone(),
            ),
            // id 3: same content, earlier updated
            make_item(
                3,
                ItemKind::Spellbook,
                "Same",
                Some(0),
                now - 9_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 4: local edited
            make_item(
                4,
                ItemKind::Spellbook,
                "LocalEdited",
                None,
                now - 3_000,
                stamp,
                None,
                b3.clone(),
            ),
            // id 5: unchanged since base
            make_item(
                5,
                ItemKind::Spellbook,
                "RemoteDel",
                None,
                now - 10_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 6: local deleted
            make_tombstone(6, ItemKind::Spellbook, "DelVsEdit", now - 2_000, stamp),
            // id 7: local edited (earlier updated than remote -> becomes conflict copy!)
            make_item(
                7,
                ItemKind::Skin,
                "12345678901234567890123456789012",
                Some(0),
                now - 4_000,
                stamp,
                Some(Provenance::Player { name: "Nyx".into() }),
                valid_skin_bytes("local edit"),
            ),
            // id 10: duplicate of id 20 on remote (smaller id 10 must survive)
            make_item(
                10,
                ItemKind::Spellbook,
                "DupBook",
                None,
                now - 6_000,
                stamp,
                None,
                b4.clone(),
            ),
        ],
        stats: vec![
            (STAT_MATCHES_PLAYED, 14), // +4 since base
            (STAT_BIGGEST_TURN_DMG, 75),
            (900, 15),
        ],
        feats: vec![
            (FEAT_FIRST_BLOOD, now - 10_000),
            (FEAT_LAST_SPARK, now - 5_000),
        ],
    };

    let remote = Profile {
        profile_id: [1; 16],
        stamp,
        written_ms: now - 1_000,
        fields: vec![
            // Both changed display name -> remote later updated wins, recorded in field_conflicts.
            FieldEntry {
                key: FIELD_DISPLAY_NAME,
                updated: now - 1_000,
                bytes: b"RemoteName".to_vec(),
            },
            // Only remote changed title -> remote wins cleanly (no conflict).
            FieldEntry {
                key: FIELD_ACTIVE_TITLE,
                updated: now - 2_000,
                bytes: 2u16.to_le_bytes().to_vec(),
            },
        ],
        items: vec![
            // id 2: remote only, collides with id 1 on slot Some(1) with LATER updated -> keeps slot 1!
            make_item(
                2,
                ItemKind::Spellbook,
                "RemoteOnly",
                Some(1),
                now - 1_000,
                stamp,
                None,
                b3.clone(),
            ),
            // id 3: same content, later updated
            make_item(
                3,
                ItemKind::Spellbook,
                "Same",
                Some(0),
                now - 2_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 4: unchanged since base
            make_item(
                4,
                ItemKind::Spellbook,
                "LocalEdit",
                None,
                now - 10_000,
                stamp,
                None,
                b1.clone(),
            ),
            // id 5: remote deleted
            make_tombstone(5, ItemKind::Spellbook, "RemoteDel", now - 3_000, stamp),
            // id 6: remote edited
            make_item(
                6,
                ItemKind::Spellbook,
                "RemoteSurvived",
                None,
                now - 1_500,
                stamp,
                None,
                b2.clone(),
            ),
            // id 7: remote edited later -> keeps id 7 & slot 0
            make_item(
                7,
                ItemKind::Skin,
                "RemoteSkin",
                Some(0),
                now - 1_000,
                stamp,
                Some(Provenance::Player { name: "Nyx".into() }),
                s2.clone(),
            ),
            // id 20: identical content to id 10 on local -> collapsed to tombstone!
            make_item(
                20,
                ItemKind::Spellbook,
                "DupBook",
                Some(2),
                now - 1_000,
                stamp,
                None,
                b4.clone(),
            ),
        ],
        stats: vec![
            (STAT_MATCHES_PLAYED, 13), // +3 since base -> merged = 10 + 4 + 3 = 17!
            (STAT_BIGGEST_TURN_DMG, 62),
            (900, 19),
        ],
        feats: vec![
            (FEAT_FIRST_BLOOD, now - 12_000), // earlier wins!
            (FEAT_TIDE_SURVIVOR, now - 1_000),
        ],
    };

    let mut next_copy_id = 500u128;
    let mut gen_id = || {
        let id = make_id(next_copy_id);
        next_copy_id += 1;
        id
    };

    let (merged, report) = merge(&local, &remote, Some(&base), now, &mut gen_id);

    // Check items.
    let by_id = |id: u128| merged.items.iter().find(|i| i.id == make_id(id)).unwrap();
    assert_eq!(by_id(1).slot, None); // lost slot 1 to id 2
    assert_eq!(by_id(2).slot, Some(1)); // kept slot 1
    assert_eq!(by_id(3).updated, now - 2_000); // later updated
    assert_eq!(by_id(4).name, "LocalEdited"); // local edit won
    assert!(by_id(5).deleted); // remote deletion propagated
    assert!(!by_id(6).deleted); // remote edit beat local delete
    assert_eq!(by_id(6).name, "RemoteSurvived");
    assert_eq!(by_id(7).name, "RemoteSkin"); // later updated kept id 7 & slot 0
    assert_eq!(by_id(7).slot, Some(0));

    // Conflict copy preserved with valid <= 32 char name and original provenance.
    assert_eq!(report.copies.len(), 1);
    let copy_item = by_id(500);
    assert_eq!(copy_item.slot, None);
    assert!(copy_item.name.ends_with(" (copy)"));
    assert!(valid_item_name(&copy_item.name));
    assert_eq!(
        copy_item.provenance,
        Some(Provenance::Player { name: "Nyx".into() })
    );

    // Duplicate collapse: id 10 survived, id 20 became tombstone with empty bytes & None provenance.
    assert!(!by_id(10).deleted);
    assert_eq!(by_id(10).slot, Some(2));
    assert!(by_id(20).deleted);
    assert!(by_id(20).bytes.is_empty());
    assert_eq!(by_id(20).provenance, None);

    // Fields & conflicts.
    assert_eq!(merged.display_name(), Some("RemoteName"));
    assert_eq!(merged.active_title(), Some(2));
    assert_eq!(report.field_conflicts.len(), 1);
    assert_eq!(report.field_conflicts[0].key, FIELD_DISPLAY_NAME);

    // Stats arithmetic (§4).
    assert_eq!(merged.stat(STAT_MATCHES_PLAYED), 17); // 10 + 4 + 3
    assert_eq!(merged.stat(STAT_BIGGEST_TURN_DMG), 75);
    assert_eq!(merged.stat(900), 19);

    // Feats union with earliest timestamp.
    assert_eq!(merged.feat_earned_ms(FEAT_FIRST_BLOOD), Some(now - 12_000));
    assert_eq!(merged.feat_earned_ms(FEAT_LAST_SPARK), Some(now - 5_000));
    assert_eq!(merged.feat_earned_ms(FEAT_TIDE_SURVIVOR), Some(now - 1_000));

    // Merged profile encodes and decodes cleanly!
    let encoded = encode(&merged, now).unwrap();
    let (Decoded::Profile(rt), _) = decode(&encoded, &tables, now).unwrap() else {
        panic!("expected Profile");
    };
    assert_eq!(rt, merged);

    // Idempotence: merging `merged` with `remote` using `Base::from_profile(&remote)` changes
    // nothing!
    let remote_base = Base::from_profile(&remote);
    let (again, again_report) = merge(&merged, &remote, Some(&remote_base), now, &mut gen_id);
    assert!(again_report.copies.is_empty());
    assert!(again_report.field_conflicts.is_empty());
    assert_eq!(again, merged);
}

#[test]
fn file_import_keeps_local_fields_and_skips_incoming_over_cap() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 2_000_000_000_000u64;

    let mut local = Profile {
        profile_id: [1; 16],
        stamp,
        written_ms: now - 10_000,
        fields: vec![FieldEntry {
            key: FIELD_DISPLAY_NAME,
            updated: now - 10_000,
            bytes: b"MyLocalName".to_vec(),
        }],
        items: (0..MAX_SKINS)
            .map(|i| {
                make_item(
                    1 + i as u128,
                    ItemKind::Skin,
                    &format!("Local Skin {i}"),
                    None,
                    now - 1_000,
                    stamp,
                    None,
                    valid_skin_bytes(&format!("L{i}")),
                )
            })
            .collect(),
        ..Profile::default()
    };
    local.items.sort_by_key(|i| i.id);

    let incoming = Profile {
        profile_id: [2; 16],
        stamp,
        written_ms: now,
        fields: vec![
            // Newer display name MUST NOT overwrite local in FileImport mode!
            FieldEntry {
                key: FIELD_DISPLAY_NAME,
                updated: now,
                bytes: b"FriendName".to_vec(),
            },
            // Unset field IS filled from incoming.
            FieldEntry {
                key: FIELD_ACTIVE_TITLE,
                updated: now,
                bytes: FEAT_LAST_SPARK.to_le_bytes().to_vec(),
            },
        ],
        items: vec![
            // Skin over cap -> skipped!
            make_item(
                999,
                ItemKind::Skin,
                "Extra Friend Skin",
                None,
                now,
                stamp,
                None,
                valid_skin_bytes("friend"),
            ),
            // Spellbook under cap -> kept!
            make_item(
                1000,
                ItemKind::Spellbook,
                "Friend Book",
                None,
                now,
                stamp,
                None,
                valid_spellbook_bytes(&tables, "Friend Book"),
            ),
        ],
        ..Profile::default()
    };

    let mut id_gen = 5000u128;
    let (merged, report) = merge_with_mode(
        &local,
        &incoming,
        None,
        MergeMode::FileImport,
        now,
        &mut || {
            id_gen += 1;
            make_id(id_gen)
        },
    );

    assert_eq!(merged.display_name(), Some("MyLocalName"));
    assert_eq!(merged.active_title(), Some(FEAT_LAST_SPARK));
    assert_eq!(merged.item_counts().skins, MAX_SKINS);
    assert_eq!(merged.item_counts().spellbooks, 1);
    assert_eq!(report.skipped_over_cap.len(), 1);
    assert_eq!(report.skipped_over_cap[0].name, "Extra Friend Skin");
    assert_eq!(report.skipped_over_cap[0].reason, SkipReason::OverCap);
}

#[test]
fn import_bundle_leaves_stats_feats_settings_untouched_and_dedups() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 2_000_000_000_000u64;

    let book_a = valid_spellbook_bytes(&tables, "Book A");
    let book_b = valid_spellbook_bytes(&tables, "Book B");

    let local = Profile {
        profile_id: [0x42; 16],
        stamp,
        written_ms: now - 5_000,
        fields: vec![
            FieldEntry {
                key: FIELD_DISPLAY_NAME,
                updated: now - 5_000,
                bytes: b"KeepMe".to_vec(),
            },
            FieldEntry {
                key: FIELD_SYNCED_SETTINGS,
                updated: now - 5_000,
                bytes: SyncedSettings::default().to_bytes(),
            },
        ],
        items: vec![make_item(
            1,
            ItemKind::Spellbook,
            "Book A",
            Some(0),
            now - 5_000,
            stamp,
            None,
            book_a.clone(),
        )],
        stats: vec![(STAT_MATCHES_PLAYED, 42)],
        feats: vec![(FEAT_FIRST_BLOOD, now - 10_000)],
    };

    let bundle_items = vec![
        // Identical to local -> skipped as Duplicate.
        make_item(
            0,
            ItemKind::Spellbook,
            "Book A",
            None,
            100,
            stamp,
            None,
            book_a,
        ),
        // New item with provenance -> imported with fresh id, slot None, updated = now.
        make_item(
            1,
            ItemKind::Spellbook,
            "Book B",
            None,
            100,
            stamp,
            Some(Provenance::Gallery {
                id: [0xAA; 32],
                author: "Runesmith".into(),
            }),
            book_b.clone(),
        ),
    ];

    let mut next_id = 777u128;
    let (updated, report) = import_bundle(&local, &bundle_items, now, &mut || {
        let id = make_id(next_id);
        next_id += 1;
        id
    });

    // Fields, stats, feats, profile_id completely untouched!
    assert_eq!(updated.profile_id, local.profile_id);
    assert_eq!(updated.fields, local.fields);
    assert_eq!(updated.stats, local.stats);
    assert_eq!(updated.feats, local.feats);

    assert_eq!(report.kept, 1);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::Duplicate);

    assert_eq!(updated.items.len(), 2);
    let imported = updated.items.iter().find(|i| i.id == make_id(777)).unwrap();
    assert_eq!(imported.name, "Book B");
    assert_eq!(imported.slot, None);
    assert_eq!(imported.updated, now);
    assert_eq!(imported.bytes, book_b);
    assert_eq!(
        imported.provenance,
        Some(Provenance::Gallery {
            id: [0xAA; 32],
            author: "Runesmith".into(),
        })
    );
}

#[test]
fn merge_commutativity_and_no_live_bytes_lost_property() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 2_000_000_000_000u64;

    let payloads: Vec<Vec<u8>> = (0..8)
        .map(|i| valid_spellbook_bytes(&tables, &format!("Book {i}")))
        .collect();

    let mut rng = XorShift64(0x9E37_79B9_7F4A_7C15);

    for case in 0..200 {
        let make_random_profile = |rng: &mut XorShift64, pid: u8| -> Profile {
            let mut items = Vec::new();
            for id_num in 1u128..=8 {
                let roll = rng.next_usize(4);
                if roll == 0 {
                    continue; // absent
                }
                let updated = now - (rng.next_u64() % 10_000);
                if roll == 1 {
                    items.push(make_tombstone(
                        id_num,
                        ItemKind::Spellbook,
                        &format!("T{id_num}"),
                        updated,
                        stamp,
                    ));
                } else {
                    let p_idx = rng.next_usize(payloads.len());
                    let slot = match rng.next_usize(4) {
                        0 => Some(0),
                        1 => Some(1),
                        _ => None,
                    };
                    let prov = match rng.next_usize(3) {
                        0 => None,
                        1 => Some(Provenance::Player {
                            name: format!("P{}", rng.next_usize(3)),
                        }),
                        _ => Some(Provenance::Gallery {
                            id: [rng.next_usize(3) as u8; 32],
                            author: format!("A{}", rng.next_usize(3)),
                        }),
                    };
                    items.push(make_item(
                        id_num,
                        ItemKind::Spellbook,
                        &format!("Name{}", rng.next_usize(4)),
                        slot,
                        updated,
                        stamp,
                        prov,
                        payloads[p_idx].clone(),
                    ));
                }
            }
            let stats = vec![
                (STAT_MATCHES_PLAYED, rng.next_u64() % 50),
                (STAT_BIGGEST_TURN_DMG, rng.next_u64() % 100),
            ];
            let mut feats = Vec::new();
            for f in 1u16..=5 {
                if rng.next_usize(2) == 1 {
                    feats.push((f, now - (rng.next_u64() % 50_000)));
                }
            }
            Profile {
                profile_id: [pid; 16],
                stamp,
                written_ms: now - (rng.next_u64() % 500),
                fields: vec![FieldEntry {
                    key: FIELD_DISPLAY_NAME,
                    updated: now - (rng.next_u64() % 5_000),
                    bytes: format!("User{}", rng.next_usize(4)).into_bytes(),
                }],
                items,
                stats,
                feats,
            }
        };

        let a = make_random_profile(&mut rng, 1);
        let b = make_random_profile(&mut rng, 2);

        let mut id_ab = 10_000u128;
        let (mab, _) = merge(&a, &b, None, now, &mut || {
            id_ab += 1;
            make_id(id_ab)
        });
        let mut id_ba = 20_000u128;
        let (mba, _) = merge(&b, &a, None, now, &mut || {
            id_ba += 1;
            make_id(id_ba)
        });

        // Commutativity up to conflict-copy ids: multiset of live (kind, name, provenance, bytes,
        // slot) plus fields, stats, feats must be identical!
        let live_sig = |p: &Profile| {
            let mut v: Vec<_> = p
                .items
                .iter()
                .filter(|i| !i.deleted)
                .map(|i| {
                    (
                        i.kind,
                        i.name.clone(),
                        i.provenance.clone(),
                        i.bytes.clone(),
                        i.slot,
                    )
                })
                .collect();
            v.sort();
            v
        };
        assert_eq!(
            live_sig(&mab),
            live_sig(&mba),
            "commutativity failed on case {case}"
        );
        assert_eq!(
            mab.fields, mba.fields,
            "field commutativity failed on case {case}"
        );
        assert_eq!(
            mab.stats, mba.stats,
            "stat commutativity failed on case {case}"
        );
        assert_eq!(
            mab.feats, mba.feats,
            "feat commutativity failed on case {case}"
        );

        // Property: NO live item's bytes present in `a` or `b` are absent from `mab`!
        let merged_bytes: BTreeSet<&[u8]> = mab
            .items
            .iter()
            .filter(|i| !i.deleted)
            .map(|i| i.bytes.as_slice())
            .collect();
        for src in [&a, &b] {
            for item in &src.items {
                if !item.deleted {
                    assert!(
                        merged_bytes.contains(item.bytes.as_slice()),
                        "lost live item bytes on case {case}"
                    );
                }
            }
        }

        // Idempotence: `merge(mab, mab, None)` changes nothing.
        let (idem, idem_rep) = merge(&mab, &mab, None, now, &mut || {
            id_ab += 1;
            make_id(id_ab)
        });
        assert!(idem_rep.copies.is_empty());
        assert!(idem_rep.field_conflicts.is_empty());
        assert_eq!(idem, mab);
    }
}

// ------------------------------------------------------------ deterministic mutation fuzz (§3)

#[test]
fn deterministic_mutation_fuzz_50000_iterations() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    // Build a rich corpus of valid `.artificers` profiles and bundles.
    let empty_prof = encode(
        &Profile {
            profile_id: [0x01; 16],
            stamp,
            written_ms: now,
            ..Profile::default()
        },
        now,
    )
    .unwrap();

    let rich_prof = encode(
        &Profile {
            profile_id: [0x02; 16],
            stamp,
            written_ms: now,
            fields: vec![
                FieldEntry {
                    key: FIELD_DISPLAY_NAME,
                    updated: now,
                    bytes: b"FuzzArtificer".to_vec(),
                },
                FieldEntry {
                    key: FIELD_SYNCED_SETTINGS,
                    updated: now,
                    bytes: SyncedSettings::default().to_bytes(),
                },
                FieldEntry {
                    key: FIELD_ACTIVE_TITLE,
                    updated: now,
                    bytes: 3u16.to_le_bytes().to_vec(),
                },
            ],
            items: vec![
                make_item(
                    1,
                    ItemKind::Spellbook,
                    "Fuzz Book",
                    Some(0),
                    now,
                    stamp,
                    Some(Provenance::Player {
                        name: "Peer".into(),
                    }),
                    valid_spellbook_bytes(&tables, "Fuzz Book"),
                ),
                make_item(
                    2,
                    ItemKind::Skin,
                    "Fuzz Skin",
                    None,
                    now,
                    stamp,
                    Some(Provenance::Gallery {
                        id: [0x33; 32],
                        author: "Maker".into(),
                    }),
                    valid_skin_bytes("fuzz"),
                ),
                make_item(
                    3,
                    ItemKind::Map,
                    "Fuzz Map",
                    Some(0),
                    now,
                    stamp,
                    None,
                    valid_map_bytes("Fuzz Map"),
                ),
                make_tombstone(4, ItemKind::Spellbook, "Deleted", now - 1_000, stamp),
            ],
            stats: vec![(STAT_MATCHES_PLAYED, 5), (STAT_BIGGEST_TURN_DMG, 60)],
            feats: vec![(FEAT_FIRST_BLOOD, now - 10_000)],
        },
        now,
    )
    .unwrap();

    let bundle_bytes = encode_bundle(
        &[make_item(
            0,
            ItemKind::Spellbook,
            "Shared Book",
            None,
            now,
            stamp,
            Some(Provenance::Player {
                name: "Sender".into(),
            }),
            valid_spellbook_bytes(&tables, "Shared Book"),
        )],
        stamp,
        now,
    )
    .unwrap();

    let corpus = [&empty_prof, &rich_prof, &bundle_bytes];

    // 1. Exhaustive truncation at EVERY byte offset of the small valid files.
    for sample in [&empty_prof, &bundle_bytes] {
        for cut in 0..sample.len() {
            assert_eq!(
                decode(&sample[..cut], &tables, now),
                Err(ProfileError::Truncated),
                "truncation at offset {cut}/{} should fail with Truncated",
                sample.len()
            );
        }
    }

    // 2. 50,000 deterministic seeded mutations (profiles-spec §3).
    const ITERATIONS: usize = 50_000;
    let mut rng = XorShift64(0xCAFE_BABE_1234_5678);
    let mut accepted = 0usize;

    for iter in 0..ITERATIONS {
        let base = corpus[rng.next_usize(corpus.len())];
        let mut buf = base.clone();

        match rng.next_usize(9) {
            // Single or multi-bit flip (half re-signed to reach deep into postcard & validators).
            0 | 1 => {
                let flips = 1 + rng.next_usize(4);
                for _ in 0..flips {
                    let pos = rng.next_usize(buf.len());
                    buf[pos] ^= 1u8 << rng.next_usize(8);
                }
                if iter % 2 == 0 {
                    resign_container(&mut buf);
                }
            }
            // Overwrite header fields (`format`, `flags`, `body_len`) with boundary values.
            2 => {
                let boundary_u16 = [0u16, 1, 2, 3, u16::MAX];
                let boundary_u32 = [
                    0u32,
                    1,
                    (buf.len().saturating_sub(PROFILE_OVERHEAD_LEN)) as u32,
                    PROFILE_MAX_BYTES as u32,
                    u32::MAX,
                ];
                match rng.next_usize(3) {
                    0 => {
                        let v = boundary_u16[rng.next_usize(boundary_u16.len())];
                        buf[4..6].copy_from_slice(&v.to_le_bytes());
                    }
                    1 => {
                        let v = boundary_u16[rng.next_usize(boundary_u16.len())];
                        buf[6..8].copy_from_slice(&v.to_le_bytes());
                    }
                    _ => {
                        let v = boundary_u32[rng.next_usize(boundary_u32.len())];
                        buf[8..12].copy_from_slice(&v.to_le_bytes());
                    }
                }
                if iter % 2 == 0 {
                    resign_container(&mut buf);
                }
            }
            // Random truncation.
            3 => {
                let cut = rng.next_usize(buf.len());
                buf.truncate(cut);
            }
            // Random tail bytes appended (both raw and with adjusted body_len + checksum).
            4 => {
                let extra = 1 + rng.next_usize(32);
                if iter % 2 == 0 {
                    // Insert before checksum and update body_len + checksum.
                    let payload_end = buf.len() - PROFILE_CHECKSUM_LEN;
                    let mut payload = buf[PROFILE_HEADER_LEN..payload_end].to_vec();
                    for _ in 0..extra {
                        payload.push(rng.next_u64() as u8);
                    }
                    let flags = u16::from_le_bytes([buf[6], buf[7]]);
                    buf = raw_container(PROFILE_FORMAT, flags, &payload);
                } else {
                    for _ in 0..extra {
                        buf.push(rng.next_u64() as u8);
                    }
                }
            }
            // Patch a postcard byte inside the body to hostile count/varint boundaries (`0`, `1`,
            // `cap`, `cap+1`, `0xFF`) and re-sign!
            5 => {
                let payload_end = buf.len() - PROFILE_CHECKSUM_LEN;
                if payload_end > PROFILE_HEADER_LEN {
                    let pos = PROFILE_HEADER_LEN + rng.next_usize(payload_end - PROFILE_HEADER_LEN);
                    let hostile = [0x00u8, 0x01, 0x20, 0x21, 0x40, 0x41, 0x7F, 0x80, 0xFF];
                    buf[pos] = hostile[rng.next_usize(hostile.len())];
                    resign_container(&mut buf);
                }
            }
            // Duplicate or reorder slice inside payload and re-sign.
            6 => {
                let payload_end = buf.len() - PROFILE_CHECKSUM_LEN;
                let mut payload = buf[PROFILE_HEADER_LEN..payload_end].to_vec();
                if payload.len() >= 8 {
                    let a = rng.next_usize(payload.len() - 4);
                    let b = rng.next_usize(payload.len() - 4);
                    let chunk = payload[a..a + 4].to_vec();
                    if iter % 2 == 0 {
                        payload.splice(b..b, chunk);
                    } else {
                        for k in 0..4 {
                            payload.swap(a + k, b + k);
                        }
                    }
                    let flags = u16::from_le_bytes([buf[6], buf[7]]);
                    buf = raw_container(PROFILE_FORMAT, flags, &payload);
                }
            }
            // Pure random garbage (0..128 bytes), half prefixed with `ARPF` + valid header/cksum.
            7 => {
                let len = rng.next_usize(128);
                let mut payload = vec![0u8; len];
                for byte in &mut payload {
                    *byte = rng.next_u64() as u8;
                }
                if iter % 2 == 0 {
                    let flags = (rng.next_usize(2)) as u16;
                    buf = raw_container(PROFILE_FORMAT, flags, &payload);
                } else {
                    buf = payload;
                }
            }
            // Inline share fragment mutation (random ASCII + mutated valid inline share).
            _ => {
                let mut frag = encode_inline_share(&bundle_bytes).unwrap().into_bytes();
                let ops = 1 + rng.next_usize(5);
                for _ in 0..ops {
                    if !frag.is_empty() {
                        let p = rng.next_usize(frag.len());
                        frag[p] =
                            b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_!="
                                [rng.next_usize(66)];
                    }
                }
                let s = String::from_utf8_lossy(&frag);
                let _ = decode_inline_share(&s, &tables, now);
                continue;
            }
        }

        // Must NEVER panic; if accepted, re-encoding and decoding again must reproduce the exact
        // same value (§3 round-trip stability invariant)!
        if let Ok((decoded, _report)) = decode(&buf, &tables, now) {
            accepted += 1;
            match decoded {
                Decoded::Profile(p) => {
                    // `encode` drops tombstones older than 180 days relative to `now` (§4).
                    let mut expected = p.clone();
                    expected.items.retain(|i| {
                        !(i.deleted && now.saturating_sub(i.updated) > TOMBSTONE_TTL_MS)
                    });
                    let reencoded = encode(&p, now).expect("accepted profile must re-encode");
                    let (redecoded, _) =
                        decode(&reencoded, &tables, now).expect("re-encoded profile must decode");
                    assert_eq!(
                        redecoded,
                        Decoded::Profile(expected.clone()),
                        "round-trip stability failed on fuzz iter {iter}"
                    );
                    assert_eq!(
                        encode(&expected, now).unwrap(),
                        reencoded,
                        "re-encoded bytes must be canonical on fuzz iter {iter}"
                    );
                }
                Decoded::Bundle(items) => {
                    let reencoded =
                        encode_bundle(&items, stamp, now).expect("accepted bundle must re-encode");
                    let (redecoded, _) =
                        decode(&reencoded, &tables, now).expect("re-encoded bundle must decode");
                    // Bundle item ids re-index 0..N if any invalid items were skipped during the
                    // first decode, so normalize expected ids before comparing.
                    let normalized: Vec<Item> = items
                        .into_iter()
                        .enumerate()
                        .map(|(idx, mut it)| {
                            it.id = (idx as u128).to_be_bytes();
                            it
                        })
                        .collect();
                    assert_eq!(
                        redecoded,
                        Decoded::Bundle(normalized),
                        "bundle round-trip stability failed on fuzz iter {iter}"
                    );
                }
            }
        }
    }

    // Sanity: at least some re-signed mutations (e.g. timestamp/stat tweaks) should have been
    // accepted and passed the round-trip stability check!
    assert!(
        accepted > 0,
        "expected some re-signed mutations to reach round-trip stability check"
    );
}

#[test]
fn builtin_starter_spellbooks_round_trip_in_profile() {
    let set = load(&builtin::files()).unwrap();
    let tables = compile(&set).unwrap();
    let books = spellbooks(&set, &tables).unwrap();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    let items: Vec<Item> = books
        .iter()
        .enumerate()
        .map(|(i, b)| {
            make_item(
                (i + 1) as u128,
                ItemKind::Spellbook,
                &b.name,
                Some(i as u8),
                now,
                stamp,
                None,
                spellbook_item_bytes(b),
            )
        })
        .collect();

    let bundle = encode_bundle(&items, stamp, now).unwrap();
    let (Decoded::Bundle(got), rep) = decode(&bundle, &tables, now).unwrap() else {
        panic!("expected Bundle");
    };
    assert_eq!(got.len(), books.len());
    assert_eq!(rep.kept, books.len());
    assert!(rep.skipped.is_empty());
}

// ----------------------------------------------------- spellbook Format 3 items (§1, items §2)

/// Valid non-default looks: two painted slots (one using a custom colour) and a swapped template.
fn painted_looks() -> ItemLooks {
    let mut looks = ItemLooks::default_templates();
    looks.custom[0] = [200, 40, 10];
    looks.items[0].pixels = Some(vec![1u8; 256]);
    let mut custom_paint = vec![0u8; 256];
    custom_paint[..32].fill(25);
    looks.items[1].pixels = Some(custom_paint);
    looks.items[6].kind = 7;
    assert!(validate_item_looks(&looks).is_ok());
    assert!(!looks.is_default());
    looks
}

/// Raw `[3] ++ postcard(SpellbookDoc)` bytes, bypassing the encoder's looks validation and its
/// lowest-format rule, as a forged or newer-build file could carry.
fn raw_format3(doc: &SpellbookDoc) -> Vec<u8> {
    let mut out = vec![SPELLBOOK_FORMAT_ITEMS];
    out.extend_from_slice(&to_postcard(&(
        crate::share::unnamed(&doc.book),
        &doc.looks,
    )));
    out
}

fn decode_raw_profile(
    tables: &Tables,
    stamp: ContentStamp,
    items: Vec<Item>,
    now: u64,
) -> (Profile, ImportReport) {
    let raw = Profile {
        profile_id: [5; 16],
        stamp,
        written_ms: now,
        items,
        ..Profile::default()
    };
    let bytes = raw_container(PROFILE_FORMAT, FLAG_PROFILE, &to_postcard(&raw));
    let (Decoded::Profile(got), report) = decode(&bytes, tables, now).unwrap() else {
        panic!("expected Profile");
    };
    (got, report)
}

fn book_item(id: u128, name: &str, stamp: ContentStamp, now: u64, bytes: Vec<u8>) -> Item {
    make_item(id, ItemKind::Spellbook, name, None, now, stamp, None, bytes)
}

#[test]
fn an_older_title_never_costs_the_player_a_book_or_its_pixels() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    for (old, expected) in [
        ("A\u{200b}B", "AB"),
        ("   ", "Codex 3"),
        ("x\u{202e}y", "xy"),
        ("\u{3164}", "Codex 3"),
        ("A\u{e007f}B", "AB"),
    ] {
        for painted in [false, true] {
            let b = valid_spellbook(&tables, old);
            assert!(encode_spellbook_doc(&SpellbookDoc::unpainted(b.clone())).is_err());
            let looks = painted.then(painted_looks);
            let raw = if painted {
                raw_format3(&SpellbookDoc {
                    book: b.clone(),
                    looks: looks.clone(),
                })
            } else {
                let mut bytes = vec![SPELLBOOK_FORMAT];
                bytes.extend_from_slice(&to_postcard(&crate::share::unnamed(&b)));
                bytes
            };
            let item = make_item(1, ItemKind::Spellbook, old, Some(2), 31, stamp, None, raw);
            let (migrated, report) = decode_raw_profile(&tables, stamp, vec![item], 32);
            assert_eq!(report.kept, 1);
            assert_eq!(report.needs_attention, vec![make_id(1)]);
            assert!(report.skipped.is_empty() && report.cleared_looks.is_empty());
            let i = &migrated.items[0];
            assert_eq!(i.name, expected);
            let result = decode_stored_book(&i.bytes, &tables).unwrap();
            assert_eq!(result.book, valid_spellbook(&tables, expected));
            assert_eq!(result.looks, looks);
            let saved = encode(&migrated, 33).unwrap();
            let (Decoded::Profile(next), report) = decode(&saved, &tables, 34).unwrap() else {
                panic!()
            };
            assert_eq!(next.items, migrated.items);
            assert!(report.needs_attention.is_empty());
        }
    }
}

#[test]
fn format3_painted_book_is_kept_byte_for_byte_with_its_looks() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    let doc = SpellbookDoc::with_looks(valid_spellbook(&tables, "Painted Book"), painted_looks());
    let bytes = doc.to_bytes().unwrap();
    assert_eq!(bytes[0], SPELLBOOK_FORMAT_ITEMS);
    assert_eq!(
        validate_item_content(ItemKind::Spellbook, &bytes, &tables),
        ItemContentVerdict::Valid
    );

    let (got, report) = decode_raw_profile(
        &tables,
        stamp,
        vec![book_item(1, "Painted", stamp, now, bytes.clone())],
        now,
    );
    assert_eq!(report.kept, 1);
    assert!(report.skipped.is_empty());
    assert!(report.cleared_looks.is_empty());
    assert_eq!(got.items[0].bytes, bytes);
    assert_eq!(
        SpellbookDoc::from_bytes(&got.items[0].bytes, &tables).unwrap(),
        doc
    );

    // Stored profile round trip keeps the Format 3 bytes.
    let (Decoded::Profile(again), again_report) =
        decode(&encode(&got, now).unwrap(), &tables, now).unwrap()
    else {
        panic!("expected Profile");
    };
    assert_eq!(again.items, got.items);
    assert!(again_report.cleared_looks.is_empty());
}

#[test]
fn format3_invalid_looks_are_cleared_and_the_book_kept_as_format2() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Bad Art Book");
    let format2 = spellbook_item_bytes(&book);

    // A future template kind does not shield broken pixels in the same slot.
    let mut unknown_kind = painted_looks();
    unknown_kind.items[2].kind = 12;
    unknown_kind.items[2].pixels = Some(vec![40u8; 256]);
    let mut big_index = painted_looks();
    big_index.items[0].pixels.as_mut().unwrap()[0] = 32; // pixel index > 31
    let mut too_few_opaque = painted_looks();
    let mut sparse = vec![0u8; 256];
    sparse[..15].fill(1);
    too_few_opaque.items[3].pixels = Some(sparse);
    let mut wrong_len = painted_looks();
    wrong_len.items[4].pixels = Some(vec![1u8; 255]);

    let bad = [unknown_kind, big_index, too_few_opaque, wrong_len];
    let mut items = Vec::new();
    for (i, looks) in bad.iter().enumerate() {
        assert!(validate_item_looks(looks).is_err());
        let raw = raw_format3(&SpellbookDoc::with_looks(book.clone(), looks.clone()));
        // The verdict judges the book; the looks are dropped on decode.
        assert_eq!(
            validate_item_content(ItemKind::Spellbook, &raw, &tables),
            ItemContentVerdict::Valid
        );
        // Same result as the items codec's lenient import.
        let lenient = crate::decode_spellbook_doc_lenient(&raw, &tables).unwrap();
        assert!(lenient.dropped_looks.is_some());
        assert_eq!(lenient.doc.to_bytes().unwrap(), format2);
        items.push(book_item(
            i as u128 + 1,
            &format!("Bad Art {i}"),
            stamp,
            now,
            raw,
        ));
    }

    let (got, report) = decode_raw_profile(&tables, stamp, items, now);
    assert_eq!(report.kept, 4);
    assert!(report.skipped.is_empty());
    assert!(report.needs_attention.is_empty());
    assert_eq!(
        report.cleared_looks,
        vec![make_id(1), make_id(2), make_id(3), make_id(4)]
    );
    for item in &got.items {
        assert_eq!(item.bytes, format2);
        assert_eq!(
            SpellbookDoc::from_bytes(&item.bytes, &tables).unwrap(),
            SpellbookDoc::unpainted(book.clone())
        );
    }

    // The repair is stable: re-encoding and decoding changes nothing and reports nothing.
    let (Decoded::Profile(again), again_report) =
        decode(&encode(&got, now).unwrap(), &tables, now).unwrap()
    else {
        panic!("expected Profile");
    };
    assert_eq!(again.items, got.items);
    assert!(again_report.cleared_looks.is_empty());
}

#[test]
fn format3_rules_invalid_book_gets_the_format2_verdict() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let stale_stamp = ContentStamp {
        sim_version: stamp.sim_version,
        content_hash: stamp.content_hash ^ 0xFFFF,
    };
    let now = 1_800_000_000_000u64;

    let mut bad_book = valid_spellbook(&tables, "Broken Book");
    bad_book.spells[0] = SpellRef(vec![sim::ModuleRef {
        module: u8::MAX,
        material: None,
    }]);
    let f2 = spellbook_item_bytes(&bad_book);
    let f3_painted = SpellbookDoc::with_looks(bad_book.clone(), painted_looks())
        .to_bytes()
        .unwrap();
    let mut bad_looks = painted_looks();
    bad_looks.items[0].pixels = Some(vec![1u8; 300]);
    let f3_bad_looks = raw_format3(&SpellbookDoc::with_looks(bad_book.clone(), bad_looks));
    for bytes in [&f2, &f3_painted, &f3_bad_looks] {
        assert_eq!(
            validate_item_content(ItemKind::Spellbook, bytes, &tables),
            ItemContentVerdict::InvalidRules
        );
    }
    let items = |s: ContentStamp| {
        vec![
            book_item(1, "F2 Broken", s, now, f2.clone()),
            book_item(2, "F3 Broken", s, now, f3_painted.clone()),
            book_item(3, "F3 Broken Art", s, now, f3_bad_looks.clone()),
        ]
    };

    // Matching stamp: all three skipped as InvalidContent; nothing reported as cleared.
    let (got, report) = decode_raw_profile(&tables, stamp, items(stamp), now);
    assert!(got.items.is_empty());
    assert_eq!(report.kept, 0);
    assert!(report.cleared_looks.is_empty());
    assert_eq!(report.skipped.len(), 3);
    assert!(
        report
            .skipped
            .iter()
            .all(|s| s.reason == SkipReason::InvalidContent)
    );

    // Stale stamp (§2.5): all three kept and flagged; bad art is still dropped.
    let (got, report) = decode_raw_profile(&tables, stamp, items(stale_stamp), now);
    assert_eq!(report.kept, 3);
    assert_eq!(
        report.needs_attention,
        vec![make_id(1), make_id(2), make_id(3)]
    );
    assert_eq!(report.cleared_looks, vec![make_id(3)]);
    assert_eq!(got.items[0].bytes, f2);
    assert_eq!(got.items[1].bytes, f3_painted);
    assert_eq!(got.items[2].bytes, f2);

    // A stranger's broken Format 3 book in a bundle is never kept (§10.1).
    let raw_bundle = Profile {
        profile_id: [0; 16],
        stamp,
        written_ms: now,
        items: vec![book_item(
            0,
            "Stranger Broken",
            stale_stamp,
            now,
            f3_painted.clone(),
        )],
        ..Profile::default()
    };
    let bundle_bytes = raw_container(PROFILE_FORMAT, FLAG_BUNDLE, &to_postcard(&raw_bundle));
    let (Decoded::Bundle(b_items), b_report) = decode(&bundle_bytes, &tables, now).unwrap() else {
        panic!("expected Bundle");
    };
    assert!(b_items.is_empty());
    assert_eq!(b_report.skipped[0].reason, SkipReason::InvalidContent);
}

#[test]
fn malformed_format3_items_are_skipped_like_format2() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Mangled Book");
    let good = SpellbookDoc::with_looks(book.clone(), painted_looks())
        .to_bytes()
        .unwrap();

    // Every truncation is malformed.
    for cut in 0..good.len() {
        assert_eq!(
            validate_item_content(ItemKind::Spellbook, &good[..cut], &tables),
            ItemContentVerdict::Malformed,
            "truncated at {cut}"
        );
    }
    let mut trailing = good.clone();
    trailing.push(0);
    let mut wrong_tag = good.clone();
    wrong_tag[0] = 4;
    // Format 2 body under a Format 3 tag, and Format 3 body under a Format 2 tag.
    let mut f2_as_f3 = spellbook_item_bytes(&book);
    f2_as_f3[0] = SPELLBOOK_FORMAT_ITEMS;
    let mut f3_as_f2 = good.clone();
    f3_as_f2[0] = SPELLBOOK_FORMAT;
    // A `looks` that does not decode structurally (Option tag 2) makes the whole item malformed.
    let mut broken_looks = f2_as_f3.clone();
    broken_looks.push(2);
    let mut bad_name = book.clone();
    bad_name.name = "Bad\u{7}Name".into();
    let bad_name_f3 = raw_format3(&SpellbookDoc::with_looks(bad_name, painted_looks()));

    let cases = [
        good[..good.len() - 1].to_vec(),
        trailing,
        wrong_tag,
        f2_as_f3,
        f3_as_f2,
        broken_looks,
        bad_name_f3,
    ];
    let mut items = Vec::new();
    for (i, bytes) in cases.iter().enumerate() {
        assert_eq!(
            validate_item_content(ItemKind::Spellbook, bytes, &tables),
            ItemContentVerdict::Malformed,
            "case {i}"
        );
        items.push(book_item(
            i as u128 + 1,
            &format!("Mangled {i}"),
            stamp,
            now,
            bytes.clone(),
        ));
    }
    let (got, report) = decode_raw_profile(&tables, stamp, items, now);
    assert!(got.items.is_empty());
    assert_eq!(report.kept, 0);
    assert!(report.cleared_looks.is_empty());
    assert_eq!(report.skipped.len(), cases.len());
    assert!(
        report
            .skipped
            .iter()
            .all(|s| s.reason == SkipReason::MalformedBytes)
    );
}

#[test]
fn unpainted_spellbook_doc_stays_format2_byte_for_byte() {
    let set = load(&builtin::files()).unwrap();
    let tables = compile(&set).unwrap();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;

    let mut items = Vec::new();
    for (i, book) in spellbooks(&set, &tables).unwrap().iter().enumerate() {
        let today = spellbook_item_bytes(book);
        assert_eq!(today[0], SPELLBOOK_FORMAT);
        assert_eq!(
            SpellbookDoc::unpainted(book.clone()).to_bytes().unwrap(),
            today
        );
        assert_eq!(
            SpellbookDoc::with_looks(book.clone(), ItemLooks::default_templates())
                .to_bytes()
                .unwrap(),
            today
        );
        items.push(book_item(i as u128 + 1, &book.name, stamp, now, today));
    }
    let (got, report) = decode_raw_profile(&tables, stamp, items.clone(), now);
    assert_eq!(got.items, items);
    assert!(report.skipped.is_empty());
    assert!(report.cleared_looks.is_empty());
}

#[test]
fn format3_with_absent_or_default_looks_normalises_to_format2_and_deduplicates() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Same Book");
    let f2 = spellbook_item_bytes(&book);
    let f3_none = raw_format3(&SpellbookDoc::unpainted(book.clone()));
    let f3_default = raw_format3(&SpellbookDoc::with_looks(
        book.clone(),
        ItemLooks::default_templates(),
    ));
    assert_ne!(f3_none, f2);
    assert_ne!(f3_default, f2);

    let (got, report) = decode_raw_profile(
        &tables,
        stamp,
        vec![
            book_item(1, "Same Book", stamp, now, f2.clone()),
            book_item(2, "Same Book", stamp, now, f3_none),
            book_item(3, "Same Book", stamp, now, f3_default.clone()),
        ],
        now,
    );
    assert_eq!(report.kept, 3);
    // Normalisation is not an error: nothing is reported as cleared.
    assert!(report.cleared_looks.is_empty());
    assert!(got.items.iter().all(|i| i.bytes == f2));

    // §4 duplicate collapse now matches them across two devices: the smallest id survives.
    let mut next = 100u128;
    let mut new_id = || {
        next += 1;
        make_id(next)
    };
    let holding = |n: usize| Profile {
        items: vec![got.items[n].clone()],
        ..got.clone()
    };
    for other in [1, 2] {
        let (merged, report) = merge(&holding(0), &holding(other), None, now, &mut new_id);
        let live: Vec<_> = merged.items.iter().filter(|i| !i.deleted).collect();
        assert_eq!(live.len(), 1);
        assert_eq!(live[0].id, make_id(1));
        assert_eq!(report.collapsed, [(got.items[other].id, make_id(1))]);
    }
    // One device that holds all three made them on purpose.
    let (merged, report) = merge(&got, &got, None, now, &mut new_id);
    assert_eq!(merged.item_counts().spellbooks, 3);
    assert!(report.collapsed.is_empty());

    // A shared Format 3 default-looks copy is a duplicate of the local Format 2 book.
    let local = Profile {
        items: vec![book_item(1, "Same Book", stamp, now, f2.clone())],
        ..Profile::default()
    };
    let raw_bundle = Profile {
        stamp,
        written_ms: now,
        items: vec![book_item(0, "Same Book", stamp, now, f3_default)],
        ..Profile::default()
    };
    let bundle_bytes = raw_container(PROFILE_FORMAT, FLAG_BUNDLE, &to_postcard(&raw_bundle));
    let (Decoded::Bundle(b_items), _) = decode(&bundle_bytes, &tables, now).unwrap() else {
        panic!("expected Bundle");
    };
    let (after, import_report) = import_bundle(&local, &b_items, now, &mut new_id);
    assert_eq!(after.items, local.items);
    assert_eq!(import_report.skipped.len(), 1);
    assert_eq!(import_report.skipped[0].reason, SkipReason::Duplicate);
}

#[test]
fn repaired_format3_item_converges_in_merge_and_repeats_as_a_no_op() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Synced Book");
    let f2 = spellbook_item_bytes(&book);
    let mut bad_looks = painted_looks();
    bad_looks.items[5].pixels = Some(vec![0u8; 256]);
    let bad_f3 = raw_format3(&SpellbookDoc::with_looks(book, bad_looks));

    let raw_bad = Profile {
        profile_id: [5; 16],
        stamp,
        written_ms: now,
        items: vec![book_item(1, "Synced", stamp, now - 5_000, bad_f3.clone())],
        ..Profile::default()
    };
    // The last sync agreed on the bad Format 3 bytes.
    let base = Base::from_profile(&raw_bad);

    // Local was decoded (repaired); the remote copy may still hold the bad bytes or be repaired.
    let (local, report) = decode_raw_profile(&tables, stamp, raw_bad.items.clone(), now);
    assert_eq!(report.cleared_looks, vec![make_id(1)]);
    assert_eq!(local.items[0].bytes, f2);
    let (remote_repaired, _) = decode_raw_profile(&tables, stamp, raw_bad.items.clone(), now);

    let mut next = 100u128;
    let mut new_id = || {
        next += 1;
        make_id(next)
    };
    for remote in [&raw_bad, &remote_repaired] {
        for (l, r) in [(&local, remote), (remote, &local)] {
            let (merged, merge_report) = merge(l, r, Some(&base), now, &mut new_id);
            assert!(merge_report.copies.is_empty());
            assert_eq!(merged.items.len(), 1);
            assert_eq!(
                merged.items[0].bytes, f2,
                "the repair is a local change and wins"
            );
        }
    }

    // Repeating the merge against the repaired remote with the new base is a no-op.
    let (merged, _) = merge(&local, &remote_repaired, Some(&base), now, &mut new_id);
    let new_base = Base::from_profile(&merged);
    let (again, again_report) = merge(&merged, &remote_repaired, Some(&new_base), now, &mut new_id);
    assert!(again_report.copies.is_empty());
    assert_eq!(again.items, merged.items);
    let (Decoded::Profile(reloaded), reload_report) =
        decode(&encode(&again, now).unwrap(), &tables, now).unwrap()
    else {
        panic!("expected Profile");
    };
    assert_eq!(reloaded.items, merged.items);
    assert!(reload_report.cleared_looks.is_empty());
}

#[test]
fn format3_items_obey_the_4_kib_spellbook_cap() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Padded Book");
    let f2 = spellbook_item_bytes(&book);

    // Invalid looks padded with an over-long pixel run to an exact byte length (2-byte varint
    // length prefix throughout, so the length is linear in the run).
    let padded = |total: usize| {
        let with_run = |n: usize| {
            let mut looks = ItemLooks::default_templates();
            looks.items[0].pixels = Some(vec![1u8; n]);
            raw_format3(&SpellbookDoc::with_looks(book.clone(), looks))
        };
        let base_len = with_run(1000).len();
        let out = with_run(1000 + total - base_len);
        assert_eq!(out.len(), total);
        out
    };
    let at_cap = padded(MAX_SPELLBOOK_BYTES);
    let over_cap = padded(MAX_SPELLBOOK_BYTES + 1);
    assert_eq!(
        validate_item_content(ItemKind::Spellbook, &at_cap, &tables),
        ItemContentVerdict::Valid
    );
    assert_eq!(
        validate_item_content(ItemKind::Spellbook, &over_cap, &tables),
        ItemContentVerdict::Malformed
    );

    let (got, report) = decode_raw_profile(
        &tables,
        stamp,
        vec![
            book_item(1, "At Cap", stamp, now, at_cap),
            book_item(2, "Over Cap", stamp, now, over_cap.clone()),
        ],
        now,
    );
    assert_eq!(report.kept, 1);
    assert_eq!(got.items[0].id, make_id(1));
    assert_eq!(got.items[0].bytes, f2);
    assert_eq!(report.cleared_looks, vec![make_id(1)]);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].reason, SkipReason::TooLarge);

    // The writer refuses an over-cap item too.
    let over = Profile {
        items: vec![book_item(2, "Over Cap", stamp, now, over_cap.clone())],
        ..Profile::default()
    };
    assert_eq!(encode(&over, now), Err(EncodeError::OverCap));
    assert_eq!(
        encode_bundle(&over.items, stamp, now),
        Err(EncodeError::OverCap)
    );
}

#[test]
fn format3_items_survive_bundle_inline_share_and_file_import() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let painted =
        SpellbookDoc::with_looks(valid_spellbook(&tables, "Shared Painted"), painted_looks());
    let painted_bytes = painted.to_bytes().unwrap();
    let bad_art_book = valid_spellbook(&tables, "Shared Bad Art");
    let mut bad_looks = painted_looks();
    bad_looks.items[1].pixels.as_mut().unwrap()[7] = 77;
    let bad_art = raw_format3(&SpellbookDoc::with_looks(bad_art_book.clone(), bad_looks));

    let items = vec![
        book_item(10, "Shared Painted", stamp, now, painted_bytes.clone()),
        book_item(11, "Shared Bad Art", stamp, now, bad_art),
    ];
    let bundle = encode_bundle(&items, stamp, now).unwrap();
    let (Decoded::Bundle(b_items), b_report) = decode(&bundle, &tables, now).unwrap() else {
        panic!("expected Bundle");
    };
    assert_eq!(b_report.kept, 2);
    assert_eq!(b_report.cleared_looks, vec![make_id(1)]);
    assert_eq!(b_items[0].bytes, painted_bytes);
    assert_eq!(b_items[1].bytes, spellbook_item_bytes(&bad_art_book));

    let fragment = encode_inline_share(&bundle).unwrap();
    let (inline_items, inline_report) = decode_inline_share(&fragment, &tables, now).unwrap();
    assert_eq!(inline_items, b_items);
    assert_eq!(inline_report, b_report);

    let mut next = 100u128;
    let mut new_id = || {
        next += 1;
        make_id(next)
    };
    let (after, import_report) = import_bundle(&Profile::default(), &b_items, now, &mut new_id);
    assert_eq!(import_report.kept, 2);
    let imported = after
        .items
        .iter()
        .find(|i| i.name == "Shared Painted")
        .unwrap();
    assert_eq!(
        SpellbookDoc::from_bytes(&imported.bytes, &tables).unwrap(),
        painted
    );

    // File import of a profile holding the painted book keeps its looks.
    let file = Profile {
        profile_id: [7; 16],
        stamp,
        written_ms: now,
        items: vec![book_item(
            20,
            "Shared Painted",
            stamp,
            now,
            painted_bytes.clone(),
        )],
        ..Profile::default()
    };
    let (Decoded::Profile(file_profile), _) =
        decode(&encode(&file, now).unwrap(), &tables, now).unwrap()
    else {
        panic!("expected Profile");
    };
    let (merged, _) = merge_with_mode(
        &Profile::default(),
        &file_profile,
        None,
        MergeMode::FileImport,
        now,
        &mut new_id,
    );
    assert_eq!(merged.items.len(), 1);
    assert_eq!(merged.items[0].bytes, painted_bytes);
}

// ------------------------------------------- future template kinds (items-spec §2, Fable 12-14)

/// Valid painted looks plus one slot whose template `kind` comes from a newer build.
fn future_kind_looks() -> ItemLooks {
    let mut looks = painted_looks();
    looks.items[3].kind = ITEM_KIND_COUNT as u8; // 12: first kind this build does not know
    looks.items[4].kind = 200;
    looks.items[4].pixels = Some(vec![2u8; 256]); // painted art on a future kind is kept too
    assert!(matches!(
        validate_item_looks(&looks),
        Err(ItemLooksError::UnknownKind { .. })
    ));
    looks
}

#[test]
fn stored_future_template_kind_is_kept_byte_for_byte() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Future Book");
    let raw = raw_format3(&SpellbookDoc::with_looks(book.clone(), future_kind_looks()));

    let (got, report) = decode_raw_profile(
        &tables,
        stamp,
        vec![book_item(1, "Future", stamp, now, raw.clone())],
        now,
    );
    assert_eq!(report.kept, 1);
    assert!(report.skipped.is_empty());
    assert!(report.cleared_looks.is_empty());
    // Flagged so a client whose strict decoder refuses it archives rather than overwrites it.
    assert_eq!(report.needs_attention, vec![make_id(1)]);
    assert_eq!(got.items[0].bytes, raw);

    // A rules-invalid future-kind book under a stale stamp is listed exactly once.
    let stale_stamp = ContentStamp {
        sim_version: stamp.sim_version,
        content_hash: stamp.content_hash ^ 0xFFFF,
    };
    let mut bad_book = book.clone();
    bad_book.spells[0] = SpellRef(vec![sim::ModuleRef {
        module: u8::MAX,
        material: None,
    }]);
    let bad_raw = raw_format3(&SpellbookDoc::with_looks(bad_book, future_kind_looks()));
    let (stale, stale_report) = decode_raw_profile(
        &tables,
        stamp,
        vec![book_item(
            2,
            "Stale Future",
            stale_stamp,
            now,
            bad_raw.clone(),
        )],
        now,
    );
    assert_eq!(stale_report.needs_attention, vec![make_id(2)]);
    assert!(stale_report.cleared_looks.is_empty());
    assert_eq!(stale.items[0].bytes, bad_raw);

    // Stable across re-encode.
    let (Decoded::Profile(again), again_report) =
        decode(&encode(&got, now).unwrap(), &tables, now).unwrap()
    else {
        panic!("expected Profile");
    };
    assert_eq!(again.items, got.items);
    assert!(again_report.cleared_looks.is_empty());
    assert_eq!(again_report.needs_attention, vec![make_id(1)]);
}

#[test]
fn bundled_future_template_kind_is_cleared_to_format2() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Future Book");
    let raw = raw_format3(&SpellbookDoc::with_looks(book.clone(), future_kind_looks()));

    let bundle = encode_bundle(&[book_item(9, "Future", stamp, now, raw)], stamp, now).unwrap();
    let (Decoded::Bundle(items), report) = decode(&bundle, &tables, now).unwrap() else {
        panic!("expected Bundle");
    };
    assert_eq!(report.kept, 1);
    assert_eq!(report.cleared_looks, vec![make_id(0)]);
    assert!(report.needs_attention.is_empty());
    assert_eq!(items[0].bytes, spellbook_item_bytes(&book));
}

#[test]
fn stored_future_template_kind_with_broken_pixels_elsewhere_is_cleared() {
    let tables = test_tables();
    let stamp = ContentStamp::current(&tables);
    let now = 1_800_000_000_000u64;
    let book = valid_spellbook(&tables, "Future Book");
    let mut looks = future_kind_looks();
    looks.items[0].pixels.as_mut().unwrap()[9] = 32; // broken pixel in another slot
    let raw = raw_format3(&SpellbookDoc::with_looks(book.clone(), looks));

    let (got, report) = decode_raw_profile(
        &tables,
        stamp,
        vec![book_item(1, "Future", stamp, now, raw)],
        now,
    );
    assert_eq!(report.kept, 1);
    assert_eq!(report.cleared_looks, vec![make_id(1)]);
    assert!(report.needs_attention.is_empty());
    assert_eq!(got.items[0].bytes, spellbook_item_bytes(&book));
}

#[test]
fn stored_book_helpers_round_trip_future_kinds_and_refuse_broken_pixels() {
    let tables = test_tables();
    let book = valid_spellbook(&tables, "Future Book");
    let looks = future_kind_looks();
    let raw = raw_format3(&SpellbookDoc::with_looks(book.clone(), looks.clone()));

    // Future kinds decode with their raw kind and pixels and re-encode byte for byte.
    let doc = decode_stored_book(&raw, &tables).unwrap();
    let got_looks = doc.looks.as_ref().unwrap();
    assert_eq!(got_looks, &looks);
    assert!(usize::from(got_looks.items[3].kind) >= ITEM_KIND_COUNT);
    assert_eq!(got_looks.items[4].pixels.as_deref(), Some(&[2u8; 256][..]));
    assert_eq!(encode_stored_book(&doc).unwrap(), raw);

    // The strict codec is unchanged: it refuses unknown kinds both ways.
    assert!(matches!(
        encode_spellbook_doc(&doc),
        Err(ItemCodecError::InvalidLooks(ItemLooksError::UnknownKind {
            slot: 3,
            kind: 12
        }))
    ));
    assert!(matches!(
        SpellbookDoc::from_bytes(&raw, &tables),
        Err(ItemCodecError::InvalidLooks(
            ItemLooksError::UnknownKind { .. }
        ))
    ));

    // Broken pixels are refused by both helpers, in a known or a future-kind slot.
    for slot in [0usize, 4] {
        let mut broken = looks.clone();
        broken.items[slot].pixels = Some(vec![1u8; 255]);
        let broken_doc = SpellbookDoc::with_looks(book.clone(), broken);
        let expected = ItemCodecError::InvalidLooks(ItemLooksError::InvalidPixels {
            slot: slot as u8,
            error: crate::pixel::PixelError::LengthMismatch {
                expected: 256,
                actual: 255,
            },
        });
        assert_eq!(
            decode_stored_book(&raw_format3(&broken_doc), &tables),
            Err(expected.clone())
        );
        assert_eq!(encode_stored_book(&broken_doc), Err(expected));
    }

    // A normal painted book behaves exactly as the strict codec; unpainted stays Format 2.
    let painted = SpellbookDoc::with_looks(book.clone(), painted_looks());
    let painted_bytes = painted.to_bytes().unwrap();
    assert_eq!(
        decode_stored_book(&painted_bytes, &tables).unwrap(),
        SpellbookDoc::from_bytes(&painted_bytes, &tables).unwrap()
    );
    assert_eq!(encode_stored_book(&painted).unwrap(), painted_bytes);
    let f2 = spellbook_item_bytes(&book);
    assert_eq!(
        decode_stored_book(&f2, &tables).unwrap(),
        SpellbookDoc::unpainted(book.clone())
    );
    assert_eq!(
        encode_stored_book(&SpellbookDoc::unpainted(book.clone())).unwrap(),
        f2
    );

    // Strict caps and rules.
    let mut trailing = raw.clone();
    trailing.push(0);
    let mut wrong_tag = raw.clone();
    wrong_tag[0] = 4;
    for bad in [
        &trailing,
        &wrong_tag,
        &raw[..raw.len() - 1].to_vec(),
        &Vec::new(),
    ] {
        assert_eq!(
            decode_stored_book(bad, &tables),
            Err(ItemCodecError::Malformed)
        );
    }
    assert_eq!(
        decode_stored_book(
            &vec![SPELLBOOK_FORMAT_ITEMS; MAX_SPELLBOOK_BYTES + 1],
            &tables
        ),
        Err(ItemCodecError::Malformed)
    );
    let mut bad_name = doc.clone();
    bad_name.book.name = String::new();
    assert_eq!(
        encode_stored_book(&bad_name),
        Err(ItemCodecError::Malformed)
    );
    let mut bad_rules = book.clone();
    bad_rules.spells[0] = SpellRef(vec![sim::ModuleRef {
        module: u8::MAX,
        material: None,
    }]);
    assert!(matches!(
        decode_stored_book(
            &raw_format3(&SpellbookDoc::with_looks(bad_rules, looks)),
            &tables
        ),
        Err(ItemCodecError::InvalidBook(_))
    ));
}
