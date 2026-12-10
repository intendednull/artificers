//! Synthetic animated grid for the C1 render spike.
//!
//! `?scene=synthetic-{low,high,max}`: a controllable churn load for benchmarks: it owns a flat row-major
//! `Vec<Cell>` and reports changed chunks through the same contract as
//! [`sim::Sim::drain_render_dirty`] (32×32 chunk rects, row-major, clipped). The upload path
//! only sees `&[Cell]` and `&[DirtyRect]`, so swapping in the sim is a one-line change.
//!
//! Client-only and seeded; it is not part of the deterministic sim.

use sim::{Cell, CellFlags, DirtyRect, MatId};

/// Material ids used by the generator (stable ids, `materials.ron`).
mod mat {
    pub const AIR: u8 = 0;
    pub const BEDROCK: u8 = 1;
    pub const STONE: u8 = 2;
    pub const DIRT: u8 = 3;
    pub const WOOD: u8 = 4;
    pub const METAL: u8 = 5;
    pub const CRYSTAL: u8 = 7;
    pub const SAND: u8 = 9;
    pub const SNOW: u8 = 12;
    pub const BRIMSTONE: u8 = 13;
    pub const WATER: u8 = 15;
    pub const ACID: u8 = 17;
    pub const LAVA: u8 = 18;
    pub const SMOKE: u8 = 22;
    pub const FIRE: u8 = 26;
}

pub const W: u16 = 512;
pub const H: u16 = 288;
const CHUNK: u16 = 32;
const MAX_GRAINS: usize = 6000;

/// How much of the grid changes per frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Churn {
    /// Falling grains from a few emitters: a handful of chunks dirty (a typical quiet turn).
    Low,
    /// Grains plus 3000 scattered re-shades per frame: every chunk dirty, sparse changes
    /// (a big explosion with the whole map awake).
    High,
    /// Every non-air cell re-shaded every frame: every chunk dirty, every byte changes.
    Max,
}

struct Grain {
    x: u16,
    y: u16,
}

/// Churn state. The cells themselves live in the caller's flat array, as they will in `Sim`.
pub struct Grid {
    dirty: Vec<bool>,
    grains: Vec<Grain>,
    rng: u64,
    frame: u32,
}

