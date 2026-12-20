//! Tests for the UGC codecs, validators and `resolve` (tech §3.6, §4.4; CD §4.2, §4.4).

use sim::{BlobHash, MatId, MatchConfig, ModuleRef, SpellRef, Spellbook, TeamId, TombstoneMask};

use crate::level::{
    LEVEL_CODE_PREFIX, LEVEL_FORMAT, LevelCodecError, LevelData, LevelFailure, LevelMeta,
    LevelRule, LevelTheme, SuddenDeathDefault, WindProfile,
};
use crate::pixel::{
    CURATED_PALETTE, CUSTOM_SLOT_START, CustomPalette, PixelError, PixelGrid, encode_deflate,
    encode_hex_share_code, resolve_pixel,
};
use crate::share::{SpellbookCodeError, decode_spellbook_code, deflate, spellbook_code};
use crate::skin::{
    CORE_MIN_OPAQUE, SKIN_BLOB_MAX, SKIN_CODE_PREFIX, SKIN_FORMAT, Skin, SkinCodecError, SkinRule,
    Slot, sanitize_epitaph,
};
use crate::{
    Blobs, LocalSeat, ResolveError, Tables, builtin, compile, level_palette, load, local_start,
    resolve,
};

const AIR: u8 = 0;
const BEDROCK: u8 = 1;
const STONE: u8 = 2;
const WOOD: u8 = 4;
const GUNPOWDER: u8 = 10;
const LAVA: u8 = 18;

fn tables() -> Tables {
    compile(&load(&builtin::files()).unwrap()).unwrap()
}

/// 512×288: Stone floor (rows 200..288), so density = 88/288 ≈ 31 %. Spawns at (100, 199) and
/// (412, 199): feet on row 199, footing on row 200.
fn arena() -> LevelData {
    let (w, h) = (512u16, 288u16);
    let mut cells = vec![MatId(AIR); usize::from(w) * usize::from(h)];
    for c in &mut cells[200 * 512..] {
        *c = MatId(STONE);
    }
    LevelData {
        meta: LevelMeta {
            format: LEVEL_FORMAT,
            title: "Test Arena".into(),
            author: "tests".into(),
            theme: LevelTheme::CopperFoundry,
            gravity_pct: 100,
            wind_profile: WindProfile::Calm,
            sudden_death: SuddenDeathDefault::LavaTide,
            spawns: vec![[100, 199], [412, 199]],
        },
        w,
        h,
        cells,
    }
}

fn paint(l: &mut LevelData, x0: u16, y0: u16, x1: u16, y1: u16, m: u8) {
    for y in y0..y1 {
        for x in x0..x1 {
            l.cells[usize::from(y) * usize::from(l.w) + usize::from(x)] = MatId(m);
        }
    }
}

fn failures(l: &LevelData) -> Vec<LevelFailure> {
    l.validate(&tables()).failures
}

fn fail(rule: LevelRule, spawn: Option<u8>) -> LevelFailure {
    LevelFailure { rule, spawn }
}

// ------------------------------------------------------------------------------------ level codec

#[test]
fn level_round_trips_through_blob_share_code_and_png() {
    let l = arena();
    let blob = l.to_blob().unwrap();
    assert!(
        blob.len() < 200,
        "a flat arena deflates small: {}",
        blob.len()
    );
    assert_eq!(LevelData::from_blob(&blob).unwrap(), l);
    assert_eq!(l.to_blob().unwrap(), blob, "encoding is deterministic");
    assert_eq!(l.blob_hash().unwrap(), BlobHash::of(&blob));
    let code = l.to_share_code().unwrap();
    assert!(code.starts_with(&format!("{LEVEL_CODE_PREFIX}.")));
    assert_eq!(LevelData::from_share_code(&code).unwrap(), l);
    // Whitespace and uppercase hex/prefix are accepted.
    let wrapped = format!("  {}\n{}  ", code[..12].to_uppercase(), &code[12..]);
    assert_eq!(LevelData::from_share_code(&wrapped).unwrap(), l);
    let palette = level_palette(&load(&builtin::files()).unwrap());
    let png = l.to_png(&palette).unwrap();
    assert_eq!(LevelData::from_png(&png).unwrap(), l);
}

#[test]
fn level_share_code_refuses_legacy_bs_and_unprefixed_codes_and_deflate_bombs() {
    let l = arena();
    let blob = l.to_blob().unwrap();
    // Legacy bs* codes are refused with OldCode.
    for old in [
        encode_hex_share_code("bsl1", &blob),
        "BSL1.001122".into(),
        "bsl2.deadbeef".into(),
        "bss1.00".into(),
        "bsb1.00".into(),
        "bsp1-invite-abc".into(),
    ] {
        assert_eq!(
            LevelData::from_share_code(&old),
            Err(LevelCodecError::OldCode),
            "{old}"
        );
    }
    assert_eq!(LevelCodecError::OldCode.ui_id(), "err.canvas.import_failed");
    // Unprefixed base64url legacy code and wrong rb prefix are refused as Malformed.
    let legacy_b64 =
        base64::Engine::encode(&base64::engine::general_purpose::URL_SAFE_NO_PAD, &blob);
    assert_eq!(
        LevelData::from_share_code(&legacy_b64),
        Err(LevelCodecError::Malformed)
    );
    assert_eq!(
        LevelData::from_share_code(&encode_hex_share_code("ars2", &blob)),
        Err(LevelCodecError::Malformed)
    );
    assert_eq!(
        LevelData::from_share_code(&encode_hex_share_code("arl2", &blob)),
        Err(LevelCodecError::Malformed)
    );
    // Oversized deflate bomb (> 3 MiB inflated from ~4 KiB compressed) is refused cleanly.
    let bomb = encode_deflate(&vec![0u8; 4 << 20]);
    assert!(bomb.len() < 16 * 1024, "bomb is tiny: {} B", bomb.len());
    assert_eq!(LevelData::from_blob(&bomb), Err(LevelCodecError::Malformed));
    let bomb_code = encode_hex_share_code(LEVEL_CODE_PREFIX, &bomb);
    assert_eq!(
        LevelData::from_share_code(&bomb_code),
        Err(LevelCodecError::Malformed)
    );
}

