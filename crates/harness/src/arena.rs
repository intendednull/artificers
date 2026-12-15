//! Synthetic 512×288 arenas over [`Tables::phase1_stub`] for the INV-2 hash trail and
//! `artificers-cli bench` (tech §2.9). Deterministic in the seed; addresses materials by name.

use sim::rng::rng;
use sim::{Level, MatId, Tables};

/// What fills the air above the terrain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    /// Terrain, lakes, platforms and a sparse reactive rain band: the typical busy turn.
    Churn,
    /// Everything above the terrain ~65 % full of mixed loose matter: every chunk awake for
    /// hundreds of ticks (the worst case of tech §2.9).
    Flood,
}

impl Scene {
    pub fn parse(s: &str) -> Option<Scene> {
        match s {
            "churn" => Some(Scene::Churn),
            "flood" => Some(Scene::Flood),
            _ => None,
        }
    }
}

pub const W: u16 = 512;
pub const H: u16 = 288;

/// Parses a `Map-0` preset/extreme alias (`xs`, `s`, `m`, `l`, `wide`, `tall`) or `WxH` string,
/// validating against [`content::validate_map_dimensions`].
pub fn parse_size(s: &str) -> Option<(u16, u16)> {
    let lower = s.trim().to_ascii_lowercase();
    let dims = match lower.as_str() {
        "xs" => (content::LEVEL_MIN_W, content::LEVEL_MIN_H),
        "s" | "small" => content::MAP_SIZE_SMALL,
        "m" | "medium" => content::MAP_SIZE_MEDIUM,
        "l" | "large" => content::MAP_SIZE_LARGE,
        "wide" => (1024, 256),
        "tall" => (256, 512),
        _ => {
            let (ws, hs) = lower.split_once(['x', '×'])?;
            (ws.parse::<u16>().ok()?, hs.parse::<u16>().ok()?)
        }
    };
    content::validate_map_dimensions(dims.0, dims.1).ok()?;
    Some(dims)
}

fn id(t: &Tables, name: &str) -> MatId {
    t.materials
        .iter()
        .position(|m| m.name == name)
        .map_or(MatId::AIR, |i| MatId(i as u8))
}

/// Builds the arena. Missing material names fall back to `Air`, so this never panics on
/// other tables.
pub fn level(t: &Tables, seed: u64, scene: Scene) -> Level {
    let m = |n| id(t, n);
    let (bedrock, stone, dirt, wood, metal, ice, gunpowder) = (
        m("Bedrock"),
        m("Stone"),
        m("Dirt"),
        m("Wood"),
        m("Metal"),
        m("Ice"),
        m("Gunpowder"),
    );
    let (water, oil, acid, lava) = (m("Water"), m("Oil"), m("Acid"), m("Lava"));
    let loose = [
        (water, 30),
        (oil, 10),
        (acid, 6),
        (lava, 6),
        (gunpowder, 12),
        (m("Ember"), 6),
        (m("Smoke"), 10),
        (m("Steam"), 8),
        (m("Fire"), 8),
        (m("Electricity"), 4),
    ];
    let total: u32 = loose.iter().map(|(_, w)| w).sum();
    let pick = |r: u32| {
        let mut k = r % total;
        for (mat, w) in loose {
            if k < w {
                return mat;
            }
            k -= w;
        }
        MatId::AIR
    };

    let (w, h) = (usize::from(W), usize::from(H));
    let mut cells = vec![MatId::AIR; w * h];
    // Ground height: random knots every 32 columns, linearly interpolated.
    let knot = |k: u16| 170 + (rng(seed, 0, k, 0, 1) % 70) as u16;
    let ground = |x: u16| {
        let (k, f) = (x / 32, x % 32);
        (knot(k) * (32 - f) + knot(k + 1) * f) / 32
    };
    for y in 0..H {
        for x in 0..W {
            let i = usize::from(y) * w + usize::from(x);
            let g = ground(x);
            let r = rng(seed, 0, x, y, 2);
            cells[i] = if y >= H - 3 || !(2..W - 2).contains(&x) {
                bedrock
            } else if y >= g {
                if (x + 2 * y) % 61 < 2 {
                    metal
                } else if r.is_multiple_of(97) || (y > g + 20 && (x / 16 + y / 16) % 7 == 0) {
                    gunpowder
                } else if y < g + 8 {
                    dirt
                } else {
                    stone
                }
            } else if y >= 222 && x < 380 {
                // Lakes in the low ground: water, an oil film on top.
                if y < 226 { oil } else { water }
            } else if (380..440).contains(&x) && y + 6 >= g {
                lava
            } else if (y == 120 && ((60..160).contains(&x) || (300..380).contains(&x)))
                || (y == 121 && (60..160).contains(&x))
            {
                wood
            } else if y == 150 && (200..280).contains(&x) {
                metal
            } else if (y == 90 || y == 91) && (440..490).contains(&x) {
                ice
            } else {
                match scene {
                    Scene::Churn if (20..100).contains(&y) && r % 100 < 12 => pick(r >> 8),
                    Scene::Flood if y >= 8 && r % 100 < 65 => pick(r >> 8),
                    _ => MatId::AIR,
                }
            };
        }
    }
    Level {
        w: W,
        h: H,
        cells,
        spawns: vec![(100, 40), (400, 40)],
    }
}

