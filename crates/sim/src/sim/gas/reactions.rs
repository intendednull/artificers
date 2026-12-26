//! Exchange between the pixel simulation and the fluid field. A reaction
//! transfers its product once. No second copy lingers in the pixel grid.
use super::{GAS_H, GAS_W, GasField, Infusion, NO_SEAT, SALT_GAS, Sim, Vapor};
use crate::tables::{ReactionProduct, VaporForm};
use crate::{Cell, MatId};

/// Density of a wisp: well in sight, and below where steam starts to scald.
pub(in crate::sim) const WISP: i32 = 1_040;

impl Sim {
    pub(in crate::sim) fn product_cell(
        &mut self,
        x: u16,
        y: u16,
        product: ReactionProduct,
        seed: u64,
    ) -> Cell {
        match product {
            ReactionProduct::Pixel(m) => {
                let c = self.new_cell(m, seed);
                self.reaction_product(x, y, c)
            }
            ReactionProduct::Vapor(element) => {
                if let Some(form) = self.tables.reactions.field.form(element) {
                    self.release_vapor(x, y, form, None);
                }
                self.new_cell(MatId::AIR, 0)
            }
        }
    }

    /// Transfer designated by-products, leaving a single copy of the material.
    pub(in crate::sim) fn reaction_product(&mut self, x: u16, y: u16, c: Cell) -> Cell {
        let Some(form) = self.tables.reactions.field.product(c.mat) else {
            return c;
        };
        self.release_vapor(x, y, form, None);
        self.new_cell(MatId::AIR, 0)
    }

    /// Add one cell's worth of vapor, and half of it above, or fill both
    /// places `upto` a density. Defer mask resync to the normal fluid pass,
    /// otherwise boiling a lake would rescan the world per pixel.
    pub(in crate::sim) fn release_vapor(
        &mut self,
        x: u16,
        y: u16,
        form: VaporForm,
        upto: Option<i32>,
    ) {
        let vapor = Vapor::from(form.channel);
        let infusion = Infusion::from_form(form);
        let (w, h) = (self.state.w, self.state.h);
        let (gx, gy) = GasField::world_to_gas(i32::from(x), i32::from(y), w, h);
        // The field's outer ring is a permanent wall. A write there would
        // survive the interior-only scalar pass and migrate to another species
        // when the buffers swap. Only feed the open part of the grid.
        if (1..i32::from(GAS_W) - 1).contains(&gx) {
            let g = self.state.gas.get_or_insert_with(GasField::new);
            for (row, whole) in [(gy, 640), (gy - 1, 320)] {
                // The upper puff survives when a newly cooled stone closes
                // the source cell on the next obstacle mask refresh.
                if (1..i32::from(GAS_H) - 1).contains(&row) {
                    let i = GasField::idx(gx as usize, row as usize);
                    let there = g.dominant_density(i);
                    let amount = upto.map_or(whole, |d| d - there);
                    if amount > 0 {
                        g.add_species(i, vapor, amount, NO_SEAT, infusion);
                    }
                }
            }
        }
    }

    /// Steam from any source can condense on ice. Walk a bounded number
    /// of candidate coarse cells per tick and spend vapor only on success.
    pub(super) fn condense_steam(&mut self) {
        if !self.state.tick.is_multiple_of(4) {
            return;
        }
        let Some(drop) = self.tables.reactions.field.condensation else {
            return;
        };
        let (water, ice) = (drop.into, drop.surface);
        let (w, h) = (self.state.w, self.state.h);
        let Some(g) = self.state.gas.as_ref() else {
            return;
        };
        let mut drops = Vec::new();
        let offset = (self.state.tick / 4) as usize % super::GAS_N;
        for i in (offset..super::GAS_N)
            .chain(0..offset)
            .filter(|&i| g.steam[i] >= drop.amount)
            .take(32)
        {
            let gx = i % usize::from(GAS_W);
            let gy = i / usize::from(GAS_W);
            let bounds = |v: usize, size: u16, steps: u16| {
                (v * usize::from(size) / usize::from(steps)) as i32
            };
            'drop: for y in bounds(gy, h, GAS_H)..bounds(gy + 1, h, GAS_H) {
                for x in bounds(gx, w, GAS_W)..bounds(gx + 1, w, GAS_W) {
                    if self.cell_mat(x, y) == Some(MatId::AIR)
                        && [(0, 1), (0, -1), (1, 0), (-1, 0)]
                            .into_iter()
                            .any(|(dx, dy)| self.cell_mat(x + dx, y + dy) == Some(ice))
                    {
                        drops.push((i, x as u16, y as u16));
                        break 'drop;
                    }
                }
            }
        }
        for (i, x, y) in drops {
            if let Some(g) = self.state.gas.as_mut() {
                g.steam[i] -= drop.amount;
            }
            let c = self.new_cell(water, SALT_GAS ^ u64::from(self.state.tick));
            self.put(x, y, c);
        }
    }
}