impl Grid {
    /// A small handmade arena: terrain, a cavern with lava, a pool, a burning platform.
    pub fn new(seed: u64) -> (Grid, Vec<Cell>) {
        let (w, h) = (usize::from(W), usize::from(H));
        let mut cells = vec![Cell::AIR; w * h];
        let tri = |x: i32, period: i32, amp: i32| {
            let p = x.rem_euclid(period);
            let half = period / 2;
            (if p < half { p } else { period - p }) * amp * 2 / period - amp / 2
        };
        for x in 0..w {
            let xi = x as i32;
            let ground = (196 + tri(xi, 170, 44) + tri(xi + 13, 37, 8)) as usize;
            for y in ground.min(h)..h {
                let depth = y - ground;
                let m = if y >= h - 4 {
                    mat::BEDROCK
                } else if depth < 2 && !(40..170).contains(&x) {
                    mat::SNOW
                } else if depth < 9 {
                    mat::DIRT
                } else {
                    mat::STONE
                };
                cells[y * w + x].mat = MatId(m);
            }
        }
        // Veins and blobs inside the rock.
        let blob = |cells: &mut Vec<Cell>, cx: i32, cy: i32, rx: i32, ry: i32, m: u8, only: u8| {
            for y in (cy - ry).max(0)..(cy + ry).min(h as i32) {
                for x in (cx - rx).max(0)..(cx + rx).min(w as i32) {
                    let (dx, dy) = (x - cx, y - cy);
                    if dx * dx * ry * ry + dy * dy * rx * rx <= rx * rx * ry * ry {
                        let c = &mut cells[y as usize * w + x as usize];
                        if only == 255 || c.mat.0 == only {
                            c.mat = MatId(m);
                        }
                    }
                }
            }
        };
        blob(&mut cells, 300, 238, 48, 20, mat::AIR, 255); // cavern
        blob(&mut cells, 105, 236, 70, 22, mat::AIR, 255); // pool basin
        blob(&mut cells, 470, 214, 18, 10, mat::AIR, 255); // acid pit
        blob(&mut cells, 190, 255, 14, 6, mat::CRYSTAL, mat::STONE);
        blob(&mut cells, 450, 262, 22, 5, mat::BRIMSTONE, mat::STONE);
        // Liquids fill the hollows up to a flat surface line.
        let fill = |cells: &mut Vec<Cell>, x0: usize, x1: usize, surface: usize, m: u8| {
            for y in surface..h {
                for x in x0..x1 {
                    if cells[y * w + x].mat.0 == mat::AIR {
                        cells[y * w + x].mat = MatId(m);
                    }
                }
            }
        };
        fill(&mut cells, 30, 180, 238, mat::WATER);
        fill(&mut cells, 250, 350, 250, mat::LAVA);
        fill(&mut cells, 450, 490, 216, mat::ACID);
        // A wooden platform on metal posts, burning at one end.
        for y in 120..124 {
            for x in 360..450 {
                cells[y * w + x].mat = MatId(mat::WOOD);
            }
        }
        for x in [364usize, 444] {
            for y in 124..215 {
                for dx in 0..3 {
                    if cells[y * w + x + dx].mat.0 == mat::AIR {
                        cells[y * w + x + dx].mat = MatId(mat::METAL);
                    }
                }
            }
        }
        for y in 112..120 {
            for x in 420..450 {
                cells[y * w + x].mat = MatId(if y < 115 { mat::SMOKE } else { mat::FIRE });
            }
        }
        for y in 120..122 {
            for x in 420..450 {
                cells[y * w + x].flags = CellFlags::BURNING;
            }
        }
        // Shade: a stable per-cell variant (UA §1.2 B dither grain), biased to the mid tone.
        let mut rng = seed | 1;
        for c in cells.iter_mut() {
            let r = (xorshift(&mut rng) >> 32) as u32 % 8;
            c.shade = match r {
                0 | 1 => 0,
                7 => 2,
                _ => 1,
            };
        }
        let cw = usize::from(W.div_ceil(CHUNK));
        let ch = usize::from(H.div_ceil(CHUNK));
        let grid = Grid {
            dirty: vec![true; cw * ch], // first drain covers the whole grid, like the sim
            grains: Vec::new(),
            rng,
            frame: 0,
        };
        (grid, cells)
    }

    /// One frame of churn.
    pub fn step(&mut self, cells: &mut [Cell], churn: Churn) {
        self.frame = self.frame.wrapping_add(1);
        self.spawn_grains(cells);
        self.move_grains(cells);
        match churn {
            Churn::Low => {}
            Churn::High => {
                for _ in 0..3000 {
                    let r = xorshift(&mut self.rng);
                    let x = (r % u64::from(W)) as u16;
                    let y = ((r >> 20) % u64::from(H)) as u16;
                    let i = idx(x, y);
                    if cells[i].mat.0 != mat::AIR {
                        cells[i].shade = (cells[i].shade + 1) % 3;
                        self.mark(x, y);
                    }
                }
            }
            Churn::Max => {
                for c in cells.iter_mut() {
                    if c.mat.0 != mat::AIR {
                        c.shade = (c.shade + 1) % 3;
                    }
                }
                self.dirty.iter_mut().for_each(|d| *d = true);
            }
        }
    }

    /// Same contract as `Sim::drain_render_dirty`.
    pub fn drain_render_dirty(&mut self, out: &mut Vec<DirtyRect>) {
        let cw = W.div_ceil(CHUNK);
        for (i, dirty) in self.dirty.iter_mut().enumerate() {
            if !core::mem::take(dirty) {
                continue;
            }
            let i = i as u16;
            let (x, y) = ((i % cw) * CHUNK, (i / cw) * CHUNK);
            out.push(DirtyRect {
                x,
                y,
                w: CHUNK.min(W - x),
                h: CHUNK.min(H - y),
            });
        }
    }

