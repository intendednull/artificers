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
    /// Who hits how hard, in the order of the cast: the two strongest of several emitters. Empty for one emitter.
    hits: Vec<(String, u16)>,
    throw: Option<sim::Throw>,
}

/// The figures on a spell's card, one box each.
pub fn spell_card_lines(t: &Tables, rail: &[ModuleRef]) -> Vec<String> {
    Comparison::read(t, rail).chips()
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
            hits: strongest(super::forge::spell_hits(t, rail)),
            throw: sim::throw(t, rail),
        }
    }

    pub fn chips(&self) -> Vec<String> {
        self.chips_if(self.throws())
    }

    /// Next to another spell: if one of the two throws, both say how fast. A plume or a waiting mine has no such
    /// number, which doesn't mean that it moves nobody, so it says nothing.
    pub fn chips_beside(&self, other: &Self) -> Vec<String> {
        self.chips_if(self.throws() || other.throws())
    }

    /// Harder than the push of every plain Ball, which nobody has to be told about.
    fn throws(&self) -> bool {
        self.throw.is_some_and(|t| t.speed > sim::PLAIN_THROW)
    }

    /// What the throw on the card means, for the explanation.
    pub fn throw_note(&self) -> Option<String> {
        let t = self.throw.filter(|_| self.throws())?;
        let tenths = tens(t.speed) * 10 / sim::WALK_SPEED;
        let times = match tenths % 10 {
            0 => (tenths / 10).to_string(),
            rest => format!("{}.{rest}", tenths / 10),
        };
        let who = if t.bolt { "standing, dry" } else { "standing" };
        Some(format!(
            "At its best, a hit from the side throws a {who} player at {times} times walking speed ({} px/s).{}",
            tens(t.speed),
            if t.limit {
                " Nothing throws faster sideways. More Force still helps hits that are slanted or a little off."
            } else if t.bolt {
                " Lightning throws a Wet one up to half again as fast."
            } else {
                ""
            }
        ))
    }

    fn chips_if(&self, throws: bool) -> Vec<String> {
        let mut chips = vec![crate::fmt_pts(self.price), wait(self.ticks)];
        if let Some(p) = self.power {
            let peak = if self.hits.is_empty() {
                format!("Peak hit {}", hit(&p))
            } else {
                let mut parts: Vec<_> = (self.hits.iter())
                    .map(|(who, n)| format!("{who} hits {n}"))
                    .collect();
                if p.blast_total > 0 {
                    parts.push(format!("Blast {}", p.blast_total));
                }
                parts.join(" · ")
            };
            chips.push(format!("{}{peak}", all_rays(&p)));
            chips.push(extent(p.extent, false));
        }
        for hazard in &self.lasting {
            hazard.add_chips(&mut chips);
        }
        if let Some(total) = self.together() {
            chips.push(format!("together {total} per second"));
        }
        if let Some(t) = self.throw.filter(|_| throws) {
            let speed = tens(t.speed);
            let limit = if t.limit { " (limit)" } else { "" };
            chips.push(format!("Throws up to {speed} px/s{limit}"));
        }
        chips
    }

    // The strongest contact of each kind is already selected. Ignition
    // and a second bolt through the mist are single hits, never rates.
    fn together(&self) -> Option<u32> {
        // Heavy mists displace each other in a gas cell. A player may
        // cross their boundary, but cannot sustain both rates there.
        if self.lasting.iter().filter(|h| h.heavy_mist).count() > 1 {
            return None;
        }
        let mut rates = self
            .lasting
            .iter()
            .filter(|h| h.rate > 0)
            .map(|h| u32::from(h.rate));
        Some(rates.next()? + rates.next()? + rates.sum::<u32>())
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
        if let Some(total) = self.together() {
            hit = format!("{hit} · together {total}/s");
        } else if !compact || p.blast_total == 0 {
            for h in self.lasting.iter().filter(|h| h.rate > 0) {
                hit = format!("{hit} · {}", h.short());
            }
        }
        Some(if compact {
            format!("{price} · Hit {hit} · {turns}/{live} · {size}")
        } else {
            format!(
                "{price} · {} · {}Hit {hit} · {size}",
                wait(self.ticks),
                all_rays(&p)
            )
        })
    }
}

