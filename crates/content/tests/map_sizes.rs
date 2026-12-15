//! Map-0 permanent test suite: S/M/L & custom map bounds, alignment, aspect ratio,
//! cell-count tier classifier, mobile advisory, open-session cap, PNG/blob/share-code round-trip,
//! crisp error variants, and full `Sim` invariant checks (INV-3/4/5/6/8) across XS/S/M/L/Wide/Tall.

use std::sync::Arc;

use content::level::{
    CLEAR_H, LEVEL_ALIGN, LEVEL_CODE_PREFIX, LEVEL_FORMAT, LEVEL_MAX_H, LEVEL_MAX_W, LEVEL_MIN_H,
    LEVEL_MIN_W, LevelCodecError, LevelData, LevelMeta, LevelTheme, MAP_SIZE_LARGE,
    MAP_SIZE_MEDIUM, MAP_SIZE_SMALL, MAP_TIER_MEDIUM_MAX_CELLS, MAP_TIER_SMALL_MAX_CELLS,
    MOBILE_SOFT_ADVISORY_THRESHOLD_CELLS, MapSizeError, MapSizePreset, MapSizeTier,
    MobileMapAdvisory, OPEN_SESSION_MAX_CELLS, SuddenDeathDefault, WindProfile, fits_open_session,
    is_aligned_map_size, is_valid_map_aspect, map_cells, validate_map_dimensions,
};
use content::{LocalSeat, Tables, builtin, compile, level_palette, load, local_start, resolve};
use sim::{Act, BlobHash, MatId, MatchConfig, Needs, Sim, TeamId, TickInput};

const AIR: u8 = 0;
const BEDROCK: u8 = 1;
const STONE: u8 = 2;
const WOOD: u8 = 4;
const GUNPOWDER: u8 = 10;
const WATER: u8 = 15;
const OIL: u8 = 16;

fn tables_and_palette() -> (Arc<Tables>, Vec<[u8; 3]>) {
    let set = load(&builtin::files()).expect("content loads");
    let tables = compile(&set).expect("content compiles");
    let palette = level_palette(&set);
    (Arc::new(tables), palette)
}

/// Builds a valid, playable level of dimensions `(w, h)` with ~35% Stone/Bedrock terrain,
/// reactive Water/Oil/Gunpowder/Wood pockets, and 2 spawns with guaranteed 16×22 Air clearance
/// and safe Stone footing.
fn valid_sized_level(w: u16, h: u16, title: &str) -> LevelData {
    let (wu, hu) = (usize::from(w), usize::from(h));
    let mut cells = vec![MatId(AIR); wu * hu];
    let floor_y = (u32::from(h) * 65 / 100) as usize;
    for y in floor_y..hu {
        for x in 0..wu {
            let m = if y >= hu - 3 || x < 2 || x >= wu - 2 {
                BEDROCK
            } else {
                STONE
            };
            cells[y * wu + x] = MatId(m);
        }
    }
    // Add a small Wood shelf + Gunpowder + Water/Oil basin in the middle, away from spawns.
    let mid_x = wu / 2;
    let shelf_y = floor_y.saturating_sub(24).max(16);
    for x in mid_x.saturating_sub(24)..(mid_x + 24).min(wu - 4) {
        cells[shelf_y * wu + x] = MatId(WOOD);
        cells[(shelf_y + 1) * wu + x] = MatId(WOOD);
    }
    for y in (floor_y - 6)..floor_y {
        for x in mid_x.saturating_sub(16)..(mid_x + 16).min(wu - 4) {
            cells[y * wu + x] = if y < floor_y - 3 {
                MatId(OIL)
            } else {
                MatId(WATER)
            };
        }
    }
    for x in mid_x.saturating_sub(4)..(mid_x + 4).min(wu - 4) {
        cells[(shelf_y - 1) * wu + x] = MatId(GUNPOWDER);
    }

    let spawn_y = (floor_y - 1) as u16;
    let sx0 = (u32::from(w) * 20 / 100).max(16) as u16;
    let sx1 = (u32::from(w) * 80 / 100).min(u32::from(w) - 16) as u16;
    for sx in [sx0, sx1] {
        let clear_top = spawn_y.saturating_sub(CLEAR_H);
        for y in clear_top..=spawn_y {
            for x in sx.saturating_sub(9)..=(sx + 9).min(w - 3) {
                cells[usize::from(y) * wu + usize::from(x)] = MatId(AIR);
            }
        }
        for x in sx.saturating_sub(5)..=(sx + 5).min(w - 3) {
            cells[usize::from(spawn_y + 1) * wu + usize::from(x)] = MatId(STONE);
        }
    }

    LevelData {
        meta: LevelMeta {
            format: LEVEL_FORMAT,
            title: title.into(),
            author: "map0-tests".into(),
            theme: LevelTheme::CopperFoundry,
            gravity_pct: 100,
            wind_profile: WindProfile::Calm,
            sudden_death: SuddenDeathDefault::LavaTide,
            spawns: vec![[sx0, spawn_y], [sx1, spawn_y]],
        },
        w,
        h,
        cells,
    }
}