#[test]
fn level_png_metadata_is_json_of_integers_and_strings() {
    let json = serde_json::to_value(&arena().meta).unwrap();
    assert_eq!(json["theme"], "copper_foundry");
    assert_eq!(json["wind_profile"], "calm");
    assert_eq!(json["sudden_death"], "lava_tide");
    assert_eq!(json["gravity_pct"], 100);
    assert_eq!(json["spawns"][0][0], 100);
}

/// Indexed PNGs at lower bit depths (what a pixel editor may save) decode by palette index.
#[test]
fn level_png_at_four_bits_decodes() {
    let mut l = arena();
    let (w, h) = (256u16, 160u16);
    l.w = w;
    l.h = h;
    let total = usize::from(w) * usize::from(h);
    let mut cells = vec![MatId(0); total];
    let sample = [0u8, 2, 4, 15, 1, 1, 2, 3];
    for (i, &m) in sample.iter().enumerate() {
        cells[i] = MatId(m);
    }
    l.cells = cells;
    // Pack two 4-bit indices per byte, row-major.
    let mut packed = Vec::with_capacity(total / 2);
    for pair in l.cells.chunks_exact(2) {
        packed.push((pair[0].0 << 4) | (pair[1].0 & 0x0F));
    }
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, u32::from(w), u32::from(h));
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Four);
        enc.set_palette(vec![0u8; 16 * 3]);
        let mut writer = enc.write_header().unwrap();
        writer
            .write_chunk(
                png::chunk::ChunkType(*b"arLv"),
                &serde_json::to_vec(&l.meta).unwrap(),
            )
            .unwrap();
        writer.write_image_data(&packed).unwrap();
    }
    assert_eq!(LevelData::from_png(&out).unwrap(), l);
}

#[test]
fn corrupt_level_bytes_are_refused_without_panicking() {
    let l = arena();
    let blob = l.to_blob().unwrap();
    assert_eq!(
        LevelData::from_blob(b"not deflate"),
        Err(LevelCodecError::Malformed)
    );
    assert_eq!(
        LevelData::from_blob(&blob[..blob.len() / 2]),
        Err(LevelCodecError::Malformed)
    );
    assert_eq!(
        LevelData::from_share_code("!!"),
        Err(LevelCodecError::Malformed)
    );
    assert_eq!(
        LevelData::from_png(b"\x89PNG\r\n\x1a\n"),
        Err(LevelCodecError::Malformed)
    );
    // Every truncation and a byte flip at every position: an error or a level, never a panic.
    for i in 0..blob.len() {
        let _ = LevelData::from_blob(&blob[..i]);
        let mut b = blob.clone();
        b[i] ^= 0x5A;
        let _ = LevelData::from_blob(&b);
    }
}

/// Raw wire bytes the encoder would never produce, deflated.
fn wire(meta: &LevelMeta, w: u16, h: u16, runs: &[(u8, u32)], trailing: &[u8]) -> Vec<u8> {
    let mut raw = postcard::to_allocvec(&(meta, w, h, runs.to_vec())).unwrap();
    raw.extend_from_slice(trailing);
    deflate(&raw)
}

/// Runs, trailing bytes, expected error.
type Case<'a> = (&'a [(u8, u32)], &'a [u8], LevelCodecError);

#[test]
fn non_canonical_level_blobs_are_refused() {
    let m = arena().meta;
    let (w, h) = (256u16, 160u16);
    let n = u32::from(w) * u32::from(h);
    let half = n / 2;
    let ok = wire(&m, w, h, &[(0, half), (2, half)], &[]);
    assert!(LevelData::from_blob(&ok).is_ok());
    let cases: [Case; 6] = [
        (&[(0, half), (2, half)], &[0], LevelCodecError::Malformed), // trailing byte
        (
            &[(0, half - 1), (0, 1), (2, half)],
            &[],
            LevelCodecError::BadGrid,
        ), // runs not maximal
        (&[(0, 0), (2, n)], &[], LevelCodecError::BadGrid),          // empty run
        (&[(0, half), (2, half + 1)], &[], LevelCodecError::BadGrid), // overruns the grid
        (&[(0, half), (2, half - 1)], &[], LevelCodecError::BadGrid), // short of the grid
        (
            &[(0, half), (240, half)],
            &[],
            LevelCodecError::BadIndex(240),
        ), // reserved marker index
    ];
    for (runs, trailing, err) in cases {
        assert_eq!(
            LevelData::from_blob(&wire(&m, w, h, runs, trailing)),
            Err(err),
            "{runs:?}"
        );
    }
    assert_eq!(
        LevelData::from_blob(&wire(&m, 0, 2, &[], &[])),
        Err(LevelCodecError::OutOfBounds { w: 0, h: 2 })
    );
    assert_eq!(
        LevelData::from_blob(&wire(&m, 1025, 1, &[(0, 1025)], &[])),
        Err(LevelCodecError::OutOfBounds { w: 1025, h: 1 })
    );
    assert_eq!(
        LevelData::from_blob(&wire(&m, 512, 300, &[(0, 512 * 300)], &[])),
        Err(LevelCodecError::BadAlignment { w: 512, h: 300 })
    );
    assert_eq!(
        LevelData::from_blob(&wire(&m, 1024, 224, &[(0, 1024 * 224)], &[])),
        Err(LevelCodecError::BadAspect { w: 1024, h: 224 })
    );
}

