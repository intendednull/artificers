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

/// How often a spell can be cast that rests `rest` turns: "Every turn", "Every 2nd turn". A bare "1 turn" could
/// be read as either.
pub(super) fn every(rest: u8) -> String {
    let n = u16::from(rest) + 1;
    let ending = match (n % 10, n % 100) {
        (1, x) if x != 11 => "st",
        (2, x) if x != 12 => "nd",
        (3, x) if x != 13 => "rd",
        _ => "th",
    };
    if rest == 0 {
        "Every turn".into()
    } else {
        format!("Every {n}{ending} turn")
    }
}

/// What a change does to the wait, or nothing if it stays.
pub(super) fn new_wait(before: u8, after: u8) -> Option<String> {
    (before != after).then(|| format!("Then {}", every(after).to_lowercase()))
}

pub(super) fn wait(ticks: u16) -> String {
    let turns = every(sim::cooldown_turns(ticks));
    format!("{turns} · {} live", live_seconds(ticks))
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
        let turns = every(sim::cooldown_turns(self.ticks));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wait_says_which_turn_is_the_next() {
        let read = [0, 1, 2, 3, 10, 11, 12, 20, 21].map(every);
        assert_eq!(
            read,
            [
                "Every turn", "Every 2nd turn", "Every 3rd turn", "Every 4th turn", "Every 11th turn",
                "Every 12th turn", "Every 13th turn", "Every 21st turn", "Every 22nd turn"
            ]
        );
        assert_eq!(new_wait(1, 6).as_deref(), Some("Then every 7th turn"));
        assert_eq!(new_wait(2, 2), None);
    }
}