/// Encodes an arbitrary `(w, h)` indexed PNG with a valid `arLv` metadata chunk (used to test
/// rejection of out-of-bounds, misaligned, and bad-aspect PNGs).
fn encode_raw_png(w: u32, h: u32, meta: &LevelMeta) -> Vec<u8> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, w, h);
        enc.set_color(png::ColorType::Indexed);
        enc.set_depth(png::BitDepth::Eight);
        enc.set_palette(vec![0u8; 3 * 4]);
        enc.set_trns(vec![0u8]);
        let mut writer = enc.write_header().expect("header");
        writer
            .write_chunk(
                png::chunk::ChunkType(*b"arLv"),
                &serde_json::to_vec(meta).expect("meta"),
            )
            .expect("chunk");
        let px = vec![0u8; (w as usize) * (h as usize)];
        writer.write_image_data(&px).expect("data");
    }
    out
}

/// Encodes an arbitrary `(w, h)` LevelBlob wire payload directly (bypassing `to_blob` checks).
fn encode_raw_blob(meta: &LevelMeta, w: u16, h: u16) -> Vec<u8> {
    let n = u32::from(w) * u32::from(h);
    let runs: Vec<(u8, u32)> = if n == 0 { Vec::new() } else { vec![(0u8, n)] };
    let raw = postcard::to_allocvec(&(meta, w, h, runs)).expect("postcard");
    miniz_oxide::deflate::compress_to_vec(&raw, 6)
}

