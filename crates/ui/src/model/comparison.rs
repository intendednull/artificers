//! The two cooldown units, price and per-ray values come from the same
//! compiled spell everywhere. A charging meter is a different quantity.
use super::UiModel;
use super::hud::live_seconds;
use sim::{CastExtent, CastStats, ModuleRef, Tables};

pub(super) struct Comparison {
    pub price: u16,
    pub ticks: u16,
    pub power: Option<CastStats>,
}

fn turns(ticks: u16) -> String {
    match sim::cooldown_turns(ticks) {
        0 => "Every turn".into(),
        1 => "1 turn".into(),
        n => format!("{n} turns"),
    }
}

pub(super) fn wait(ticks: u16) -> String {
    format!("{} · {} live", turns(ticks), live_seconds(ticks))
}

impl Comparison {
    pub fn read(t: &Tables, rail: &[ModuleRef]) -> Self {
        Self {
            price: sim::spell_points(t, rail),
            ticks: sim::spell_cooldown_ticks(t, rail),
            power: sim::cast_stats(t, rail),
        }
    }

    pub fn chips(&self) -> Vec<String> {
        let mut chips = vec![crate::fmt_pts(self.price), wait(self.ticks)];
        if let Some(p) = self.power {
            chips.push(format!(
                "{}Peak hit {} · Blast {}",
                all_rays(&p),
                p.direct_total,
                p.blast_total
            ));
            chips.push(extent(p.extent, false));
        }
        chips
    }

    /// The short version fits between the hover and power gauges on touch.
    fn line(&self, compact: bool) -> Option<String> {
        let p = self.power?;
        let size = extent(p.extent, compact);
        let turns = turns(self.ticks);
        let live = live_seconds(self.ticks);
        let price = crate::fmt_pts(self.price);
        Some(if compact {
            format!(
                "{price} · {turns}/{live} · Hit {} · Blast {} · {size}",
                p.direct_total, p.blast_total
            )
        } else {
            format!(
                "{price} · {} · {}Hit {} · Blast {} · {size}",
                wait(self.ticks),
                all_rays(&p),
                p.direct_total,
                p.blast_total
            )
        })
    }
}

/// The numbers are those of all rays of a Split together. Say so where there is room.
fn all_rays(p: &sim::CastStats) -> &'static str {
    if p.direct_total > p.direct || p.blast_total > p.blast {
        "All rays: "
    } else {
        ""
    }
}

fn extent(extent: CastExtent, compact: bool) -> String {
    let (kind, value) = match extent {
        CastExtent::Blast(n) => ("Wave", n),
        CastExtent::Field(n) => ("Field", n),
        CastExtent::Sensor(n) => ("Sensor", n),
        CastExtent::Bore(n) => return format!("Dig {n}px"),
        CastExtent::Reach(n) => return format!("Reach {n}px"),
        CastExtent::BallHundredths(n) => {
            // Ball Size progresses in tenths. Never round up the displayed hitbox.
            let radius = if n.is_multiple_of(100) {
                (n / 100).to_string()
            } else {
                format!("{}.{}", n / 100, n % 100 / 10)
            };
            return if compact {
                format!("Ball {radius}px")
            } else {
                format!("Ball radius {radius}px")
            };
        }
    };
    if compact {
        format!("{kind} {value}px")
    } else {
        format!("{kind} radius {value}px")
    }
}

impl UiModel {
    pub fn hud_cast_stats(&self) -> Option<String> {
        let (spell, _) = self.hud_book_ref().slot(self.armed_spell()?)?;
        Comparison::read(&self.cat.tables, &spell.0)
            .line(self.layout == crate::LayoutMode::CompactTouch)
    }
}
