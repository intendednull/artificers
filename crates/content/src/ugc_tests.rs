//! Tests for the UGC codecs, validators and `resolve` (tech §3.6, §4.4; CD §4.2, §4.4).

use sim::{BlobHash, MatId, MatchConfig, ModuleRef, SpellRef, Spellbook, TeamId, TombstoneMask};

use crate::level::{
    LEVEL_FORMAT, LevelCodecError, LevelData, LevelFailure, LevelMeta, LevelRule, LevelTheme,
    SuddenDeathDefault, WindProfile,
};
use crate::share::{SpellbookCodeError, decode_spellbook_code, deflate, spellbook_code};
use crate::skin::{CORE_MIN_OPAQUE, Skin, SkinCodecError, SkinRule};
use crate::{
    Blobs, LocalSeat, ResolveError, Tables, builtin, compile, level_palette, load, local_start,
    resolve, spellbooks,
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
    assert_eq!(
        LevelData::from_share_code(&l.to_share_code().unwrap()).unwrap(),
        l
    );
    let palette = level_palette(&load(&builtin::files()).unwrap());
    let png = l.to_png(&palette).unwrap();
    assert_eq!(LevelData::from_png(&png).unwrap(), l);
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
    l.w = 4;
    l.h = 2;
    l.cells = [0, 2, 4, 15, 1, 1, 2, 3].map(MatId).to_vec();
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, 4, 2);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Four);
        enc.set_palette(vec![0u8; 16 * 3]);
        let mut w = enc.write_header().unwrap();
        w.write_chunk(
            png::chunk::ChunkType(*b"spLv"),
            &serde_json::to_vec(&l.meta).unwrap(),
        )
        .unwrap();
        w.write_image_data(&[0x02, 0x4F, 0x11, 0x23]).unwrap();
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
    let ok = wire(&m, 2, 2, &[(0, 2), (2, 2)], &[]);
    assert!(LevelData::from_blob(&ok).is_ok());
    let cases: [Case; 6] = [
        (&[(0, 2), (2, 2)], &[0], LevelCodecError::Malformed), // trailing byte
        (&[(0, 1), (0, 1), (2, 2)], &[], LevelCodecError::BadGrid), // runs not maximal
        (&[(0, 0), (2, 4)], &[], LevelCodecError::BadGrid),    // empty run
        (&[(0, 2), (2, 3)], &[], LevelCodecError::BadGrid),    // overruns the grid
        (&[(0, 2), (2, 1)], &[], LevelCodecError::BadGrid),    // short of the grid
        (&[(0, 2), (240, 2)], &[], LevelCodecError::BadIndex(240)), // reserved marker index
    ];
    for (runs, trailing, err) in cases {
        assert_eq!(
            LevelData::from_blob(&wire(&m, 2, 2, runs, trailing)),
            Err(err),
            "{runs:?}"
        );
    }
    assert_eq!(
        LevelData::from_blob(&wire(&m, 0, 2, &[], &[])),
        Err(LevelCodecError::BadGrid)
    );
    assert_eq!(
        LevelData::from_blob(&wire(&m, 1025, 1, &[(0, 1025)], &[])),
        Err(LevelCodecError::BadGrid)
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
    // A PNG without spLv, or with spLv that is not the metadata shape.
    let palette = vec![[0u8; 3]; 64];
    let png = arena().to_png(&palette).unwrap();
    let stripped = strip_chunk(&png, *b"spLv");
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
    assert_eq!(levels.len(), 2);
    for (id, l) in levels {
        assert_eq!((l.w, l.h), (512, 288), "{id}");
        assert!(l.validate(&t).ok(), "{id}");
        assert!((2..=4).contains(&l.meta.spawns.len()), "{id}");
        assert!(l.cells.iter().all(|m| t.mat(*m).is_some()), "{id}");
        assert!(
            l.to_blob().unwrap().len() < 20 * 1024,
            "{id}: blob within the 2–20 KB budget"
        );
    }
}

// ------------------------------------------------------------------------------------------ skin

fn skin() -> Skin {
    let mut palette = [[0u8; 3]; 16];
    for (i, c) in palette.iter_mut().enumerate() {
        *c = [i as u8 * 16, 40, 200 - i as u8 * 8];
    }
    let mut s = Skin::blank(palette);
    // Robe fully opaque (index 3): covers core rows 8..18, x 4..12 → 80 px.
    s.robe = vec![3; 144];
    s.hat[..32].fill(7);
    s.focus = (0..40).map(|i| (i % 16) as u8).collect();
    // Tombstone: a 1-px frame of index 9.
    for y in 0..14 {
        for x in 0..12 {
            if x == 0 || x == 11 || y == 0 || y == 13 {
                s.tombstone[y * 12 + x] = 9;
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
    assert!(canon.len() < 400, "~350 B: {}", canon.len());
    assert_eq!(Skin::from_canonical(&canon).unwrap(), s);
    assert_eq!(s.blob_hash().unwrap(), BlobHash::of(&canon));
    assert_eq!(
        Skin::from_share_code(&s.to_share_code().unwrap()).unwrap(),
        s
    );
    assert_eq!(Skin::from_png(&s.to_png().unwrap()).unwrap(), s);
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
                s.robe[usize::from(y - 8) * 12 + usize::from(x - 2)] = 1;
            }
            n += 1;
        }
    }
    assert_eq!(s.validate(), Err(SkinRule::TooTransparent { opaque: 38 }));
    // Pixels outside the core do not count.
    s.hat[0] = 1;
    s.robe[0] = 1;
    assert!(s.validate().is_err());
    s.robe[(17 - 8) * 12 + (11 - 2)] = 1;
    assert_eq!(s.validate(), Ok(()));
    assert_eq!(s.core_opaque(), 39);
}