#[test]
fn presets_tiers_mobile_advisory_and_open_session_cap_match_locked_rulings() {
    assert_eq!((LEVEL_MIN_W, LEVEL_MIN_H), (256, 160));
    assert_eq!((LEVEL_MAX_W, LEVEL_MAX_H), (1024, 576));
    assert_eq!(LEVEL_ALIGN, 32);
    assert_eq!(MAP_SIZE_SMALL, (512, 288));
    assert_eq!(MAP_SIZE_MEDIUM, (768, 432));
    assert_eq!(MAP_SIZE_LARGE, (1024, 576));
    assert_eq!(MAP_TIER_SMALL_MAX_CELLS, 200_000);
    assert_eq!(MAP_TIER_MEDIUM_MAX_CELLS, 400_000);
    assert_eq!(MOBILE_SOFT_ADVISORY_THRESHOLD_CELLS, 250_000);
    assert_eq!(OPEN_SESSION_MAX_CELLS, 768 * 432);
    assert_eq!(OPEN_SESSION_MAX_CELLS, 331_776);

    assert_eq!(MapSizePreset::Small.dims(), (512, 288));
    assert_eq!(MapSizePreset::Medium.dims(), (768, 432));
    assert_eq!(MapSizePreset::Large.dims(), (1024, 576));
    assert_eq!(
        MapSizePreset::from_dims(512, 288),
        Some(MapSizePreset::Small)
    );
    assert_eq!(
        MapSizePreset::from_dims(768, 432),
        Some(MapSizePreset::Medium)
    );
    assert_eq!(
        MapSizePreset::from_dims(1024, 576),
        Some(MapSizePreset::Large)
    );
    assert_eq!(MapSizePreset::from_dims(256, 160), None);
    assert_eq!(MapSizePreset::from_dims(1024, 256), None);

    // Exact boundary transitions for cell-count tiers and mobile advisories.
    assert_eq!(MapSizeTier::of_cells(200_000), MapSizeTier::Small);
    assert_eq!(MapSizeTier::of_cells(200_001), MapSizeTier::Medium);
    assert_eq!(MapSizeTier::of_cells(400_000), MapSizeTier::Medium);
    assert_eq!(MapSizeTier::of_cells(400_001), MapSizeTier::Large);
    assert_eq!(MapSizeTier::of_cells(589_824), MapSizeTier::Large);

    assert_eq!(
        MobileMapAdvisory::of_cells(200_000),
        MobileMapAdvisory::None
    );
    assert_eq!(
        MobileMapAdvisory::of_cells(250_000),
        MobileMapAdvisory::None
    );
    assert_eq!(
        MobileMapAdvisory::of_cells(250_001),
        MobileMapAdvisory::Soft
    );
    assert_eq!(
        MobileMapAdvisory::of_cells(400_000),
        MobileMapAdvisory::Soft
    );
    assert_eq!(
        MobileMapAdvisory::of_cells(400_001),
        MobileMapAdvisory::Strong
    );
    assert!(MobileMapAdvisory::None.message().is_none());
    assert!(MobileMapAdvisory::Soft.message().is_some());
    assert!(MobileMapAdvisory::Strong.message().is_some());

    // Canonical & extreme 6 sizes + custom examples.
    let cases = [
        (
            256,
            160,
            None,
            MapSizeTier::Small,
            MobileMapAdvisory::None,
            true,
        ),
        (
            256,
            512,
            None,
            MapSizeTier::Small,
            MobileMapAdvisory::None,
            true,
        ),
        (
            512,
            288,
            Some(MapSizePreset::Small),
            MapSizeTier::Small,
            MobileMapAdvisory::None,
            true,
        ),
        (
            640,
            352,
            None,
            MapSizeTier::Medium,
            MobileMapAdvisory::None,
            true,
        ),
        (
            1024,
            256,
            None,
            MapSizeTier::Medium,
            MobileMapAdvisory::Soft,
            true,
        ),
        (
            768,
            432,
            Some(MapSizePreset::Medium),
            MapSizeTier::Medium,
            MobileMapAdvisory::Soft,
            true,
        ),
        (
            768,
            448,
            None,
            MapSizeTier::Medium,
            MobileMapAdvisory::Soft,
            false,
        ),
        (
            1024,
            576,
            Some(MapSizePreset::Large),
            MapSizeTier::Large,
            MobileMapAdvisory::Strong,
            false,
        ),
    ];
    for (w, h, preset, tier, advisory, open_ok) in cases {
        assert_eq!(validate_map_dimensions(w, h), Ok(()), "{w}x{h}");
        assert_eq!(MapSizePreset::from_dims(w, h), preset, "{w}x{h}");
        assert_eq!(MapSizeTier::of_dims(w, h), tier, "{w}x{h}");
        assert_eq!(MobileMapAdvisory::of_dims(w, h), advisory, "{w}x{h}");
        assert_eq!(fits_open_session(w, h), open_ok, "{w}x{h}");
        assert_eq!(map_cells(w, h), u32::from(w) * u32::from(h));
    }
    // Invalid dimensions never pass fits_open_session even if cell count is tiny.
    assert!(!fits_open_session(64, 64));
    assert!(!fits_open_session(512, 300));
}

#[test]
fn valid_xs_s_m_l_wide_tall_round_trip_blob_share_code_png_and_resolve() {
    let (tables, palette) = tables_and_palette();
    let sizes = [
        ("XS", 256u16, 160u16),
        ("Tall", 256, 512),
        ("Small", 512, 288),
        ("Custom320", 320, 192),
        ("Wide", 1024, 256),
        ("Medium", 768, 432),
        ("Large", 1024, 576),
    ];

    for (label, w, h) in sizes {
        let level = valid_sized_level(w, h, &format!("{label} {w}x{h}"));
        assert_eq!(level.validate_dimensions(), Ok(()), "{label}");
        let report = level.validate(&tables);
        assert!(report.ok(), "{label}: {:?}", report.failures);

        // Canonical LevelBlob round-trip.
        let blob = level.to_blob().unwrap_or_else(|e| panic!("{label}: {e:?}"));
        assert_eq!(LevelData::from_blob(&blob).unwrap(), level, "{label} blob");
        assert_eq!(level.blob_hash().unwrap(), BlobHash::of(&blob));

        // arl1. share code round-trip.
        let code = level.to_share_code().unwrap();
        assert!(code.starts_with(&format!("{LEVEL_CODE_PREFIX}.")));
        assert_eq!(
            LevelData::from_share_code(&code).unwrap(),
            level,
            "{label} share code"
        );

        // Retired bsl1. prefix refused with OldCode even for valid M/L/Extreme blobs.
        let legacy = format!("bsl1.{}", code.trim_start_matches("arl1."));
        assert_eq!(
            LevelData::from_share_code(&legacy),
            Err(LevelCodecError::OldCode),
            "{label} bsl1"
        );

        // PNG cartridge round-trip.
        let png = level
            .to_png(&palette)
            .unwrap_or_else(|e| panic!("{label} to_png: {e:?}"));
        assert_eq!(LevelData::from_png(&png).unwrap(), level, "{label} png");

        // Full resolve + Sim::new boot check.
        let seats = vec![
            LocalSeat {
                team: TeamId(0),
                spellbook: tables.default_spellbook.clone(),
                skin: None,
            },
            LocalSeat {
                team: TeamId(1),
                spellbook: tables.default_spellbook.clone(),
                skin: None,
            },
        ];
        let (start, blobs) =
            local_start(17, MatchConfig::duel(), &level, &seats).expect("local_start");
        let init = resolve(&start, &blobs, &tables).expect("resolve");
        let sim = Sim::new(tables.clone(), &init).expect("Sim::new");
        assert_eq!(sim.size(), (w, h), "{label} sim.size");
    }
}