    fn mark(&mut self, x: u16, y: u16) {
        let cw = usize::from(W.div_ceil(CHUNK));
        self.dirty[usize::from(y / CHUNK) * cw + usize::from(x / CHUNK)] = true;
    }

    fn spawn_grains(&mut self, cells: &mut [Cell]) {
        // Emitters: sand, snow-ish sand and water pouring from the sky.
        const EMITTERS: [(u16, u8); 4] = [
            (60, mat::SAND),
            (130, mat::WATER),
            (250, mat::SAND),
            (400, mat::SAND),
        ];
        for (ex, m) in EMITTERS {
            if self.grains.len() >= MAX_GRAINS {
                return;
            }
            let r = xorshift(&mut self.rng);
            let x = ex + (r % 9) as u16;
            let i = idx(x, 0);
            if cells[i].mat.0 == mat::AIR {
                cells[i] = Cell {
                    mat: MatId(m),
                    aux: 0,
                    flags: CellFlags::empty(),
                    shade: ((r >> 8) % 3) as u8,
                };
                self.grains.push(Grain { x, y: 0 });
                self.mark(x, 0);
            }
        }
    }

    fn move_grains(&mut self, cells: &mut [Cell]) {
        let mut k = 0;
        while k < self.grains.len() {
            let Grain { x, y } = self.grains[k];
            let here = idx(x, y);
            let liquid = cells[here].mat.0 == mat::WATER;
            let flip = (self.frame + u32::from(x)) & 1 == 0;
            let side = |d: i32| x as i32 + if flip { d } else { -d };
            let mut cands: [(i32, i32); 5] = [
                (x as i32, y as i32 + 1),
                (side(1), y as i32 + 1),
                (side(-1), y as i32 + 1),
                (i32::MIN, 0),
                (i32::MIN, 0),
            ];
            if liquid {
                cands[3] = (side(1), y as i32);
                cands[4] = (side(-1), y as i32);
            }
            let mut moved = None;
            for (nx, ny) in cands {
                if nx < 0 || nx >= W as i32 || ny >= H as i32 {
                    continue;
                }
                let (nx, ny) = (nx as u16, ny as u16);
                let j = idx(nx, ny);
                let target = cells[j].mat.0;
                // Sand sinks through water; anything moves into air.
                if target == mat::AIR || (target == mat::WATER && !liquid) {
                    moved = Some((nx, ny, j));
                    break;
                }
            }
            match moved {
                Some((nx, ny, j)) => {
                    let displaced = cells[j].mat.0 != mat::AIR;
                    cells.swap(here, j);
                    self.mark(x, y);
                    self.mark(nx, ny);
                    self.grains[k] = Grain { x: nx, y: ny };
                    // Water pushed up by sinking sand keeps flowing.
                    if displaced && self.grains.len() < MAX_GRAINS {
                        self.grains.push(Grain { x, y });
                    }
                    k += 1;
                }
                None => {
                    // At rest: solids settle for good; liquids only once boxed in (no air to the
                    // sides or below), so a liquid never freezes mid-air.
                    let open = |dx: i32, dy: i32| {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        nx >= 0
                            && nx < W as i32
                            && ny < H as i32
                            && cells[idx(nx as u16, ny as u16)].mat.0 == mat::AIR
                    };
                    if !liquid || !(open(-1, 0) || open(1, 0) || open(0, 1)) {
                        self.grains.swap_remove(k);
                    } else {
                        k += 1;
                    }
                }
            }
        }
    }
}

fn idx(x: u16, y: u16) -> usize {
    usize::from(y) * usize::from(W) + usize::from(x)
}

fn xorshift(s: &mut u64) -> u64 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    *s
}
