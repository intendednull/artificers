//! Which coarse cells the fluid solver has to visit, one `u64` per grid row (bit `x` is column
//! `x`).
//!
//! Most of the field is still air. Each pass of `GasField::step` visits only the cells whose
//! result can differ from what the array already holds, or from zero. This is a shortcut, never
//! an approximation: visiting every cell gives the same arrays, bit for bit, and
//! `the_sparse_solver_matches_visiting_every_cell` checks it tick by tick.

use super::{GAS_H, GAS_N, GAS_W};

const W: usize = GAS_W as usize;
pub(super) const H: usize = GAS_H as usize;
const _: () = assert!(W == 64 && W * H == GAS_N, "one u64 holds a grid row");

/// One bit per coarse cell.
pub(super) type Rows = [u64; H];
/// Every column except the field's permanent outer wall.
pub(super) const INNER: u64 = !(1 | 1 << (W - 1));

/// A field as rows of a fixed width, so that a masked column needs no bounds check.
pub(super) fn grid<T>(cells: &[T]) -> &[[T; W]; H] {
    cells.as_chunks().0.try_into().expect("GAS_N cells")
}

pub(super) fn grid_mut<T>(cells: &mut [T]) -> &mut [[T; W]; H] {
    cells.as_chunks_mut().0.try_into().expect("GAS_N cells")
}

/// Takes the lowest set column out of `bits`.
#[inline]
pub(super) fn pop(bits: &mut u64) -> Option<usize> {
    if *bits == 0 {
        return None;
    }
    let x = bits.trailing_zeros() as usize;
    *bits &= *bits - 1;
    Some(x)
}

/// The cells of `cells` that are not zero.
pub(super) fn nonzero(cells: &[u16]) -> Rows {
    let mut out = [0; H];
    for (bits, row) in out.iter_mut().zip(grid(cells)) {
        if row.iter().fold(0, |any, &d| any | d) != 0 {
            for (x, &d) in row.iter().enumerate() {
                *bits |= u64::from(d != 0) << x;
            }
        }
    }
    out
}

/// The cells with any velocity.
pub(super) fn moving(vx: &[i16], vy: &[i16]) -> Rows {
    let mut out = [0; H];
    for (bits, (vx, vy)) in out.iter_mut().zip(grid(vx).iter().zip(grid(vy))) {
        if vx.iter().zip(vy).fold(0, |any, (&vx, &vy)| any | vx | vy) != 0 {
            for (x, (&vx, &vy)) in vx.iter().zip(vy).enumerate() {
                *bits |= u64::from(vx | vy != 0) << x;
            }
        }
    }
    out
}

/// The cells of `flags`, each 0 or 1, that are 0.
pub(super) fn zero_bytes(flags: &[u8]) -> Rows {
    // Byte `k` of the little-endian word is 0 or 1. The product moves it to bit 56 + k.
    const GATHER: u64 = 0x0102_0408_1020_4080;
    let mut out = [0; H];
    for (bits, row) in out.iter_mut().zip(grid(flags)) {
        for (at, &eight) in row.as_chunks::<8>().0.iter().enumerate() {
            let set = u64::from_le_bytes(eight).wrapping_mul(GATHER) >> 56;
            *bits |= (set ^ 0xFF) << (at * 8);
        }
    }
    out
}

/// The cells of inner row `y` that are in `rows` or beside a cell that is.
#[inline]
pub(super) fn near(rows: &Rows, y: usize) -> u64 {
    rows[y] | rows[y] << 1 | rows[y] >> 1 | rows[y - 1] | rows[y + 1]
}

/// Every cell within `reach` columns and rows of a cell in `rows`.
pub(super) fn spread(rows: &Rows, reach: usize) -> Rows {
    let mut out = [0; H];
    for (y, &row) in rows.iter().enumerate() {
        if row == 0 {
            continue;
        }
        let mut wide = row;
        for _ in 0..reach {
            wide |= wide << 1 | wide >> 1;
        }
        for near in &mut out[y.saturating_sub(reach)..=(y + reach).min(H - 1)] {
            *near |= wide;
        }
    }
    out
}

pub(super) fn union(a: &Rows, b: &Rows) -> Rows {
    core::array::from_fn(|y| a[y] | b[y])
}

// Test hooks: visit every open cell in every pass, and count the cells visited.
#[cfg(test)]
thread_local! {
    pub(super) static VISITED: core::cell::Cell<u64> = const { core::cell::Cell::new(0) };
    pub(super) static VISIT_ALL: core::cell::Cell<bool> = const { core::cell::Cell::new(false) };
}

/// `bits`, or all of `all` while a test asks for the full computation.
#[inline]
pub(super) fn visit(bits: u64, all: u64) -> u64 {
    #[cfg(test)]
    let bits = if VISIT_ALL.with(core::cell::Cell::get) {
        all
    } else {
        bits
    };
    let cells = bits & all;
    #[cfg(test)]
    VISITED.with(|n| n.set(n.get() + u64::from(cells.count_ones())));
    cells
}

/// What the pressure solve knows about its arrays from one projection to the next. Derived and
/// never serialized or hashed: a new or restored field starts not `valid`, which computes
/// everything once.
#[derive(Clone, Debug)]
pub(super) struct Flow {
    pub valid: bool,
    /// Cells that are not wall, the outer ring included.
    pub air: Rows,
    /// Open cells where an input of the pressure stencil changed since it was last evaluated.
    pub stale: Rows,
    /// Cells whose divergence is not zero.
    pub div: Rows,
    /// Open cells pushed by the pressure around them.
    pub slope: Rows,
}

impl Default for Flow {
    fn default() -> Self {
        Self {
            valid: false,
            air: [0; H],
            stale: [0; H],
            div: [0; H],
            slope: [0; H],
        }
    }
}

impl Flow {
    /// The open cells of row `y`: air inside the permanent outer wall.
    #[inline]
    pub fn open(&self, y: usize) -> u64 {
        if y == 0 || y == H - 1 {
            0
        } else {
            self.air[y] & INNER
        }
    }
}