#[test]
fn malformed_level_metadata_is_refused() {
    let bad = |f: fn(&mut LevelMeta)| {
        let mut l = arena();
        f(&mut l.meta);
        l
    };
    for l in [
        bad(|m| m.format = 2),
        bad(|m| m.title.clear()),
        bad(|m| m.title = "x".repeat(33)),
        bad(|m| m.author = "x".repeat(25)),
        bad(|m| m.gravity_pct = 90),
        bad(|m| m.spawns = vec![[1, 1]; 17]),
    ] {
        assert_eq!(l.to_blob(), Err(LevelCodecError::BadMetadata));
    }
    // A PNG without arLv, or with arLv that is not the metadata shape.
    let palette = vec![[0u8; 3]; 64];
    let png = arena().to_png(&palette).unwrap();
    let stripped = strip_chunk(&png, *b"arLv");
    assert_eq!(
        LevelData::from_png(&stripped),
        Err(LevelCodecError::BadMetadata)
    );
}

fn strip_chunk(png: &[u8], name: [u8; 4]) -> Vec<u8> {
    let mut out = png[..8].to_vec();
    let mut at = 8;
    while at < png.len() {
        let len = u32::from_be_bytes(png[at..at + 4].try_into().unwrap()) as usize;
        if png[at + 4..at + 8] != name {
            out.extend_from_slice(&png[at..at + 12 + len]);
        }
        at += 12 + len;
    }
    out
}

// ------------------------------------------------------------------------------- level validator

#[test]
fn valid_arena_passes() {
    let r = arena().validate(&tables());
    assert!(r.ok(), "{:?}", r.failures);
    assert_eq!(r.area, 512 * 288);
    assert_eq!(r.dense_cells, 512 * 88);
}

#[test]
fn spawn_count_must_be_two_to_six() {
    let mut l = arena();
    l.meta.spawns.truncate(1);
    assert_eq!(failures(&l), [fail(LevelRule::Spawns, None)]);
    l.meta.spawns = (0..7).map(|i| [40 + i * 60, 199]).collect();
    assert_eq!(failures(&l), [fail(LevelRule::Spawns, None)]);
    l.meta.spawns.truncate(6);
    assert!(failures(&l).is_empty());
}

#[test]
fn clearance_box_is_sixteen_by_twenty_two_of_air() {
    // Spawn 1 at (412, 199): box x 404..=419, y 178..=199.
    for (x, y, blocked) in [
        (404, 178, true),
        (419, 199, true),
        (403, 190, false),
        (420, 190, false),
        (410, 177, false),
    ] {
        let mut l = arena();
        paint(&mut l, x, y, x + 1, y + 1, WOOD);
        let expect: &[LevelFailure] = if blocked {
            &[fail(LevelRule::SpawnClearance, Some(1))]
        } else {
            &[]
        };
        assert_eq!(failures(&l), expect, "wood at ({x}, {y})");
    }
}

#[test]
fn footing_is_eight_safe_cells_under_the_feet() {
    // Spawn 0 at (100, 199): footing row 200, x 96..=103.
    let case = |x: u16, m: u8| {
        let mut l = arena();
        paint(&mut l, x, 200, x + 1, 201, m);
        failures(&l)
    };
    let bad = [fail(LevelRule::SafeFooting, Some(0))];
    assert_eq!(case(96, AIR), bad);
    assert_eq!(case(103, LAVA), bad);
    assert_eq!(case(100, GUNPOWDER), bad, "explosive powder is not safe");
    assert_eq!(case(95, AIR), []);
    assert_eq!(case(104, AIR), []);
    assert_eq!(case(100, WOOD), [], "any non-hazard solid is footing");
}

#[test]
fn spawns_at_the_edges_fail_cleanly() {
    let mut l = arena();
    l.meta.spawns = vec![[0, 0], [511, 287], [7, 199], [8, 21], [u16::MAX, u16::MAX]];
    let f = failures(&l);
    // (8, 21) is the only box that fits; it is in the air, so its footing fails.
    assert!(f.contains(&fail(LevelRule::SafeFooting, Some(3))));
    assert!(!f.contains(&fail(LevelRule::SpawnClearance, Some(3))));
    for i in [0, 1, 2, 4] {
        assert!(
            f.contains(&fail(LevelRule::SpawnClearance, Some(i))),
            "{i}: {f:?}"
        );
    }
}

/// The arena with exactly `n` Stone cells: row 200 (the spawns' footing), then rows 201.., then
/// rows from the top (all clear of the spawn boxes, which start at row 178).
fn with_dense(n: usize) -> LevelData {
    let mut l = arena();
    l.cells.fill(MatId(AIR));
    let order = (200 * 512..288 * 512).chain(0..178 * 512);
    for i in order.take(n) {
        l.cells[i] = MatId(STONE);
    }
    l
}

#[test]
fn terrain_density_is_twelve_to_seventy_two_percent() {
    let area = 512 * 288; // 147 456
    // 12 % = 17 694.72 → 17 695 cells; 72 % = 106 168.32 → 106 168 cells.
    for (n, ok) in [
        (17_694, false),
        (17_695, true),
        (106_168, true),
        (106_169, false),
    ] {
        let r = with_dense(n).validate(&tables());
        assert_eq!(r.dense_cells as usize, n);
        assert_eq!(r.area as usize, area);
        let expect: &[LevelFailure] = if ok {
            &[]
        } else {
            &[fail(LevelRule::TerrainDensity, None)]
        };
        assert_eq!(r.failures, expect, "{n} dense");
    }
    // Liquids and gases are not terrain; powders are.
    let mut l = with_dense(17_695);
    l.cells[200 * 512 + 300] = MatId(15); // Water
    assert!(!l.validate(&tables()).ok());
    l.cells[200 * 512 + 300] = MatId(GUNPOWDER);
    assert!(l.validate(&tables()).ok());
}

