//! The two cooldown units, price and per-ray values come from the same
//! compiled spell everywhere. A charging meter is a different quantity.
use super::UiModel;
use super::hud::live_seconds;
use sim::{CastExtent, CastStats, ModuleRef, Tables};

pub(super) struct Comparison {
    pub price: u16,
    pub ticks: u16,
    pub power: Option<CastStats>,
    /// What goes on hurting after the hit.
    pub lasting: Option<String>,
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
            lasting: lasting(t, rail),
        }
    }

    pub fn chips(&self) -> Vec<String> {
        let mut chips = vec![crate::fmt_pts(self.price), wait(self.ticks)];
        if let Some(p) = self.power {
            chips.push(format!("{}Peak hit {}", all_rays(&p), hit(&p)));
            chips.push(extent(p.extent, false));
        }
        chips.extend(self.lasting.clone());
        chips
    }

    /// The short version fits between the hover and power gauges on touch.
    fn line(&self, compact: bool) -> Option<String> {
        let p = self.power?;
        let size = extent(p.extent, compact);
        let turns = every(sim::cooldown_turns(self.ticks));
        let live = live_seconds(self.ticks);
        let price = crate::fmt_pts(self.price);
        let mut hit = hit(&p);
        // A phone has room for one of the two.
        if let Some(then) = self
            .lasting
            .as_ref()
            .filter(|_| !compact || p.blast_total == 0)
        {
            hit = format!("{hit} · {then}");
        }
        Some(if compact {
            format!("{price} · {turns}/{live} · Hit {hit} · {size}")
        } else {
            format!(
                "{price} · {} · {}Hit {hit} · {size}",
                wait(self.ticks),
                all_rays(&p)
            )
        })
    }
}

/// The worst that a spell leaves behind for whoever stays in it: "Lava 16/s", or the lightning in a fog. For
/// Lava, Acid and the clouds that is most of what they take.
fn lasting(t: &Tables, rail: &[ModuleRef]) -> Option<String> {
    let targets = sim::rune_targets(t, rail);
    let active = sim::rune_activity(t, rail);
    let id = |i: usize| {
        t.modules
            .get(usize::from(rail[i].module))
            .map_or("", |m| &m.id)
    };
    /// Ticks of damage a second.
    const TICKS: u16 = (sim::TICKS_PER_SECOND / sim::DAMAGE_TICK) as u16;
    let mut worst: Option<(u16, String)> = None;
    for (i, _) in rail.iter().enumerate() {
        let element = (0..rail.len())
            .rev()
            .find(|&k| k != i && active[k] && id(k) == "element" && targets[k] == Some(i as u8))
            .and_then(|k| rail[k].material);
        let gas = id(i) == "gas";
        let own = matches!(id(i), "brush" | "liquid")
            .then_some(rail[i].material)
            .flatten();
        let Some((mat, m)) = element.or(own).and_then(|id| Some((id, t.mat(id)?))) else {
            continue;
        };
        if gas && m.name == "Electricity" {
            return Some(format!("Lightning {}/s", sim::FOG_LIGHTNING * TICKS));
        }
        let rate = if gas {
            use sim::tables::VaporChannel as V;
            let cloud = match t.reactions.field.form(mat).map(|f| f.channel) {
                Some(V::Flame) => 0,
                Some(V::Steam) => 1,
                Some(V::Heavy) => 2,
                _ => continue,
            };
            sim::CLOUD_DAMAGE[cloud].1
        } else {
            m.contact_damage.map_or(0, |d| d.per_tick)
        };
        if rate > worst.as_ref().map_or(0, |w| w.0) {
            let name = if gas && m.name == "Water" {
                "Steam"
            } else {
                crate::keywords::material_display(&m.name)
            };
            let second = rate * TICKS;
            worst = Some((rate, format!("{name} {second}/s")));
        }
    }
    worst.map(|w| w.1)
}

/// "14", or "14 · Blast 18" if anything explodes.
fn hit(p: &CastStats) -> String {
    match p.blast_total {
        0 => p.direct_total.to_string(),
        blast => format!("{} · Blast {blast}", p.direct_total),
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
    fn a_card_names_what_goes_on_hurting() {
        let files = content::load(&content::builtin::files()).unwrap();
        let t = content::compile(&files).unwrap();
        let then = |spec: &str| lasting(&t, &content::starter::recipe(&t, 0, spec).unwrap().0);
        for (spec, says) in [
            ("ball", None),
            ("ball element:Water", None),
            ("ball element:Lava", Some("Lava 16/s")),
            ("line element:Acid", Some("Acid 14/s")),
            ("liquid:Lava", Some("Lava 16/s")),
            ("gas", None),
            ("gas element:Water", Some("Steam 10/s")),
            ("gas element:Fire", Some("Fire 12/s")),
            ("gas element:Slime", Some("Slime 8/s")),
            ("gas element:Electricity", Some("Lightning 10/s")),
            // Also what a later stage leaves, and the worst of several.
            ("ball bounce on_impact gas element:Acid", Some("Acid 8/s")),
            (
                "ball when_near line on_impact gas element:Fire",
                Some("Fire 12/s"),
            ),
            ("ball element:Acid on_impact liquid:Lava", Some("Lava 16/s")),
        ] {
            assert_eq!(then(spec).as_deref(), says, "{spec}");
        }
    }

    #[test]
    fn a_wait_says_which_turn_is_the_next() {
        let read = [0, 1, 2, 3, 10, 11, 12, 20, 21].map(every);
        assert_eq!(
            read,
            [
                "Every turn",
                "Every 2nd turn",
                "Every 3rd turn",
                "Every 4th turn",
                "Every 11th turn",
                "Every 12th turn",
                "Every 13th turn",
                "Every 21st turn",
                "Every 22nd turn"
            ]
        );
        assert_eq!(new_wait(1, 6).as_deref(), Some("Then every 7th turn"));
        assert_eq!(new_wait(2, 2), None);
    }
}
