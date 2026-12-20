//! A charge is still one body. Its position, fuse age and attachment survive
//! rollback together, without adding a second timer or a separate entity.
use super::*;

/// A standalone Sticky Ball clings briefly before releasing its own contents.
/// A connected On Impact still fires immediately and a Fuse keeps its clock.
const LATCH_TICKS: u16 = 18;

impl Body {
    pub(in crate::sim) fn can_attach(&self) -> bool {
        self.node.ball
            && self.node.sticky
            && (self.node.kind == DeliveryKind::Mine
                || self.node.awaits_footprint()
                || matches!(self.node.trigger, None | Some(TriggerKind::Timer { .. })))
    }

    /// Contact direction in cells. Point towards the surface or the host.
    pub(super) fn adhesive_contact(&self) -> Option<(i8, i8)> {
        match self.mode {
            Mode::Attached {
                host: Some(_),
                dx,
                dy,
            } => Some((-dx, -dy)),
            Mode::Attached { host: None, dx, dy } => Some((dx, dy)),
            _ => None,
        }
    }

    pub(in crate::sim) fn valid_attachment(
        &self,
        actors: &[Artificer],
        host: Option<u8>,
        dx: i8,
        dy: i8,
    ) -> bool {
        if !self.can_attach() || self.burrowing || self.vx != 0 || self.vy != 0 {
            return false;
        }
        if let Some(TriggerKind::Timer { ticks }) = self.node.trigger {
            if self.age >= ticks {
                return false;
            }
        } else if self.node.kind != DeliveryKind::Mine && self.age >= LATCH_TICKS {
            return false;
        }
        let (x, y) = (i32::from(dx).abs(), i32::from(dy).abs());
        if let Some(id) = host {
            let margin = i32::from(ball_radius_hundredths(self.node.size_pct).div_ceil(100)) + 1;
            self.hit
                && actors.iter().any(|a| a.id == id && a.standing())
                && x <= margin + i32::from(ARTIFICER_W / 2)
                && y <= margin + i32::from(ARTIFICER_H / 2)
        } else {
            x.max(y) == 1
        }
    }
}

impl Sim {
    /// Clear obsolete host IDs before an immediate respawn or seat reuse.
    /// A falling charge keeps its remaining fuse and cannot hit a host twice.
    pub(in crate::sim) fn detach_lost_hosts(&mut self) {
        let actors = &self.state.artificers;
        for b in &mut self.state.bodies {
            if let Mode::Attached { host: Some(id), .. } = b.mode
                && !actors.iter().any(|w| w.id == id && w.standing())
            {
                b.mode = Mode::Fly;
            }
        }
    }

    pub(super) fn attach_ball(
        &mut self,
        b: &mut Body,
        at: (i32, i32),
        free: (i32, i32),
        artificer: Option<usize>,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        let (host, dx, dy) = if let Some(wi) = artificer {
            let w = self.state.artificers[wi];
            let c = w.centre();
            b.hit = true;
            // A proximity charge waits for its actual victim before damaging.
            if b.node.kind != DeliveryKind::Mine {
                self.direct_hit(b, wi, out);
            }
            (Some(w.id), free.0 - c.x, free.1 - c.y)
        } else {
            (None, at.0 - free.0, at.1 - free.1)
        };
        b.x = (free.0 << 8) | 0x80;
        b.y = (free.1 << 8) | 0x80;
        b.vx = 0;
        b.vy = 0;
        b.mode = Mode::Attached {
            host,
            dx: dx as i8,
            dy: dy as i8,
        };
        if !matches!(b.node.trigger, Some(TriggerKind::Timer { .. })) {
            b.age = 0;
            b.turn = self.state.turn.turn;
        }
        out.push(SimEvent::Impact {
            body: BodyId(b.id),
            at: Px { x: at.0, y: at.1 },
            mat: self.cell_mat(at.0, at.1).unwrap_or(MatId::AIR),
        });
        true
    }

    pub(super) fn step_attached(
        &mut self,
        b: &mut Body,
        host: Option<u8>,
        dx: i8,
        dy: i8,
        out: &mut Vec<SimEvent>,
    ) -> bool {
        b.age = b.age.saturating_add(1);
        let (dx, dy) = (i32::from(dx), i32::from(dy));
        let supported = if let Some(id) = host {
            if let Some(w) = self
                .state
                .artificers
                .iter()
                .find(|w| w.id == id && w.standing())
            {
                let c = w.centre();
                b.x = ((c.x + dx) << 8) | 0x80;
                b.y = ((c.y + dy) << 8) | 0x80;
                true
            } else {
                false
            }
        } else {
            let (x, y) = b.px();
            self.blocks(x + dx, y + dy)
        };
        if !supported {
            b.mode = Mode::Fly;
        }
        if b.node.kind == DeliveryKind::Mine {
            return !supported || self.check_near(b, host, out);
        }
        let delay = match b.node.trigger {
            Some(TriggerKind::Timer { ticks }) => ticks,
            _ => LATCH_TICKS,
        };
        if b.age >= delay {
            return self.after_step(b, Step::Fuse, out);
        }
        true
    }

    /// A short fuse can run out while the tip is still moving. Discharge
    /// there once, and let the stream or stroke finish drawing normally.
    pub(super) fn check_stream_fuse(&mut self, b: &mut Body, out: &mut Vec<SimEvent>) {
        if let Some(TriggerKind::Timer { ticks }) = b.node.trigger
            && b.age >= ticks
        {
            let (x, y) = b.px();
            self.fire_child(b, x, y, (i32::from(b.dx), i32::from(b.dy)), out);
            b.node.trigger = None;
        }
    }
}