#[test]
fn level_rules_map_to_canvas_error_ids() {
    let ids: Vec<String> = [
        LevelRule::Spawns,
        LevelRule::SpawnClearance,
        LevelRule::SafeFooting,
        LevelRule::TerrainDensity,
    ]
    .map(LevelRule::ui_id)
    .to_vec();
    assert_eq!(
        ids,
        [
            "err.canvas.spawns",
            "err.canvas.spawn_clearance",
            "err.canvas.safe_footing",
            "err.canvas.terrain_density"
        ]
    );
    assert_eq!(
        LevelCodecError::Malformed.ui_id(),
        "err.canvas.import_failed"
    );
}

#[test]
fn shipped_levels_decode_and_validate() {
    let t = tables();
    let levels = builtin::levels().unwrap();
    assert_eq!(levels.len(), 15);
    // Indices 0 and 1 must stay frozen so golden replays and UI suites never shift.
    assert_eq!(levels[0].0, "drowned_apothecary");
    assert_eq!(levels[1].0, "gallows_bridges");
    assert_eq!(levels[2].0, "powder_mill");
    assert_eq!(levels[3].0, "crystal_conduit");
    assert_eq!(levels[4].0, "alchemists_cistern");
    assert_eq!(levels[5].0, "volcanic_forge");
    assert_eq!(levels[6].0, "frozen_reliquary");
    assert_eq!(levels[7].0, "acid_catacombs");
    assert_eq!(levels[8].0, "skyforge_aqueducts");
    assert_eq!(levels[9].0, "obsidian_spire");
    assert_eq!(levels[10].0, "belltower_foundry");
    assert_eq!(levels[11].0, "mossfall_vale");
    assert_eq!(levels[12].0, "helix_laboratory");
    assert_eq!(levels[13].0, "cinder_rail");
    assert_eq!(levels[14].0, "sunken_orchard");

    let palette = crate::level_palette(&crate::load(&builtin::files()).unwrap());
    for (idx, (id, l)) in levels.iter().enumerate() {
        let expected_size = if *id == "sunken_orchard" {
            crate::MAP_SIZE_LARGE
        } else if matches!(*id, "belltower_foundry" | "cinder_rail") {
            crate::MAP_SIZE_MEDIUM
        } else {
            crate::MAP_SIZE_SMALL
        };
        assert_eq!((l.w, l.h), expected_size, "{id}");
        assert!(l.validate(&t).ok(), "{id}");
        if idx >= 2 {
            assert_eq!(
                l.meta.spawns.len(),
                6,
                "{id}: expected 6 solid-footing spawns"
            );
        } else {
            assert!((2..=4).contains(&l.meta.spawns.len()), "{id}");
        }
        assert!(l.cells.iter().all(|m| t.mat(*m).is_some()), "{id}");
        let blob1 = l.to_blob().unwrap();
        let blob2 = l.to_blob().unwrap();
        assert_eq!(blob1, blob2, "{id}: to_blob must be deterministic");
        assert!(
            blob1.len() < 20 * 1024,
            "{id}: blob within the 2–20 KB budget"
        );
        assert_eq!(
            l.blob_hash().unwrap(),
            LevelData::from_blob(&blob1).unwrap().blob_hash().unwrap(),
            "{id}: blob_hash round-trip determinism"
        );
        let png = l.to_png(&palette).unwrap();
        assert_eq!(
            LevelData::from_png(&png).unwrap(),
            *l,
            "{id}: PNG round-trip determinism"
        );
    }
}

// ------------------------------------------------------------------------------------------ skin

fn skin() -> Skin {
    let custom: CustomPalette = [
        [0x12, 0x34, 0x56],
        [0x78, 0x9A, 0xBC],
        [0xDE, 0xF0, 0x11],
        [0x22, 0x33, 0x44],
        [0x55, 0x66, 0x77],
        [0x88, 0x99, 0xAA],
        [0xBB, 0xCC, 0xDD],
    ];
    let mut s = Skin::with_custom(custom);
    // Robe fully opaque (curated index 3): covers core rows 8..18, x 4..12 → 80 px.
    s.robe = vec![3; 144];
    s.hat[..32].fill(24);
    // Exercise full 0..=31 index range (transparent + 1..=24 curated + 25..=31 custom).
    s.focus = (0..40).map(|i| (i % 32) as u8).collect();
    // Tombstone: a 1-px frame using custom slot 25.
    for y in 0..14 {
        for x in 0..12 {
            if x == 0 || x == 11 || y == 0 || y == 13 {
                s.tombstone[y * 12 + x] = CUSTOM_SLOT_START;
            }
        }
    }
    s.epitaph = "Forgot about the oil.".into();
    s
}

#[test]
fn skin_round_trips_through_canonical_share_code_and_png() {
    let s = skin();
    let canon = s.to_canonical().unwrap();
    assert_eq!(canon[0], SKIN_FORMAT, "version byte leads canonical form");
    assert!(canon.len() <= SKIN_BLOB_MAX, "canon size: {}", canon.len());
    assert_eq!(s.to_bytes().unwrap(), canon);
    assert_eq!(Skin::from_canonical(&canon).unwrap(), s);
    assert_eq!(Skin::from_bytes(&canon).unwrap(), s);
    assert_eq!(s.blob_hash().unwrap(), BlobHash::of(&canon));

    // Verify canonical byte layout is `[2] ++ postcard { layers, custom, epitaph }`.
    let expected_body = postcard::to_allocvec(&(
        [
            s.hat.as_slice(),
            s.robe.as_slice(),
            s.focus.as_slice(),
            s.tombstone.as_slice(),
        ],
        s.custom,
        s.epitaph.as_str(),
    ))
    .unwrap();
    assert_eq!(&canon[1..], expected_body.as_slice());

    // Resolve curated and custom indices on decoded skin.
    assert_eq!(s.resolve_pixel(Slot::Hat, 0, 0), Some(CURATED_PALETTE[23]));
    assert_eq!(s.resolve_pixel(Slot::Focus, 0, 0), None);
    assert_eq!(
        s.resolve_pixel(Slot::Focus, 25 % 10, 25 / 10),
        Some(s.custom[0])
    );
    assert_eq!(
        s.resolve_pixel(Slot::Focus, 31 % 10, 31 / 10),
        Some(s.custom[6])
    );
    assert_eq!(resolve_pixel(31, &s.custom), Some(s.custom[6]));

    // Share code `ars2.<hex>` round-trip (plus uppercase/whitespace tolerance).
    let code = s.to_share_code().unwrap();
    assert_eq!(s.to_code().unwrap(), code);
    assert!(code.starts_with(&format!("{SKIN_CODE_PREFIX}.")));
    assert_eq!(Skin::from_share_code(&code).unwrap(), s);
    assert_eq!(Skin::from_code(&code).unwrap(), s);
    let wrapped = format!("\n  {}\t\r\n{}  ", code[..16].to_uppercase(), &code[16..]);
    assert_eq!(Skin::from_share_code(&wrapped).unwrap(), s);

    // PNG cartridge round-trip (lossless on native 32-entry palette).
    assert_eq!(Skin::from_png(&s.to_png().unwrap()).unwrap(), s);
}

