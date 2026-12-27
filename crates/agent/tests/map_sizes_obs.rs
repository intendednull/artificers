//! Map-0 observation scaling tests across arbitrary valid `W×H` maps (XS, S, M, L, Wide, Tall)
//! and tiny edge-case grids.

use std::sync::Arc;

use agent::MatchInfo;
use agent::obs::{COARSE_MAP_CELL_BUDGET, Detail, OBS_VERSION, map_scales, observe};
use sim::{
    Level, MatId, MatchConfig, MatchInit, SeatId, SeatInit, Sim, TeamId, TickInput, TombstoneMask,
    TurnPhase,
};

fn tables() -> Arc<sim::Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn mat_id(t: &sim::Tables, name: &str) -> MatId {
    MatId(
        t.materials
            .iter()
            .position(|m| m.name == name)
            .unwrap_or_else(|| panic!("missing material {name}")) as u8,
    )
}

/// Builds a duel on a `w × h` arena with artificers near the top-left and far bottom-right
/// corners plus a Lava hazard near the bottom-right corner, advanced to the first `Action` phase.
fn sized_duel(w: u16, h: u16) -> (Sim, MatchInfo) {
    let t = tables();
    let stone = mat_id(&t, "Stone");
    let lava = mat_id(&t, "Lava");
    let (wu, hu) = (usize::from(w), usize::from(h));
    let mut cells = vec![MatId::AIR; wu * hu];
    let floor_y = (hu * 78 / 100).min(hu.saturating_sub(12)).max(24);
    for y in floor_y..hu {
        for x in 0..wu {
            cells[y * wu + x] = stone;
        }
    }
    // Put a visible Lava pool near the far bottom-right edge (inside the grid, clear of W2).
    let lx0 = wu.saturating_sub(48).max(8);
    let lx1 = wu.saturating_sub(36).max(lx0 + 4).min(wu);
    for y in floor_y.saturating_sub(3)..floor_y {
        for x in lx0..lx1 {
            cells[y * wu + x] = lava;
        }
    }
    let sx0 = 24u16.min(w.saturating_sub(16));
    let sx1 = w.saturating_sub(20).max(sx0 + 16).min(w.saturating_sub(10));
    let sy = (floor_y - 1) as u16;
    let level = Level {
        piece_set: None,
        w,
        h,
        cells,
        spawns: vec![(sx0, sy), (sx1, sy)],
    };
    let init = MatchInit {
        seed: 19,
        config: MatchConfig::duel(),
        level,
        seats: vec![
            SeatInit {
                team: TeamId(0),
                artificers: 1,
                spellbook: t.default_spellbook.clone(),
                tombstone: TombstoneMask::SOLID,
            },
            SeatInit {
                team: TeamId(1),
                artificers: 1,
                spellbook: t.default_spellbook.clone(),
                tombstone: TombstoneMask::SOLID,
            },
        ],
    };
    let info = MatchInfo::from_init(&init);
    let mut sim = Sim::new(t, &init).expect("sim");
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action {
        sim.tick(TickInput::default(), &mut ev);
        ev.clear();
    }
    (sim, info)
}

#[test]
fn map_scales_preserves_small_and_bounds_every_valid_custom_size() {
    assert_eq!(OBS_VERSION, 6);
    assert_eq!(map_scales(256, 160), (8, 4));
    assert_eq!(map_scales(256, 512), (8, 4));
    assert_eq!(map_scales(512, 288), (8, 4));
    assert_eq!(map_scales(1024, 256), (12, 6));
    assert_eq!(map_scales(768, 432), (12, 6));
    assert_eq!(map_scales(1024, 576), (16, 8));

    // Exhaustive check across EVERY valid (w, h) pair permitted by Map-0.
    let mut valid_count = 0usize;
    let mut h_candidates: Vec<u16> = (content::LEVEL_MIN_H..=content::LEVEL_MAX_H)
        .step_by(usize::from(content::LEVEL_ALIGN))
        .collect();
    h_candidates.push(432);
    for w in
        (content::LEVEL_MIN_W..=content::LEVEL_MAX_W).step_by(usize::from(content::LEVEL_ALIGN))
    {
        for &h in &h_candidates {
            if content::validate_map_dimensions(w, h).is_err() {
                continue;
            }
            valid_count += 1;
            let (coarse, fine) = map_scales(w, h);
            assert!(coarse >= 8 && coarse.is_multiple_of(4), "{w}x{h}: {coarse}");
            assert_eq!(fine * 2, coarse, "{w}x{h}");
            let cols = u32::from(w.div_ceil(coarse));
            let rows = u32::from(h.div_ceil(coarse));
            assert!(
                cols * rows <= COARSE_MAP_CELL_BUDGET,
                "{w}x{h} scale {coarse} => {cols}x{rows} > {COARSE_MAP_CELL_BUDGET}"
            );
        }
    }
    assert!(valid_count > 100, "checked {valid_count} valid map sizes");
}