#[test]
fn invalid_bounds_alignment_and_aspect_fail_with_crisp_errors_across_all_codecs() {
    let (_, palette) = tables_and_palette();
    let base_meta = valid_sized_level(512, 288, "Probe").meta;

    // 1. Out of bounds (< 256×160 or > 1024×576).
    for (w, h) in [
        (0u16, 0u16),
        (64, 48),
        (224, 160),
        (256, 128),
        (1056, 576),
        (1024, 608),
    ] {
        let want = MapSizeError::OutOfBounds {
            w: u32::from(w),
            h: u32::from(h),
        };
        assert_eq!(validate_map_dimensions(w, h), Err(want), "{w}x{h}");
        let want_codec = LevelCodecError::from(want);
        let blob = encode_raw_blob(&base_meta, w, h);
        assert_eq!(LevelData::from_blob(&blob), Err(want_codec), "blob {w}x{h}");
        let code = format!(
            "{LEVEL_CODE_PREFIX}.{}",
            blob.iter().map(|b| format!("{b:02x}")).collect::<String>()
        );
        assert_eq!(
            LevelData::from_share_code(&code),
            Err(want_codec),
            "arl1 {w}x{h}"
        );
        let bad_level = LevelData {
            meta: base_meta.clone(),
            w,
            h,
            cells: vec![MatId(AIR); usize::from(w) * usize::from(h)],
        };
        assert_eq!(bad_level.to_blob(), Err(want_codec), "to_blob {w}x{h}");
        assert_eq!(
            bad_level.to_png(&palette),
            Err(want_codec),
            "to_png {w}x{h}"
        );
        if w > 0 && h > 0 {
            let png = encode_raw_png(u32::from(w), u32::from(h), &base_meta);
            assert_eq!(LevelData::from_png(&png), Err(want_codec), "png {w}x{h}");
        }
    }

    // 2. Misaligned (not 32-px aligned and not whitelisted 768×432).
    assert!(is_aligned_map_size(768, 432));
    for (w, h) in [
        (257u16, 160u16),
        (512, 300),
        (512, 432),
        (768, 400),
        (768, 464),
        (752, 432),
        (1008, 576),
    ] {
        assert!(!is_aligned_map_size(w, h), "{w}x{h}");
        let want = MapSizeError::BadAlignment { w, h };
        assert_eq!(validate_map_dimensions(w, h), Err(want), "{w}x{h}");
        let want_codec = LevelCodecError::from(want);
        let blob = encode_raw_blob(&base_meta, w, h);
        assert_eq!(LevelData::from_blob(&blob), Err(want_codec), "blob {w}x{h}");
        let png = encode_raw_png(u32::from(w), u32::from(h), &base_meta);
        assert_eq!(LevelData::from_png(&png), Err(want_codec), "png {w}x{h}");
    }

    // 3. Bad aspect ratio (outside 1:2..=4:1, i.e., `w * 2 < h` or `w > h * 4`).
    assert!(is_valid_map_aspect(1024, 256)); // exact 4:1
    assert!(is_valid_map_aspect(256, 512)); // exact 1:2
    for (w, h) in [
        (1024u16, 224u16), // 4.57:1
        (1024, 160),       // 6.4:1
        (800, 192),        // 4.17:1
        (256, 544),        // 1:2.125
        (256, 576),        // 1:2.25
    ] {
        assert!(!is_valid_map_aspect(w, h), "{w}x{h}");
        let want = MapSizeError::BadAspect { w, h };
        assert_eq!(validate_map_dimensions(w, h), Err(want), "{w}x{h}");
        let want_codec = LevelCodecError::from(want);
        let blob = encode_raw_blob(&base_meta, w, h);
        assert_eq!(LevelData::from_blob(&blob), Err(want_codec), "blob {w}x{h}");
        let png = encode_raw_png(u32::from(w), u32::from(h), &base_meta);
        assert_eq!(LevelData::from_png(&png), Err(want_codec), "png {w}x{h}");
    }
}