#[test]
fn skin_png_with_foreign_palette_allocates_custom_slots_and_snaps() {
    // Build a 32×32 PNG with 10 distinct foreign RGB colours (plus index 0 transparent).
    let mut palette = vec![[0u8, 0, 0]];
    let foreign: [[u8; 3]; 9] = [
        [11, 22, 33],
        [44, 55, 66],
        [77, 88, 99],
        [111, 122, 133],
        [144, 155, 166],
        [177, 188, 199],
        [211, 222, 233],
        [212, 222, 233],    // 8th foreign colour -> snaps to slot 7 ([211, 222, 233])
        CURATED_PALETTE[0], // exact curated match -> index 1, does not consume custom slot
    ];
    palette.extend_from_slice(&foreign);
    let mut px = vec![0u8; 32 * 32];
    // Paint indices 1..=9 along row 0 of the Hat slot (origin 0, 0).
    for (i, slot) in px.iter_mut().take(9).enumerate() {
        *slot = (i + 1) as u8;
    }
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, 32, 32);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_palette(palette.iter().flatten().copied().collect::<Vec<_>>());
        enc.set_trns(vec![0u8]);
        let mut w = enc.write_header().unwrap();
        w.write_chunk(
            png::chunk::ChunkType(*b"arSk"),
            br#"{"format":2,"epitaph":"Foreign"}"#,
        )
        .unwrap();
        w.write_image_data(&px).unwrap();
    }
    let decoded = Skin::from_png(&png_bytes).unwrap();
    assert_eq!(decoded.epitaph, "Foreign");
    for (i, &color) in foreign.iter().take(7).enumerate() {
        assert_eq!(decoded.hat[i], CUSTOM_SLOT_START + i as u8);
        assert_eq!(decoded.custom[i], color);
    }
    // 8th foreign colour snapped to custom slot 7 (index 31).
    assert_eq!(decoded.hat[7], CUSTOM_SLOT_START + 6);
    // 9th matched CURATED_PALETTE[0] -> index 1.
    assert_eq!(decoded.hat[8], 1);
}

#[test]
fn tombstone_mask_is_row_major_msb_first() {
    let m = skin().tombstone_mask();
    // Row 0 is 12 opaque pixels: byte 0 = 0xFF, the high nibble of byte 1 = 0xF.
    assert_eq!(m.0[0], 0xFF);
    assert_eq!(m.0[1] >> 4, 0xF);
    // Row 1 (bits 12..24): opaque at x 0 (bit 12) and x 11 (bit 23).
    assert_eq!(m.0[1] & 0x0F, 0b1000);
    assert_eq!(m.0[2], 0b0000_0001);
    let mut blank = skin();
    blank.tombstone.fill(0);
    assert_eq!(blank.tombstone_mask(), TombstoneMask([0; 21]));
    blank.tombstone.fill(1);
    assert_eq!(blank.tombstone_mask(), TombstoneMask::SOLID);
}

#[test]
fn core_fill_must_be_forty_percent() {
    assert_eq!(skin().validate(), Ok(()));
    let mut s = skin();
    s.robe.fill(0);
    s.hat.fill(0);
    assert_eq!(s.validate(), Err(SkinRule::TooTransparent { opaque: 0 }));
    assert_eq!(
        SkinRule::TooTransparent { opaque: 0 }.ui_id(),
        "err.wardrobe.too_transparent"
    );
    // Fill core pixels one at a time through the hat (rows 6..10 of the core lie in the hat).
    // Core = composite x 4..12, y 6..18. Hat covers y 0..10, robe (at 2,8) covers y 8..20.
    let mut s = skin();
    s.hat.fill(0);
    s.robe.fill(0);
    let mut n = 0;
    'fill: for y in 6..18u8 {
        for x in 4..12u8 {
            if n == CORE_MIN_OPAQUE - 1 {
                break 'fill;
            }
            if y < 10 {
                s.hat[usize::from(y) * 16 + usize::from(x)] = 1;
            } else {
                s.robe[usize::from(y - 8) * 12 + usize::from(x - 2)] = 25;
            }
            n += 1;
        }
    }
    assert_eq!(s.validate(), Err(SkinRule::TooTransparent { opaque: 38 }));
    // Pixels outside the core do not count.
    s.hat[0] = 1;
    s.robe[0] = 31;
    assert!(s.validate().is_err());
    s.robe[(17 - 8) * 12 + (11 - 2)] = 31;
    assert_eq!(s.validate(), Ok(()));
    assert_eq!(s.core_opaque(), 39);
}