/// What a spell leaves behind that goes on hurting, read from the sim rules.
/// A `per_tick` of zero means a reaction on ignition, never continuous damage.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hazard {
    pub kind: DamageKind,
    pub name: String,
    /// Damage in one [`sim::DAMAGE_TICK`], with the coating the spell gives. Zero means a reaction on ignition.
    pub per_tick: u16,
    /// Damage per second (`per_tick * sim::TICKS_PER_SECOND / sim::DAMAGE_TICK`).
    pub rate: u16,
    /// Heavy mists displace each other: two of them never hurt one player at full rate.
    heavy_mist: bool,
    /// Damage of a lightning hit cast through a charged cloud (scaled for Wet).
    pub discharge: Option<u16>,
}

impl Hazard {
    /// Damage over one full turn (`sim::WORLD_TICKS_PER_TURN`) if a target stays in it.
    pub fn per_turn(&self) -> u16 {
        self.per_tick * (u32::from(sim::WORLD_TICKS_PER_TURN) / sim::DAMAGE_TICK) as u16
    }
    fn short(&self) -> String {
        format!("{:?} {}/s", self.kind, self.rate)
    }
    pub(super) fn caption(&self) -> String {
        if self.rate == 0 {
            format!("{:?} on ignition", self.kind)
        } else {
            format!("{:?} {} per second", self.kind, self.rate)
        }
    }
    pub(super) fn add_chips(&self, chips: &mut Vec<String>) {
        chips.push(self.caption());
        if let Some(damage) = self.discharge {
            chips.push(format!("Lightning cast through it · {damage} per hit"));
            chips.push("Makes Wet. Shock counts double.".into());
        }
    }
}

/// As in sim::status::scaled, apply the coating per hit, with integer
/// rounding before the strongest hit is chosen and converted to a rate.
fn scaled(t: &Tables, coat: Option<sim::tables::StatusKind>, kind: DamageKind, hit: u16) -> u16 {
    let Some(status) = coat.and_then(|s| t.statuses.get(s as usize)) else {
        return hit;
    };
    let pct = status
        .modifiers
        .iter()
        .filter_map(|m| match *m {
            sim::tables::StatusMod::DamageTakenPct { kind: k, pct } if kind == k => {
                Some(i32::from(pct))
            }
            _ => None,
        })
        .sum::<i32>();
    (i32::from(hit) * (100 + pct) / 100).clamp(0, i32::from(u16::MAX)) as u16
}