/// Builds a validated, playable [`content::LevelData`] at arbitrary valid `Map-0` dimensions
/// (`256×160` .. `1024×576`, including `768×432`, `1024×256`, `256×512`).
///
/// Integer-only and deterministic in `(w, h, seed, scene)`. Guarantees 4 spawns with valid
/// 16×22 Air clearance and 8-px safe Stone footing, plus terrain density well inside 12–72%.
pub fn level_data_sized(
    t: &Tables,
    w: u16,
    h: u16,
    seed: u64,
    scene: Scene,
) -> Result<content::LevelData, content::LevelCodecError> {
    content::validate_map_dimensions(w, h)?;
    let m = |n| id(t, n);
    let (bedrock, stone, dirt, wood, metal, ice, gunpowder) = (
        m("Bedrock"),
        m("Stone"),
        m("Dirt"),
        m("Wood"),
        m("Metal"),
        m("Ice"),
        m("Gunpowder"),
    );
    let (water, oil, acid, lava) = (m("Water"), m("Oil"), m("Acid"), m("Lava"));
    let loose = [
        (water, 30),
        (oil, 10),
        (acid, 6),
        (lava, 6),
        (gunpowder, 12),
        (m("Ember"), 6),
        (m("Smoke"), 10),
        (m("Steam"), 8),
        (m("Fire"), 8),
        (m("Electricity"), 4),
    ];
    let total: u32 = loose.iter().map(|(_, wt)| wt).sum();
    let pick = |r: u32| {
        if total == 0 {
            return MatId::AIR;
        }
        let mut k = r % total;
        for (mat, wt) in loose {
            if k < wt {
                return mat;
            }
            k -= wt;
        }
        MatId::AIR
    };

    let (wu, hu) = (usize::from(w), usize::from(h));
    let mut cells = vec![MatId::AIR; wu * hu];
    let base_y = u32::from(h) * 62 / 100;
    let span_y = (u32::from(h) * 18 / 100).max(16);
    let knot = |k: u16| (base_y + rng(seed, 0, k, 0, 1) % span_y) as u16;
    let ground = |x: u16| {
        let (k, f) = (x / 32, x % 32);
        (u32::from(knot(k)) * u32::from(32 - f) + u32::from(knot(k + 1)) * u32::from(f)) as u16 / 32
    };

    let lake_y = (u32::from(h) * 76 / 100) as u16;
    let oil_top = lake_y.saturating_sub(4);
    let lake_x_end = (u32::from(w) * 72 / 100) as u16;
    let lava_x0 = (u32::from(w) * 74 / 100) as u16;
    let lava_x1 = (u32::from(w) * 86 / 100) as u16;
    let wood_y = (u32::from(h) * 42 / 100) as u16;
    let metal_y = (u32::from(h) * 52 / 100) as u16;
    let ice_y = (u32::from(h) * 32 / 100) as u16;
    let churn_y0 = (u32::from(h) * 8 / 100).max(6) as u16;
    let churn_y1 = (u32::from(h) * 34 / 100).max(u32::from(churn_y0) + 16) as u16;

    for y in 0..h {
        for x in 0..w {
            let i = usize::from(y) * wu + usize::from(x);
            let g = ground(x).min(h.saturating_sub(8));
            let r = rng(seed, 0, x, y, 2);
            let wx = u32::from(x) * 100 / u32::from(w);
            cells[i] = if y >= h - 3 || !(2..w - 2).contains(&x) {
                bedrock
            } else if y >= g {
                if (x + 2 * y) % 61 < 2 {
                    metal
                } else if r.is_multiple_of(97) || (y > g + 16 && (x / 16 + y / 16) % 7 == 0) {
                    gunpowder
                } else if y < g + 8 {
                    dirt
                } else {
                    stone
                }
            } else if y >= oil_top && x < lake_x_end {
                if y < lake_y { oil } else { water }
            } else if (lava_x0..lava_x1).contains(&x) && y + 6 >= g {
                lava
            } else if (y == wood_y || y == wood_y + 1)
                && ((12..30).contains(&wx) || (58..74).contains(&wx))
            {
                wood
            } else if y == metal_y && (38..54).contains(&wx) {
                metal
            } else if (y == ice_y || y == ice_y + 1) && (84..94).contains(&wx) {
                ice
            } else {
                match scene {
                    Scene::Churn if (churn_y0..churn_y1).contains(&y) && r % 100 < 10 => {
                        pick(r >> 8)
                    }
                    Scene::Flood if y >= 8 && r % 100 < 60 => pick(r >> 8),
                    _ => MatId::AIR,
                }
            };
        }
    }

    // Carve 4 clean, mirror-paired spawn pedestals with guaranteed 16×22 Air clearance and
    // 12×6 safe Stone footing so every size passes `LevelData::validate` cleanly.
    let spawn_y = (u32::from(h) * 58 / 100)
        .max(u32::from(content::level::CLEAR_H) + 4)
        .min(u32::from(h) - 10) as u16;
    let xs = [
        (u32::from(w) * 18 / 100) as u16,
        (u32::from(w) * 82 / 100) as u16,
        (u32::from(w) * 34 / 100) as u16,
        (u32::from(w) * 66 / 100) as u16,
    ];
    let mut spawns = Vec::with_capacity(xs.len());
    for sx in xs {
        let sx = sx.clamp(16, w - 16);
        let x0 = sx.saturating_sub(10);
        let x1 = (sx + 10).min(w - 3);
        let clear_top = spawn_y.saturating_sub(content::level::CLEAR_H + 2);
        for y in clear_top..=spawn_y {
            for x in x0..=x1 {
                cells[usize::from(y) * wu + usize::from(x)] = MatId::AIR;
            }
        }
        let foot_bot = (spawn_y + 6).min(h - 3);
        for y in spawn_y + 1..=foot_bot {
            for x in sx.saturating_sub(6)..=(sx + 6).min(w - 3) {
                cells[usize::from(y) * wu + usize::from(x)] = stone;
            }
        }
        spawns.push([sx, spawn_y]);
    }

    Ok(content::LevelData {
        meta: content::LevelMeta {
            format: content::level::LEVEL_FORMAT,
            title: format!("Sized {w}x{h}"),
            author: "harness".into(),
            theme: content::level::LevelTheme::CopperFoundry,
            gravity_pct: 100,
            wind_profile: content::level::WindProfile::Calm,
            sudden_death: content::level::SuddenDeathDefault::LavaTide,
            spawns,
        },
        w,
        h,
        cells,
    })
}

/// Builds a [`sim::Level`] at arbitrary valid `Map-0` dimensions.
pub fn level_sized(
    t: &Tables,
    w: u16,
    h: u16,
    seed: u64,
    scene: Scene,
) -> Result<Level, content::LevelCodecError> {
    Ok(level_data_sized(t, w, h, seed, scene)?.to_sim())
}
