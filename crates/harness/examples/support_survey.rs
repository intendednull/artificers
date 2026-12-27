//! Inventory the shipped geometry. This is an offline upper bound, not the tick loop.
//! Four-connected structural solids pinned to bedrock or the arena boundary.
use sim::{MatId, Phase, Tables};
use std::collections::VecDeque;
use std::time::Instant;

struct Grid {
    w: usize,
    h: usize,
    solid: Vec<bool>,
    bedrock: Vec<bool>,
}

impl Grid {
    fn new(level: &content::LevelData, t: &Tables) -> Self {
        Self {
            w: level.w as usize,
            h: level.h as usize,
            solid: level
                .cells
                .iter()
                .map(|m| t.mat(*m).unwrap().phase == Phase::Solid)
                .collect(),
            bedrock: level
                .cells
                .iter()
                .map(|m| t.mat(*m).unwrap().name == "Bedrock")
                .collect(),
        }
    }
    fn visit(
        &self,
        seen: &mut [bool],
        mask: &[bool],
        q: &mut VecDeque<usize>,
        diagonal: bool,
    ) -> Piece {
        let mut p = Piece::default();
        while let Some(i) = q.pop_front() {
            let (x, y) = (i % self.w, i / self.w);
            p.add(x, y);
            for dy in -1isize..=1 {
                for dx in -1isize..=1 {
                    if dx == 0 && dy == 0 || !diagonal && dx != 0 && dy != 0 {
                        continue;
                    }
                    let nx = x.wrapping_add_signed(dx);
                    let ny = y.wrapping_add_signed(dy);
                    if nx >= self.w || ny >= self.h {
                        continue;
                    }
                    let j = ny * self.w + nx;
                    if mask[j] && !seen[j] {
                        seen[j] = true;
                        q.push_back(j);
                    }
                }
            }
        }
        p
    }
    fn held(&self, mask: &[bool], diagonal: bool) -> Vec<bool> {
        let mut seen = vec![false; mask.len()];
        let mut q = VecDeque::new();
        for (i, &on) in mask.iter().enumerate() {
            if on
                && (self.bedrock[i]
                    || i < self.w
                    || i >= self.w * (self.h - 1)
                    || i % self.w == 0
                    || i % self.w == self.w - 1)
            {
                seen[i] = true;
                q.push_back(i);
            }
        }
        self.visit(&mut seen, mask, &mut q, diagonal);
        seen
    }
    fn lost(&self, before: &[bool], after: &[bool], diagonal: bool) -> Vec<Piece> {
        let mut held = self.held(after, diagonal);
        let mut pieces = vec![];
        for i in 0..held.len() {
            if before[i] && after[i] && !held[i] {
                held[i] = true;
                pieces.push(self.visit(&mut held, after, &mut VecDeque::from([i]), diagonal));
            }
        }
        pieces.sort_by_key(|p| std::cmp::Reverse(p.n));
        pieces
    }
}

#[derive(Debug, Default, Clone, Copy)]
struct Piece {
    n: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}
impl Piece {
    fn add(&mut self, x: usize, y: usize) {
        if self.n == 0 {
            self.x0 = x;
            self.y0 = y;
        }
        self.n += 1;
        self.x0 = self.x0.min(x);
        self.y0 = self.y0.min(y);
        self.x1 = self.x1.max(x);
        self.y1 = self.y1.max(y);
    }
    fn bbox(self) -> String {
        format!("{}@{},{}-{},{}", self.n, self.x0, self.y0, self.x1, self.y1)
    }
}
fn total(ps: &[Piece]) -> usize {
    ps.iter().map(|p| p.n).sum()
}
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let part: usize = args[1].parse().unwrap();
    let parts: usize = args[2].parse().unwrap();
    let (t, _) = harness::play::content().unwrap();
    println!(
        "flagged {}",
        t.materials.iter().filter(|m| m.collapses).count()
    );
    for (name, level) in content::builtin::levels()
        .unwrap()
        .into_iter()
        .skip(part)
        .step_by(parts)
    {
        let g = Grid::new(&level, &t);
        let base = g.held(&g.solid, false);
        let unsupported = g.lost(&g.solid, &g.solid, false);
        let corners = g.lost(&g.solid, &g.solid, true);
        let count = g.solid.iter().filter(|c| **c).count();
        let spawns = level
            .meta
            .spawns
            .iter()
            .filter(|&&[x, y]| !base[usize::from(y + 1) * g.w + usize::from(x)])
            .count();
        let start = Instant::now();
        for _ in 0..16 {
            std::hint::black_box(g.held(&g.solid, false));
        }
        let micros = start.elapsed().as_micros() / 16;
        println!(
            "base\t{name}\t{count}\t{}\t{}\t{}\t{spawns}\t{micros}\t{:?}",
            unsupported.len(),
            total(&unsupported),
            total(&corners),
            unsupported
                .iter()
                .take(6)
                .map(|p| p.bbox())
                .collect::<Vec<_>>()
        );
        for material in ["Wood", "Ice", "Metal", "Crystal", "Dirt"] {
            let mut after = g.solid.clone();
            for (i, m) in level.cells.iter().enumerate() {
                if t.mat(*m).unwrap().name == material {
                    after[i] = false;
                }
            }
            let lost = g.lost(&base, &after, false);
            if !lost.is_empty() {
                println!(
                    "strip\t{name}\t{material}\t{}\t{}\t{}",
                    lost.len(),
                    total(&lost),
                    lost[0].bbox()
                );
            }
        }
        // Cut a single soft joint on a grid. Keep stone, metal and bedrock.
        let mut hits = vec![];
        let mut tried = 0;
        for y in (4..g.h).step_by(8) {
            for x in (4..g.w).step_by(8) {
                let mut after = g.solid.clone();
                let mut changed = false;
                for yy in y.saturating_sub(6)..=(y + 6).min(g.h - 1) {
                    for xx in x.saturating_sub(6)..=(x + 6).min(g.w - 1) {
                        let i = yy * g.w + xx;
                        if base[i] && matches!(level.cells[i], MatId(3 | 4 | 6 | 7 | 8)) {
                            after[i] = false;
                            changed = true;
                        }
                    }
                }
                if !changed {
                    continue;
                }
                tried += 1;
                let lost = g.lost(&base, &after, false);
                if let Some(p) = lost.first() {
                    hits.push((p.n, x, y, total(&lost), p.bbox()));
                }
            }
        }
        hits.sort_by_key(|v| std::cmp::Reverse(v.0));
        println!(
            "cut\t{name}\t{tried}\t{}\t{:?}",
            hits.len(),
            hits.iter().take(3).collect::<Vec<_>>()
        );
    }
}