pub(super) fn hazard(
    t: &Tables,
    mat: sim::MatId,
    gas: bool,
    coat: Option<sim::tables::StatusKind>,
) -> Option<Hazard> {
    use sim::tables::VaporChannel as V;
    let m = t.mat(mat)?;
    let mut name = crate::keywords::material_display(&m.name);
    let mut heavy_mist = false;
    let (hit, kind) = if gas {
        let form = t.reactions.field.form(mat)?;
        heavy_mist = form.channel == V::Heavy;
        match form.channel {
            V::Fuel | V::Buoyant => (0, DamageKind::Blast),
            V::Heavy if mat == t.flags.charged_as => {
                name = "Charged mist";
                (sim::CHARGED_MIST, DamageKind::Shock)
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
    let per_tick = scaled(t, coat, kind, hit);
    Some(Hazard {
        kind,
        name: name.to_owned(),
        heavy_mist,
        discharge: (gas && mat == t.flags.charged_as)
            .then(|| scaled(t, coat, DamageKind::Shock, sim::FOG_LIGHTNING)),
        per_tick,
        rate: per_tick * (sim::TICKS_PER_SECOND / sim::DAMAGE_TICK) as u16,
    })
}

/// Keep the strongest source of each kind across active stages. A shot's own
/// explosion is direct and stays with Peak hit, outside these rates.
pub fn lasting(t: &Tables, rail: &[ModuleRef]) -> Vec<Hazard> {
    let mut hazards: Vec<Hazard> = Vec::new();
    for h in super::forge::spell_hazards(t, rail) {
        if let Some(old) = hazards.iter_mut().find(|old| old.kind == h.kind) {
            let discharge = old.discharge.or(h.discharge);
            if h.rate > old.rate || (h.rate == old.rate && !h.heavy_mist) {
                *old = h;
            }
            old.discharge = discharge;
        } else {
            hazards.push(h);
        }
    }
    hazards.sort_by_key(|h| h.kind);
    hazards
}

/// A speed as the card shows it.
fn tens(speed: u16) -> u16 {
    (speed + 5) / 10 * 10
}

/// The two strongest hits of several emitters, in the order of the cast. Emitters of one name are counted.
fn strongest(all: Vec<(String, u16)>) -> Vec<(String, u16)> {
    if all.len() < 2 {
        return Vec::new();
    }
    let mut hits: Vec<(usize, String, u16)> = (all.iter().enumerate())
        .filter(|(_, (_, n))| *n > 0)
        .map(|(i, (who, n))| {
            let same = |part: &[(String, u16)]| part.iter().filter(|(w, _)| w == who).count();
            let who = match (same(&all), same(&all[..=i])) {
                (1, _) => who.clone(),
                (_, 1) => format!("1st {who}"),
                (_, 2) => format!("2nd {who}"),
                (_, 3) => format!("3rd {who}"),
                (_, nth) => format!("{nth}th {who}"),
            };
            (i, who, *n)
        })
        .collect();
    hits.sort_by_key(|&(i, _, n)| (std::cmp::Reverse(n), i));
    hits.truncate(2);
    hits.sort_by_key(|&(i, ..)| i);
    hits.into_iter().map(|(_, who, n)| (who, n)).collect()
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
mod measured;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn several_emitters_say_who_hits() {
        let t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
        let line = |spec: &str| {
            let chips =
                Comparison::read(&t, &content::starter::recipe(&t, 0, spec).unwrap().0).chips();
            chips[2].clone()
        };
        for (spec, want) in [
            ("ball", "Peak hit 14"),
            ("liquid:Water", "Peak hit 5"),
            (
                "ball airburst split liquid:Water",
                "Ball hits 14 · Water hits 5",
            ),
            (
                "ball airburst split liquid:Acid",
                "Ball hits 14 · Acid hits 5",
            ),
            (
                "ball airburst liquid:Water element:Acid",
                "Ball hits 14 · Acid hits 5",
            ),
            (
                "ball short_fuse ball",
                "1st Ball hits 14 · 2nd Ball hits 14",
            ),
            ("ball on_impact brush:Stone", "Ball hits 14"),
            (
                "ball on_impact line explosive",
                "Ball hits 14 · Line hits 12 · Blast 18",
            ),
            // The two strongest of three, in the order of the cast.
            (
                "liquid:Water on_impact ball on_impact line power_up",
                "Ball hits 14 · Line hits 14",
            ),
        ] {
            assert_eq!(line(spec).trim_start_matches("All rays: "), want, "{spec}");
        }
    }

    #[test]
    fn a_card_says_how_fast_a_hit_throws_only_above_a_plain_ball() {
        let t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
        let read =
            |spec: &str| Comparison::read(&t, &content::starter::recipe(&t, 0, spec).unwrap().0);
        let throws = |chips: Vec<String>| chips.into_iter().find(|c| c.starts_with("Throws"));
        for quiet in [
            "ball",
            "ball split",
            "line",
            "gas element:Water force_up",
            "brush:Stone",
        ] {
            assert_eq!(throws(read(quiet).chips()), None, "{quiet}");
            assert_eq!(read(quiet).throw_note(), None, "{quiet}");
        }
        let hard = read("ball explosive");
        assert_eq!(throws(hard.chips()).unwrap(), "Throws up to 450 px/s");
        assert_eq!(
            hard.throw_note().unwrap(),
            "At its best, a hit from the side throws a standing player at 7.5 times walking speed (450 px/s)."
        );
        // Beside a spell that throws, a plain Ball says how fast too.
        assert_eq!(
            throws(read("ball").chips_beside(&hard)).unwrap(),
            "Throws up to 180 px/s"
        );
        assert_eq!(throws(read("ball").chips_beside(&read("line"))), None);
        // No number is not a zero.
        for unmeasured in [
            "gas element:Electricity force_up",
            "ball force_up when_near gas",
        ] {
            assert_eq!(
                throws(read(unmeasured).chips_beside(&hard)),
                None,
                "{unmeasured}"
            );
            assert!(throws(hard.chips_beside(&read(unmeasured))).is_some());
        }
        let bolt = read("line element:Electricity");
        assert_eq!(throws(bolt.chips()).unwrap(), "Throws up to 360 px/s");
        assert!(
            bolt.throw_note().unwrap().contains("Wet")
                && !hard.throw_note().unwrap().contains("Wet")
        );
        let limit = read("ball explosive force_up force_up force_up force_up force_up");
        assert_eq!(
            throws(limit.chips()).unwrap(),
            "Throws up to 720 px/s (limit)"
        );
        assert!(
            limit.throw_note().unwrap().contains("at 12 times")
                && limit.throw_note().unwrap().ends_with("a little off.")
        );
        assert!(
            crate::keywords::module_summary("force_up")
                .0
                .contains("720 px/s")
        );
    }

    #[test]
    fn a_card_names_what_goes_on_hurting() {
        let files = content::load(&content::builtin::files()).unwrap();
        let t = content::compile(&files).unwrap();
        let hazards = |spec: &str| lasting(&t, &content::starter::recipe(&t, 0, spec).unwrap().0);
        let contact = |name: &str| {
            t.materials
                .iter()
                .find(|m| m.name == name)
                .unwrap()
                .contact_damage
                .unwrap()
                .per_tick
        };
        let flame = sim::CLOUD_DAMAGE[0].1;
        let steam = sim::CLOUD_DAMAGE[1].1;
        let mist = sim::CLOUD_DAMAGE[2].1;
        for spec in ["ball", "ball element:Water", "gas"] {
            assert!(hazards(spec).is_empty(), "{spec}");
        }
        use DamageKind::*;
        for (spec, kind, per_tick) in [
            ("ball element:Lava", Burn, contact("Lava")),
            ("line element:Acid", Corrode, contact("Acid")),
            ("liquid:Lava", Burn, contact("Lava")),
            ("gas element:Water", Burn, steam),
            ("gas element:Fire", Burn, flame),
            ("gas element:Slime", Choke, mist),
            ("ball bounce on_impact gas element:Acid", Corrode, mist),
            (
                "ball when_near line on_impact gas element:Fire",
                Burn,
                flame,
            ),
            ("ball trail", Burn, contact("Fire")),
            ("line volcano", Burn, contact("Lava")),
        ] {
            let actual = hazards(spec);
            assert_eq!(actual.len(), 1, "{spec}");
            let rate = per_tick * 2;
            assert_eq!(actual[0].per_tick, per_tick, "{spec}");
            assert_eq!(actual[0].per_turn(), per_tick * 10, "{spec}");
            assert_eq!(
                actual[0].caption(),
                format!("{kind:?} {rate} per second"),
                "{spec}"
            );
        }
        assert_eq!(hazards("gas element:Oil")[0].caption(), "Blast on ignition");
        assert_eq!(hazards("ball element:Acid on_impact liquid:Lava").len(), 2);
        let burn = hazards("ball element:Fire on_impact liquid:Lava");
        assert_eq!(burn.len(), 1);
        assert_eq!(burn[0].rate, contact("Lava").max(contact("Fire")) * 2);
        let rail = content::starter::recipe(&t, 0, "gas element:Electricity").unwrap();
        let chips = Comparison::read(&t, &rail.0).chips();
        assert_eq!(
            scaled(&t, Some(sim::tables::StatusKind::Wet), Shock, 1),
            2,
            "the remark says double"
        );
        assert_eq!(
            &chips[4..],
            &[
                format!("Shock {} per second", sim::CHARGED_MIST * 2 * 2),
                format!(
                    "Lightning cast through it · {} per hit",
                    sim::FOG_LIGHTNING * 2
                ),
                "Makes Wet. Shock counts double.".to_owned(),
            ]
        );
    }

    #[test]
    fn mixed_rates_apply_wet_or_oiled_before_rounding_each_hit() {
        let t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
        for (spec, burn, total) in [
            (
                "ball element:Lava on_impact gas element:Electricity",
                6,
                Some(14),
            ),
            ("ball element:Lava on_impact gas element:Slime", 6, Some(14)),
            ("ball element:Lava on_impact gas element:Acid", 12, Some(20)),
            ("ball element:Lava on_impact gas element:Water", 12, None),
            (
                "ball element:Fire on_impact gas element:Electricity",
                2,
                Some(10),
            ),
            ("ball element:Oil on_impact gas element:Water", 16, None),
            ("ball element:Oil on_impact liquid:Lava", 12, None),
            ("ball element:Water on_impact liquid:Lava", 6, None),
        ] {
            let spell = content::starter::recipe(&t, 0, spec).unwrap();
            let c = Comparison::read(&t, &spell.0);
            let chips = c.chips();
            assert!(
                chips.contains(&format!("Burn {burn} per second")),
                "{spec}: {chips:?}"
            );
            assert_eq!(c.together(), total, "{spec}: {chips:?}");
            if let Some(total) = total {
                assert!(
                    c.line(true)
                        .unwrap()
                        .contains(&format!("together {total}/s"))
                );
            }
        }
    }

    #[test]
    fn competing_heavy_mists_have_two_rates_without_a_sustained_sum() {
        let t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
        for (a, b) in [
            ("Slime", "Acid"),
            ("Slime", "Electricity"),
            ("Acid", "Electricity"),
        ] {
            for (first, second) in [(a, b), (b, a)] {
                let spec = format!("gas element:{first} on_impact gas element:{second}");
                let spell = content::starter::recipe(&t, 0, &spec).unwrap();
                let c = Comparison::read(&t, &spell.0);
                assert_eq!(c.together(), None, "{spec}");
                assert_eq!(
                    c.chips()
                        .iter()
                        .filter(|s| s.ends_with(" per second"))
                        .count(),
                    2,
                    "{spec}"
                );
                let line = c.line(false).unwrap();
                assert_eq!(line.matches("/s").count(), 2, "{line}");
                assert!(!line.contains("together"), "{line}");
            }
        }
    }

    #[test]
    fn together_counts_only_distinct_continuous_kinds() {
        let t = content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap();
        let read =
            |spec: &str| Comparison::read(&t, &content::starter::recipe(&t, 0, spec).unwrap().0);
        let mixed = read("ball element:Acid on_impact gas element:Electricity");
        assert_eq!(mixed.together(), Some(18));
        for text in [
            "Corrode 10 per second",
            "Shock 8 per second",
            "together 18 per second",
        ] {
            assert!(mixed.chips().iter().any(|s| s == text), "{text}");
        }
        for spec in [
            "ball element:Fire on_impact liquid:Lava",
            "ball element:Acid on_impact gas element:Oil",
            "gas element:Electricity",
        ] {
            assert_eq!(read(spec).together(), None, "{spec}");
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