#[test]
fn malformed_skins_are_refused() {
    let mut s = skin();
    s.epitaph = "x".repeat(33);
    assert_eq!(s.to_canonical(), Err(SkinCodecError::Malformed));
    s.epitaph = "é".repeat(32);
    assert!(s.to_canonical().is_ok(), "32 chars, not 32 bytes");
    s.epitaph = "line\nbreak".into();
    assert_eq!(s.to_canonical(), Err(SkinCodecError::Malformed));
    let mut s = skin();
    s.hat[0] = 16;
    assert_eq!(s.to_canonical(), Err(SkinCodecError::Malformed));
    let mut s = skin();
    s.focus.pop();
    assert_eq!(s.to_canonical(), Err(SkinCodecError::Malformed));

    let canon = skin().to_canonical().unwrap();
    let mut trailing = canon.clone();
    trailing.push(0);
    assert_eq!(
        Skin::from_canonical(&trailing),
        Err(SkinCodecError::Malformed)
    );
    let mut format = canon.clone();
    format[0] = 2;
    assert_eq!(
        Skin::from_canonical(&format),
        Err(SkinCodecError::Malformed)
    );
    assert_eq!(
        Skin::from_share_code("AAAA"),
        Err(SkinCodecError::Malformed)
    );
    assert_eq!(
        SkinCodecError::Malformed.ui_id(),
        "err.wardrobe.import_failed"
    );
    for i in 0..canon.len() {
        let _ = Skin::from_canonical(&canon[..i]);
    }
}

// ------------------------------------------------------------------------------------- spellbook

#[test]
fn shipped_spellbooks_round_trip_through_share_codes() {
    let set = load(&builtin::files()).unwrap();
    let t = compile(&set).unwrap();
    for book in spellbooks(&set, &t).unwrap() {
        let bytes = crate::spellbook_bytes(&book);
        assert_eq!(bytes[0], crate::SPELLBOOK_FORMAT);
        assert_eq!(crate::spellbook_from_bytes(&bytes, &t), Ok(book.clone()));

        let code = spellbook_code(&book);
        assert!(code.starts_with("rbb2."), "{}: {code}", book.name);
        assert!(code.len() < 300, "{}: {} chars", book.name, code.len());
        assert!(
            code["rbb2.".len()..]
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
        decode_spellbook_code("rbb2.", &t),
        Err(SpellbookCodeError::Malformed)
    );
    assert_eq!(
        decode_spellbook_code(&format!("rbb2.{}", "00".repeat(5000)), &t),
        Err(SpellbookCodeError::Malformed)
    );
    // Legacy Brimstroke spellbook prefixes (`bsb1.`, `bsb2.`, etc.) are refused as OldFormat.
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
    // An ultimate_only module placed in a standard slot is refused with Invalid.
    let mut ult_in_std = t.default_spellbook.clone();
    let apex_idx = t
        .modules
        .iter()
        .position(|m| m.ultimate_only && m.id == "meteor_orb")
        .expect("meteor_orb exists") as u8;
    ult_in_std.spells[0] = SpellRef(vec![ModuleRef {
        module: apex_idx,
        material: None,
    }]);
    assert!(matches!(
        decode_spellbook_code(&spellbook_code(&ult_in_std), &t),
        Err(SpellbookCodeError::Invalid(ref errs))
            if errs.contains(&sim::SpellbookError::UltimateOnlyInStandardSlot { slot: 0, pos: 0 })
    ));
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
    b.spells[1] = SpellRef(Vec::new());
    b
}

#[test]
fn resolve_builds_the_match_init() {
    let t = tables();
    let set = load(&builtin::files()).unwrap();
    let volta = spellbooks(&set, &t)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "Volta")
        .unwrap();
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
    broken.default_spellbook.spells[0] = SpellRef(Vec::new());
    let (start, blobs) = local_start(1, MatchConfig::duel(), &arena(), &two()).unwrap();
    assert_eq!(
        resolve(&start, &blobs, &broken),
        Err(ResolveError::BadDefaultSpellbook)
    );
}