#[test]
fn malformed_skins_and_old_share_codes_are_refused() {
    // Epitaph length (32 chars ok, 33 rejected) & control chars rejected.
    let mut s = skin();
    s.epitaph = "x".repeat(33);
    assert_eq!(s.to_canonical(), Err(SkinCodecError::Malformed));
    s.epitaph = "é".repeat(32);
    assert!(s.to_canonical().is_ok(), "32 chars, not 32 bytes");
    for bad_ep in [
        "line\nbreak",
        "cr\rhere",
        "tab\there",
        "nul\0byte",
        "del\x7f",
        "c1\u{0085}",
    ] {
        s.epitaph = bad_ep.into();
        assert_eq!(
            s.to_canonical(),
            Err(SkinCodecError::Malformed),
            "{bad_ep:?}"
        );
    }
    assert_eq!(
        sanitize_epitaph(&format!("a\nb\tc{}", "é".repeat(40))),
        format!("abc{}", "é".repeat(29))
    );

    // Every invalid pixel index 32..=255 rejected on encode and wire decode.
    for bad in 32..=255u8 {
        let mut s = skin();
        s.hat[0] = bad;
        assert_eq!(
            s.to_canonical(),
            Err(SkinCodecError::Malformed),
            "hat={bad}"
        );
        let mut wire = vec![SKIN_FORMAT];
        wire.extend(
            postcard::to_allocvec(&(
                [
                    s.hat.as_slice(),
                    s.robe.as_slice(),
                    s.focus.as_slice(),
                    s.tombstone.as_slice(),
                ],
                s.custom,
                s.epitaph.as_str(),
            ))
            .unwrap(),
        );
        assert_eq!(
            Skin::from_canonical(&wire),
            Err(SkinCodecError::Malformed),
            "wire hat={bad}"
        );
    }

    // Dimension mismatch (short and long) rejected on encode and wire decode.
    for slot in Slot::ALL {
        let mut short = skin();
        short.slot_mut(slot).pop();
        assert_eq!(short.to_canonical(), Err(SkinCodecError::Malformed));
        let mut short_wire = vec![SKIN_FORMAT];
        short_wire.extend(
            postcard::to_allocvec(&(short.layers(), short.custom, short.epitaph.as_str())).unwrap(),
        );
        assert_eq!(
            Skin::from_canonical(&short_wire),
            Err(SkinCodecError::Malformed)
        );

        let mut long = skin();
        long.slot_mut(slot).push(0);
        assert_eq!(long.to_canonical(), Err(SkinCodecError::Malformed));
    }

    // Trailing postcard bytes, wrong format bytes, oversized blob, truncations & bit flips.
    let canon = skin().to_canonical().unwrap();
    let mut trailing = canon.clone();
    trailing.push(0);
    assert_eq!(
        Skin::from_canonical(&trailing),
        Err(SkinCodecError::Malformed)
    );
    for bad_fmt in [0u8, 1, 3, 255] {
        let mut format = canon.clone();
        format[0] = bad_fmt;
        assert_eq!(
            Skin::from_canonical(&format),
            Err(SkinCodecError::Malformed),
            "format={bad_fmt}"
        );
    }
    assert_eq!(
        Skin::from_canonical(&vec![SKIN_FORMAT; SKIN_BLOB_MAX + 1]),
        Err(SkinCodecError::Malformed)
    );
    assert_eq!(Skin::from_canonical(&[]), Err(SkinCodecError::Malformed));

    // Share codes: refuse old bs* prefixes (OldCode) and unprefixed/wrong-prefix/bad-hex (Malformed).
    for old in [
        encode_hex_share_code("bss1", &canon),
        encode_hex_share_code("bss2", &canon),
        "BSS1.001122".into(),
        "bsl1.deadbeef".into(),
        "bsb1.00".into(),
        "bsp1-invite-xyz".into(),
    ] {
        assert_eq!(
            Skin::from_share_code(&old),
            Err(SkinCodecError::OldCode),
            "{old}"
        );
    }
    let legacy_b64 = base64::Engine::encode(
        &base64::engine::general_purpose::URL_SAFE_NO_PAD,
        deflate(&canon),
    );
    for bad_code in [
        "",
        "AAAA",
        &legacy_b64,
        &encode_hex_share_code("ars1", &canon),
        &encode_hex_share_code("arl1", &canon),
        "ars2.",
        "ars2.0",
        "ars2.zz",
        &format!("ars2.{}", "00".repeat(SKIN_BLOB_MAX + 1)),
    ] {
        assert_eq!(
            Skin::from_share_code(bad_code),
            Err(SkinCodecError::Malformed),
            "{bad_code}"
        );
    }
    assert_eq!(
        SkinCodecError::Malformed.ui_id(),
        "err.wardrobe.import_failed"
    );
    assert_eq!(
        SkinCodecError::OldCode.ui_id(),
        "err.wardrobe.import_failed"
    );
    for i in 0..canon.len() {
        let _ = Skin::from_canonical(&canon[..i]);
        let mut flipped = canon.clone();
        flipped[i] ^= 0x5A;
        let _ = Skin::from_canonical(&flipped);
    }
}

#[test]
fn pixel_grid_public_api_item_16x16_smoke_test() {
    let mut item = PixelGrid::blank(16, 16).unwrap();
    for i in 0..16u16 {
        item.set(
            i,
            i,
            if i < 12 {
                (i as u8) + 1
            } else {
                25 + (i as u8 - 12)
            },
        )
        .unwrap();
    }
    assert_eq!(item.validate_min_opaque(16), Ok(16));
    let raw = item.to_postcard(512).unwrap();
    assert_eq!(PixelGrid::from_postcard(&raw, 16, 16, 512).unwrap(), item);
    assert_eq!(
        PixelGrid::from_postcard(&raw, 16, 15, 512),
        Err(PixelError::BadDimensions { w: 16, h: 16 })
    );
}

// ------------------------------------------------------------------------------------- spellbook