#[test]
fn observations_scale_cleanly_for_xs_s_m_l_wide_and_tall_within_token_targets() {
    let cases = [
        ("XS", 256u16, 160u16, 8u16, 4u16),
        ("Tall", 256, 512, 8, 4),
        ("Small", 512, 288, 8, 4),
        ("Wide", 1024, 256, 12, 6),
        ("Medium", 768, 432, 12, 6),
        ("Large", 1024, 576, 16, 8),
    ];

    for (label, w, h, want_coarse, want_fine) in cases {
        let (sim, info) = sized_duel(w, h);
        let events = vec!["T1 W1 to act".to_string()];

        for detail in [Detail::Brief, Detail::Standard, Detail::Full] {
            for seat in [SeatId(0), SeatId(1)] {
                let o1 = observe(&sim, &info, seat, detail, &events);
                let o2 = observe(&sim.clone(), &info, seat, detail, &events);
                assert_eq!(
                    o1.to_json(),
                    o2.to_json(),
                    "{label} {detail:?} deterministic"
                );
                assert_eq!(o1.v, OBS_VERSION);
                assert_eq!(o1.arena, [w, h], "{label} arena");
                let tokens = o1.approx_tokens();
                assert!(
                    tokens <= detail.token_target(),
                    "{label} ({w}x{h}) {detail:?} seat {:?}: ~{tokens} tokens > {}",
                    seat,
                    detail.token_target()
                );
            }
        }

        // Standard: coarse map + skyline + local cover full map (including far corner W2 & Lava).
        let std_obs = observe(&sim, &info, SeatId(0), Detail::Standard, &[]);
        let map = std_obs.map.expect("standard map");
        assert_eq!(map.scale, want_coarse, "{label} map scale");
        assert_eq!(
            map.rows.len(),
            usize::from(h.div_ceil(want_coarse)),
            "{label} map rows"
        );
        let want_cols = usize::from(w.div_ceil(want_coarse));
        assert!(
            map.rows.iter().all(|r| r.chars().count() == want_cols),
            "{label} map cols"
        );
        assert!(
            map.legend.contains_key("1") && map.legend.contains_key("2"),
            "{label}: both corner artificers must appear in coarse map legend: {:?}",
            map.legend
        );
        assert_eq!(
            std_obs.skyline_step,
            Some(want_coarse),
            "{label} skyline_step"
        );
        let sky = std_obs.skyline.expect("skyline");
        assert_eq!(sky.len(), want_cols, "{label} skyline len");
        assert!(
            sky.iter().all(|&y| y >= 0 && y <= i32::from(h)),
            "{label} skyline values in bounds"
        );

        let local = std_obs.local.expect("local map");
        assert_eq!(local.scale, 2);
        assert_eq!((local.rows.len(), local.rows[0].len()), (32, 48));
        assert!(local.origin[0] >= 0 && local.origin[0] + 96 <= i32::from(w));
        assert!(local.origin[1] >= 0 && local.origin[1] + 64 <= i32::from(h));

        // Hazard near bottom-right corner must be reported with in-bounds bbox.
        assert!(
            std_obs.hazards.iter().any(|hz| hz.mat == "Lava"
                && hz.bbox[2] < i32::from(w)
                && hz.bbox[3] < i32::from(h)),
            "{label}: Lava hazard near far corner missing or OOB: {:?}",
            std_obs.hazards
        );

        // Full: fine map at half scale covers the entire grid.
        let full_obs = observe(&sim, &info, SeatId(1), Detail::Full, &[]);
        let fine = full_obs.map_fine.expect("full map_fine");
        assert_eq!(fine.scale, want_fine, "{label} fine scale");
        assert_eq!(
            fine.rows.len(),
            usize::from(h.div_ceil(want_fine)),
            "{label} fine rows"
        );
        let want_fine_cols = usize::from(w.div_ceil(want_fine));
        assert!(
            fine.rows
                .iter()
                .all(|r| r.chars().count() == want_fine_cols),
            "{label} fine cols"
        );
        assert!(
            fine.legend.contains_key("1") && fine.legend.contains_key("2"),
            "{label}: both corner artificers must appear in fine map legend"
        );

        // Brief: omits map/skyline/local but still carries `arena: [w, h]`.
        let brief = observe(&sim, &info, SeatId(0), Detail::Brief, &[]);
        assert_eq!(brief.arena, [w, h]);
        assert!(
            brief.map.is_none()
                && brief.map_fine.is_none()
                && brief.local.is_none()
                && brief.skyline.is_none()
                && brief.skyline_step.is_none()
        );
    }
}

#[test]
fn tiny_synthetic_sim_observes_without_panicking() {
    // Even if a synthetic unit test constructs a Sim smaller than the 96×64 local window,
    // `observe`, `skyline`, and `glyph_map` never panic or index out of bounds.
    let (sim, info) = sized_duel(64, 48);
    let obs = observe(&sim, &info, SeatId(0), Detail::Full, &[]);
    assert_eq!(obs.arena, [64, 48]);
    let local = obs.local.expect("local");
    assert_eq!((local.rows.len(), local.rows[0].len()), (24, 32));
    assert_eq!(local.origin, [0, 0]);
    assert_eq!(agent::obs::skyline(&sim, 0).len(), 64);
    assert!(
        agent::obs::glyph_map(&sim, &sim.artificers(), sim::Px { x: 0, y: 0 }, 0, -1, -1)
            .rows
            .is_empty()
    );
}
