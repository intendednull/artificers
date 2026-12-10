//! Synthetic 512×288 arenas over [`Tables::phase1_stub`] for the INV-2 hash trail and
//! `sp bench` (tech §2.9). Deterministic in the seed; addresses materials by name.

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