#[test]
fn shipped_spellbooks_round_trip_through_share_codes() {
    let set = load(&builtin::files()).unwrap();
    let t = compile(&set).unwrap();
    for (book, _) in crate::starter::books(&t).unwrap() {
        let bytes = crate::spellbook_bytes(&book);
        assert_eq!(bytes[0], crate::SPELLBOOK_FORMAT);
        assert_eq!(crate::spellbook_from_bytes(&bytes, &t), Ok(book.clone()));

        let code = spellbook_code(&book);
        assert!(code.starts_with("arb2."), "{}: {code}", book.name);
        assert!(
            code.len() <= crate::share::SPELLBOOK_CODE_MAX,
            "{}: {} chars",
            book.name,
            code.len()
        );
        assert!(
            code["arb2.".len()..]
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        );
        assert_eq!(decode_spellbook_code(&code, &t), Ok(book.clone()));
        // Whitespace and case-insensitivity are accepted.
        let spaced = format!("  {}\n  ", code.to_ascii_uppercase());
        assert_eq!(decode_spellbook_code(&spaced, &t), Ok(book));
    }
}

#[test]
fn share_codes_upgrade_retired_openers_without_moving_light_final_spells() {
    let t = tables();
    // Both storage arrays carry the same seven slots through the public share codec.
    let mut mixed = t.default_spellbook.clone();
    mixed.ultimates[1] = mixed.spells[0].clone();
    mixed.spells[0] = SpellRef(vec![ModuleRef {
        module: t.modules.iter().position(|m| m.id == "meteor_orb").unwrap() as u8,
        material: None,
    }]);
    let decoded = decode_spellbook_code(&spellbook_code(&mixed), &t).unwrap();
    mixed.spells[0] = crate::starter::recipe(&t, 0, "ball explosive size_up power_up").unwrap();
    assert_eq!(decoded, mixed);
    let costs = sim::validate_spellbook(&t, &decoded).unwrap();
    // The last slot retains its paid recovery level. Its six points of
    // other ingredients yield five seconds before reduction, 1.2s after.
    assert_eq!((costs[0].pts, costs[6].pts), (9, 6));
    assert_eq!(sim::spell_cooldown_ticks(&t, &decoded.ultimates[1].0), 72);
}

#[test]
fn bad_spellbook_codes_are_refused() {
    let t = tables();
    let mut book = t.default_spellbook.clone();
    assert_eq!(
        decode_spellbook_code("", &t),
        Err(SpellbookCodeError::Malformed)
    );
    assert_eq!(
        decode_spellbook_code("not a code!", &t),
        Err(SpellbookCodeError::Malformed)
    );
    assert_eq!(
        decode_spellbook_code("arb2.", &t),
        Err(SpellbookCodeError::Malformed)
    );
    assert_eq!(
        decode_spellbook_code(&format!("arb2.{}", "00".repeat(5000)), &t),
        Err(SpellbookCodeError::Malformed)
    );
    // Legacy spellbook prefixes (`bsb1.`, `bsb2.`, etc.) are refused as OldFormat.
    for old in ["bsb1.00ff", "BSB1.deadbeef", "bsb2.0200", " bsb99. "] {
        let err = decode_spellbook_code(old, &t).unwrap_err();
        assert_eq!(err, SpellbookCodeError::OldFormat, "{old}");
        assert_eq!(err.ui_id(), "err.import.old_spellbook");
    }
    let code = spellbook_code(&book);
    assert_eq!(
        decode_spellbook_code(&code[..code.len() - 3], &t),
        Err(SpellbookCodeError::Malformed)
    );
    // Trailing bytes and wrong format byte are refused.
    let mut trailing = crate::spellbook_bytes(&book);
    trailing.push(0);
    assert_eq!(
        crate::spellbook_from_bytes(&trailing, &t),
        Err(SpellbookCodeError::Malformed)
    );
    let mut wrong_fmt = crate::spellbook_bytes(&book);
    wrong_fmt[0] = 1;
    assert_eq!(
        crate::spellbook_from_bytes(&wrong_fmt, &t),
        Err(SpellbookCodeError::Malformed)
    );
    wrong_fmt[0] = 3;
    assert_eq!(
        crate::spellbook_from_bytes(&wrong_fmt, &t),
        Err(SpellbookCodeError::Malformed)
    );
    book.name = "x".repeat(21);
    assert_eq!(
        decode_spellbook_code(&spellbook_code(&book), &t),
        Err(SpellbookCodeError::Malformed)
    );
    let mut over = t.default_spellbook.clone();
    over.spells[0] = SpellRef(vec![ModuleRef {
        module: 200,
        material: None,
    }]);
    assert!(matches!(
        decode_spellbook_code(&spellbook_code(&over), &t),
        Err(SpellbookCodeError::Invalid(_))
    ));
    assert_eq!(
        SpellbookCodeError::Malformed.ui_id(),
        "err.import.invalid_spellbook"
    );
}

// --------------------------------------------------------------------------------------- resolve

fn seats(books: [Spellbook; 2]) -> Vec<LocalSeat> {
    let [a, b] = books;
    vec![
        LocalSeat {
            team: TeamId(0),
            spellbook: a,
            skin: Some(skin()),
        },
        LocalSeat {
            team: TeamId(1),
            spellbook: b,
            skin: None,
        },
    ]
}

fn invalid_book(t: &Tables) -> Spellbook {
    let mut b = t.default_spellbook.clone();
    b.name = "Cheater".into();
    b.spells[1] = SpellRef(vec![sim::ModuleRef {
        module: u8::MAX,
        material: None,
    }]);
    b
}