/// Full `Sim` invariant sweep (INV-3 snapshot/restore hash match, INV-4 `check_cells`,
/// INV-5/6/8 `check_actors`) on XS, S, M (`768×432`), L (`1024×576`), Wide (`1024×256`), and
/// Tall (`256×512`) under active combat with shipped spellbooks.
#[test]
fn all_six_map_sizes_keep_sim_invariants_under_combat() {
    let set = load(&builtin::files()).expect("content loads");
    let tables = Arc::new(compile(&set).expect("content compiles"));
    let books = content::spellbooks(&set, &tables).expect("spellbooks");
    let ignis = books
        .iter()
        .find(|b| b.name == "Ignis")
        .expect("Ignis")
        .clone();
    let geo = books
        .iter()
        .find(|b| b.name == "Geoclast")
        .expect("Geoclast")
        .clone();

    let sizes = [
        ("XS", 256u16, 160u16),
        ("Tall", 256, 512),
        ("Small", 512, 288),
        ("Wide", 1024, 256),
        ("Medium", 768, 432),
        ("Large", 1024, 576),
    ];

    for (label, w, h) in sizes {
        let level = valid_sized_level(w, h, &format!("Inv {label}"));
        let seats = vec![
            LocalSeat {
                team: TeamId(0),
                spellbook: ignis.clone(),
                skin: None,
            },
            LocalSeat {
                team: TeamId(1),
                spellbook: geo.clone(),
                skin: None,
            },
        ];
        let (start, blobs) =
            local_start(42, MatchConfig::duel(), &level, &seats).expect("local_start");
        let init = resolve(&start, &blobs, &tables).expect("resolve");
        let mut sim = Sim::new(tables.clone(), &init).expect("Sim::new");
        let mut ev = Vec::new();
        let mut casts = 0u32;

        for t in 0..360u32 {
            let input = match sim.needs() {
                Needs::Input(_) => {
                    let r = sim::rng::rng(42 ^ u64::from(w), t, 0, 0, 1);
                    let act = if t % 90 == 25 {
                        Some(Act::Cast {
                            slot: 1 + (r % 3) as u8,
                            power: 70,
                        })
                    } else if t % 90 == 55 {
                        Some(Act::EndTurn)
                    } else {
                        None
                    };
                    TickInput {
                        buttons: (r & 0x03) as u8,
                        aim: 10_000,
                        act,
                    }
                }
                Needs::Nothing | Needs::All => TickInput::default(),
                Needs::Finished(_) => break,
            };
            ev.clear();
            sim.tick(input, &mut ev);
            casts += ev
                .iter()
                .filter(|e| matches!(e, sim::SimEvent::Cast { .. }))
                .count() as u32;
            sim.check_cells()
                .unwrap_or_else(|v| panic!("{label} tick {t}: INV-4 {v:?}"));
            sim.check_actors()
                .unwrap_or_else(|v| panic!("{label} tick {t}: INV-5/6/8 {v}"));
            if t % 90 == 40 {
                let snap = sim.snapshot();
                let mut restored = Sim::restore(tables.clone(), &snap)
                    .unwrap_or_else(|e| panic!("{label} tick {t} restore: {e:?}"));
                assert_eq!(
                    restored.state_hash(),
                    sim.state_hash(),
                    "{label} tick {t}: INV-3 snapshot hash mismatch"
                );
            }
        }
        assert!(casts > 0, "{label}: expected at least one cast during run");
    }
}

#[test]
fn player_suggestion_uses_the_narrower_of_area_and_width() {
    use content::level::suggested_players;
    for (w, h, suits) in [
        (512, 288, (2, 4)),
        (768, 432, (4, 8)),
        (1024, 576, (7, 14)),
        (256, 512, (2, 3)),
        (256, 576, (2, 4)),
        (1024, 256, (3, 6)),
        (256, 160, (2, 2)),
        (0, 0, (2, 2)),
        (u16::MAX, u16::MAX, (127, 254)),
    ] {
        assert_eq!(suggested_players(w, h), suits, "{w}×{h}");
    }
    for w in (256..=1024).step_by(32) {
        for h in (160..=576).step_by(32) {
            if content::validate_map_dimensions(w, h).is_ok() {
                let (min, max) = suggested_players(w, h);
                assert!(2 <= min && min <= max && max <= 14);
                assert!(u16::from(max) * 64 <= w);
            }
        }
    }
}
