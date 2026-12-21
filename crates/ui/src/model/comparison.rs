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

pub(super) fn wait(ticks: u16) -> String {
    let live = live_seconds(ticks);
    match sim::cooldown_turns(ticks) {
        0 => format!("Every turn · {live} live"),
        1 => format!("1 turn · {live} live"),
        turns => format!("{turns} turns · {live} live"),
    }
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
            chips.push(format!("Peak hit {} · Blast {}", p.direct, p.blast));
            chips.push(extent(p.extent, false));
        }
        chips
    }

    /// The short version fits between the hover and power gauges on touch.
    fn line(&self, compact: bool) -> Option<String> {
        let p = self.power?;
        let size = extent(p.extent, compact);
        let turns = sim::cooldown_turns(self.ticks);
        let live = live_seconds(self.ticks);
        let price = crate::fmt_pts(self.price);
        Some(if compact {
            format!(
                "{price} · {turns}T/{live} · Hit {} · Blast {} · {size}",
                p.direct, p.blast
            )
        } else {
            format!(
                "{price} · {} · Hit {} · Blast {} · {size}",
                wait(self.ticks),
                p.direct,
                p.blast
            )
        })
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