#[test]
fn resolve_builds_the_match_init() {
    let t = tables();
    let volta = crate::starter::books(&t)
        .unwrap()
        .into_iter()
        .find(|(b, _)| b.name == "Volta")
        .unwrap()
        .0;
    let level = arena();
    let (start, blobs) = local_start(
        42,
        MatchConfig::duel(),
        &level,
        &seats([volta.clone(), volta.clone()]),
    )
    .unwrap();
    assert_eq!(blobs.len(), 2, "level and one skin");
    let init = resolve(&start, &blobs, &t).unwrap();
    assert_eq!(init.seed, 42);
    assert_eq!(init.config, MatchConfig::duel());
    assert_eq!(init.level, level.to_sim());
    assert_eq!(init.level.spawns, [(100, 199), (412, 199)]);
    assert_eq!(init.seats.len(), 2);
    assert_eq!(init.seats[0].spellbook, volta, "a valid book is kept");
    assert_eq!(init.seats[0].tombstone, skin().tombstone_mask());
    assert_eq!(init.seats[1].tombstone, TombstoneMask::SOLID);
    assert_eq!(init.seats[1].team, TeamId(1));
    assert!(init.seats.iter().all(|s| s.artificers == 1));
    // The sim accepts it.
    assert!(sim::Sim::new(std::sync::Arc::new(t), &init).is_ok());
}

#[test]
fn resolve_is_deterministic_and_substitutes_invalid_books_identically() {
    let t = tables();
    let level = arena();
    let bad = invalid_book(&t);
    let build = || {
        let (start, blobs) = local_start(
            9,
            MatchConfig::duel(),
            &level,
            &seats([bad.clone(), bad.clone()]),
        )
        .unwrap();
        (start, blobs)
    };
    // Two "peers" build their inputs independently and get identical starts and inits.
    let (s1, b1) = build();
    let (s2, b2) = build();
    assert_eq!(s1, s2);
    assert_eq!(b1, b2);
    let i1 = resolve(&s1, &b1, &t).unwrap();
    let i2 = resolve(&s2, &b2, &t.clone()).unwrap();
    assert_eq!(i1, i2);
    assert_eq!(
        postcard::to_allocvec(&i1).unwrap(),
        postcard::to_allocvec(&i2).unwrap()
    );
    for seat in &i1.seats {
        assert_eq!(seat.spellbook, t.default_spellbook);
    }
    // The logged start still carries the book as chosen (replays show what was picked).
    assert_eq!(s1.seats[0].spellbook, bad);
}

#[test]
fn resolve_reports_missing_mismatched_and_corrupt_blobs() {
    let t = tables();
    let (start, blobs) = local_start(
        1,
        MatchConfig::duel(),
        &arena(),
        &seats([t.default_spellbook.clone(), t.default_spellbook.clone()]),
    )
    .unwrap();
    assert_eq!(
        resolve(&start, &Blobs::new(), &t),
        Err(ResolveError::MissingBlob(start.level))
    );
    let mut tampered = blobs.clone();
    tampered.get_mut(&start.level).unwrap().push(0);
    assert_eq!(
        resolve(&start, &tampered, &t),
        Err(ResolveError::HashMismatch(start.level))
    );
    // A blob that hashes correctly but is not a level.
    let junk = b"junk".to_vec();
    let mut s = start.clone();
    s.level = BlobHash::of(&junk);
    let only_junk = Blobs::from([(s.level, junk)]);
    assert_eq!(
        resolve(&s, &only_junk, &t),
        Err(ResolveError::CorruptLevel(LevelCodecError::Malformed))
    );
    // Skin blobs are cosmetic: resolve does not need them.
    let level_only = Blobs::from([(start.level, blobs[&start.level].clone())]);
    assert!(resolve(&start, &level_only, &t).is_ok());
}

#[test]
fn resolve_rejects_bad_levels_and_seats() {
    let t = tables();
    let book = t.default_spellbook.clone();
    let run = |level: &LevelData, seats: Vec<LocalSeat>, cfg: MatchConfig| {
        let (start, blobs) = local_start(1, cfg, level, &seats).unwrap();
        resolve(&start, &blobs, &t)
    };
    let two = || seats([book.clone(), book.clone()]);

    let mut blocked = arena();
    paint(&mut blocked, 90, 190, 110, 199, BEDROCK);
    let mut empty = arena();
    paint(&mut empty, 0, 201, 512, 288, AIR);
    assert_eq!(
        run(&blocked, two(), MatchConfig::duel()),
        Err(ResolveError::InvalidLevel(vec![LevelRule::SpawnClearance]))
    );
    assert_eq!(
        run(&empty, two(), MatchConfig::duel()),
        Err(ResolveError::InvalidLevel(vec![LevelRule::TerrainDensity]))
    );
    let mut alien = arena();
    paint(&mut alien, 0, 287, 1, 288, 63);
    assert_eq!(
        run(&alien, two(), MatchConfig::duel()),
        Err(ResolveError::UnknownMaterial(63))
    );

    // Squad with two seats: 2 artificers each = 4 > 2 spawns.
    let mut squad = MatchConfig::duel();
    squad.mode = sim::MatchMode::Squad;
    assert_eq!(run(&arena(), two(), squad), Err(ResolveError::BadSeats));
    assert_eq!(
        run(&arena(), Vec::new(), MatchConfig::duel()),
        Err(ResolveError::BadSeats)
    );
    // A hand-built start with a zero-artificer seat.
    let (mut start, blobs) = local_start(1, MatchConfig::duel(), &arena(), &two()).unwrap();
    start.seats[1].artificers = 0;
    assert_eq!(resolve(&start, &blobs, &t), Err(ResolveError::BadSeats));

    let mut broken = t.clone();
    broken.default_spellbook.spells[0] = SpellRef(vec![sim::ModuleRef {
        module: u8::MAX,
        material: None,
    }]);
    let (start, blobs) = local_start(1, MatchConfig::duel(), &arena(), &two()).unwrap();
    assert_eq!(
        resolve(&start, &blobs, &broken),
        Err(ResolveError::BadDefaultSpellbook)
    );
}
