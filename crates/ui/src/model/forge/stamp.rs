//! The mask remains private to the modal until Apply. The custom shape
//! travels with the spell, including when copied or shared.
use super::*;

impl UiModel {
    pub(super) fn open_stamp(&mut self) {
        let Some((spell, _)) = self.book_on_rail().slot(self.forge.spell) else {
            return;
        };
        let Some(i) = self.forge.slot.map(usize::from) else {
            return;
        };
        self.forge.stamp = sim::terrain_stamp(&self.cat.tables, &spell.0, i);
        self.open(Modal::Stamp);
    }

    pub(in crate::model) fn stamp_click(&mut self, key: &QaId) -> Vec<UiEffect> {
        match key.as_str() {
            "btn.stamp.apply" => {
                let w = self.forge.spell;
                let mask = self.forge.stamp;
                let cat = self.cat.clone();
                if let Some(i) = self.forge.slot.map(usize::from)
                    && let Some((spell, _)) = self.edit_book().slot_mut(w)
                {
                    sim::set_terrain_stamp(&cat.tables, &mut spell.0, i, mask);
                }
                self.close(Modal::Stamp);
            }
            "btn.stamp.clear" => self.forge.stamp = 0,
            "btn.stamp.cancel" => self.close(Modal::Stamp),
            other => {
                if let Some(index) = other
                    .strip_prefix("btn.stamp.preset.")
                    .and_then(|s| s.parse::<usize>().ok())
                    && let Some((_, mask)) = sim::STAMP_PRESETS.get(index)
                {
                    self.forge.stamp = *mask;
                }
            }
        }
        Vec::new()
    }

    pub(in crate::model) fn stamp_op(&mut self, op: CanvasOp) -> Vec<UiEffect> {
        let path = match op {
            CanvasOp::DragPath(points) => points,
            CanvasOp::ClickAt { x, y } | CanvasOp::Paint { x, y } => vec![(x, y)],
            _ => return Vec::new(),
        };
        let mut previous = None;
        let mut erase = false;
        for (x, y) in path {
            if !(0..8).contains(&x) || !(0..8).contains(&y) {
                continue;
            }
            if previous.is_none() {
                erase = self.forge.stamp & (1 << (y * 8 + x)) != 0;
            }
            let (a, b) = previous.unwrap_or((x, y));
            let steps = (x - a).abs().max((y - b).abs()).max(1);
            for k in 1..=steps {
                let px = (a * (steps - k) + x * k + steps / 2) / steps;
                let py = (b * (steps - k) + y * k + steps / 2) / steps;
                let bit = 1u64 << (py * 8 + px);
                if erase {
                    self.forge.stamp &= !bit
                } else {
                    self.forge.stamp |= bit
                }
            }
            previous = Some((x, y));
        }
        Vec::new()
    }

    pub(in crate::model) fn view_stamp(&self, v: &mut View) {
        let mask = self.forge.stamp;
        let mut size_pct = 100;
        if let Some((s, _)) = self.book_on_rail().slot(self.forge.spell)
            && let Some(raw) = self.forge.slot
        {
            let t = &self.cat.tables;
            let targets = sim::rune_targets(t, &s.0);
            if let Some(i) = targets[usize::from(raw)] {
                size_pct += sim::enhancement::STEP
                    * rail::level(t, &s.0, &targets, usize::from(i), "size_up") as u16;
                size_pct = (size_pct / sim::spell_share(t, &s.0, usize::from(i))).max(1);
            }
        }
        let size = sim::enhancement::stamp_side(size_pct).max(1);
        v.put(
            ids::READOUT_STAMP_FOOTPRINT,
            UiNode::new(
                Role::Readout,
                format!("{size}×{size} px · {} tiles", mask.count_ones()),
            ),
        );
        v.put(
            ids::CANVAS_STAMP_GRID,
            UiNode::new(Role::Canvas, "Shape 8×8").val(format!("{mask:016x}")),
        );
        for (i, (name, shape)) in sim::STAMP_PRESETS.into_iter().enumerate() {
            v.fam(
                ids::BTN_STAMP_PRESET,
                i,
                UiNode::new(Role::Button, name).sel(mask == shape),
            );
        }
        v.put(
            ids::BTN_STAMP_CLEAR,
            UiNode::new(Role::Button, "Clear").on(mask != 0),
        );
        v.put(ids::BTN_STAMP_CANCEL, UiNode::new(Role::Button, "Cancel"));
        v.put(
            ids::BTN_STAMP_APPLY,
            UiNode::new(Role::Button, "Apply").on(mask != 0),
        );
    }
}
