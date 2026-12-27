//! The two cooldown units, price and per-ray values come from the same
//! compiled spell everywhere. A charging meter is a different quantity.
use super::UiModel;
use super::hud::live_seconds;
use sim::{CastExtent, CastStats, DamageKind, ModuleRef, Tables};

pub(super) struct Comparison {
    pub price: u16,
    pub ticks: u16,
    pub power: Option<CastStats>,
    /// What goes on hurting after the hit.
    lasting: Vec<Hazard>,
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
        chips.extend(self.lasting.iter().map(Hazard::chip));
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
            .iter()
            .max_by_key(|h| h.rate)
            .filter(|h| h.rate > 0 && (!compact || p.blast_total == 0))
        {
            hit = format!("{hit} · {}", then.short());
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

/// A rate of zero means a reaction on ignition, never continuous damage.
pub(super) struct Hazard {
    kind: DamageKind,
    name: String,
    rate: u16,
}

impl Hazard {
    fn short(&self) -> String {
        format!("{} {}/s", self.name, self.rate)
    }
    pub(super) fn caption(&self) -> String {
        if self.rate == 0 {
            self.chip()
        } else {
            format!("{:?} {} per second", self.kind, self.rate)
        }
    }
    pub(super) fn chip(&self) -> String {
        if self.rate == 0 {
            format!("{:?} on ignition", self.kind)
        } else {
            format!("{:?} · {} {} per second", self.kind, self.name, self.rate)
        }
    }
}

pub(super) fn hazard(t: &Tables, mat: sim::MatId, gas: bool) -> Option<Hazard> {
    use sim::tables::VaporChannel as V;
    let m = t.mat(mat)?;
    let mut name = crate::keywords::material_display(&m.name);
    let (hit, kind) = if gas {
        let form = t.reactions.field.form(mat)?;
        match form.channel {
            V::Fuel | V::Buoyant => (0, DamageKind::Blast),
            V::Heavy if mat == t.flags.charged_as => {
                name = "Charged mist";
                (sim::CLOUD_DAMAGE[2].1, DamageKind::Shock)
            }
            V::Heavy if form.corrosive => (sim::CLOUD_DAMAGE[2].1, DamageKind::Corrode),
            channel => {
                let index = match channel {
                    V::Flame => 0,
                    V::Steam => {
                        name = "Steam";
                        1
                    }
                    V::Heavy => 2,
                    _ => return None,
                };
                let (_, hit, kind) = sim::CLOUD_DAMAGE[index];
                (hit, kind)
            }
        }
    } else if m.name == "Gunpowder" {
        (0, DamageKind::Blast)
    } else {
        let d = m.contact_damage?;
        (d.per_tick, d.kind)
    };
    Some(Hazard {
        kind,
        name: name.to_owned(),
        rate: hit * (sim::TICKS_PER_SECOND / sim::DAMAGE_TICK) as u16,
    })
}

/// Keep the strongest source of each kind across active stages. A shot's own
/// explosion is direct and stays with Peak hit, outside these rates.
fn lasting(t: &Tables, rail: &[ModuleRef]) -> Vec<Hazard> {
    let targets = sim::rune_targets(t, rail);
    let active = sim::rune_activity(t, rail);
    let id = |i: usize| {
        t.modules
            .get(usize::from(rail[i].module))
            .map_or("", |m| m.id.as_str())
    };
    let mut hazards: Vec<Hazard> = Vec::new();
    for (i, (r, on)) in rail.iter().zip(active).enumerate() {
        if !on {
            continue;
        }
        let Some(owner) = targets[i].map(usize::from) else {
            continue;
        };
        let Some(mat) = r.material else { continue };
        let gas = id(owner) == "gas" && id(i) == "element";
        match id(i) {
            "element" | "create_terrain" | "trail" => {}
            "brush" | "liquid" => {
                if rail.iter().zip(active).enumerate().any(|(j, (other, on))| {
                    on && targets[j] == Some(i as u8)
                        && match id(i) {
                            "brush" => matches!(
                                id(j),
                                "dig" | "transmute" | "shatter" | "element" | "create_terrain"
                            ),
                            _ => {
                                id(j) == "element"
                                    && other.material.and_then(|m| t.mat(m)).is_some_and(|m| {
                                        crate::keywords::liquid_replacement(&m.name)
                                    })
                            }
                        }
                }) {
                    continue;
                }
            }
            _ => continue,
        }
        let Some(h) = hazard(t, mat, gas) else {
            continue;
        };
        if let Some(old) = hazards.iter_mut().find(|old| old.kind == h.kind) {
            if h.rate > old.rate {
                *old = h;
            }
        } else {
            hazards.push(h);
        }
    }
    hazards.sort_by_key(|h| h.kind);
    hazards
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
        let hazards = |spec: &str| lasting(&t, &content::starter::recipe(&t, 0, spec).unwrap().0);
        let then = |spec: &str| {
            hazards(spec)
                .iter()
                .max_by_key(|h| h.rate)
                .map(Hazard::short)
        };
        for (spec, chip) in [
            ("gas element:Acid", "Corrode · Acid 8 per second"),
            ("gas element:Slime", "Choke · Slime 8 per second"),
            (
                "gas element:Electricity",
                "Shock · Charged mist 8 per second",
            ),
            ("gas element:Oil", "Blast on ignition"),
            ("liquid:Lava", "Burn · Lava 16 per second"),
        ] {
            assert_eq!(hazards(spec)[0].chip(), chip, "{spec}");
        }
        assert_eq!(hazards("ball element:Acid on_impact liquid:Lava").len(), 2);
        assert_eq!(hazards("ball element:Fire on_impact liquid:Lava").len(), 1);
        for (spec, says) in [
            ("ball", None),
            ("ball element:Water", None),
            ("ball element:Lava", Some("Lava 16/s")),
            ("line element:Acid", Some("Acid 6/s")),
            ("liquid:Lava", Some("Lava 16/s")),
            ("gas", None),
            ("gas element:Water", Some("Steam 10/s")),
            ("gas element:Fire", Some("Fire 12/s")),
            ("gas element:Slime", Some("Slime 8/s")),
            ("gas element:Electricity", Some("Charged mist 8/s")),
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
