//! Static properties of the equipped book. Ranking changes on each decision,
//! but the aim parameters, elemental combinations and reach do not.
use super::*;
use sim::{DamageKind, ModuleRef, Spellbook, Tables, tables::VaporChannel};

#[derive(Debug)]
pub(super) struct Deck {
    book: Spellbook,
    tables: u64,
    pub brushes: [Option<i32>; SLOTS],
    pub shots: [Option<Shot>; SLOTS],
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Shot {
    pub profile: SpellProfile,
    pub clearance: i32,
    pub weight: u16,
    pub mixed: bool,
    pub bolt: bool,
}

impl Deck {
    pub fn matches(&self, t: &Tables, book: &Spellbook) -> bool {
        self.tables == t.content_hash && self.book == *book
    }

    pub fn new(t: &Tables, book: &Spellbook) -> Self {
        let roles = MaterialRoles::from_tables(t);
        let mut brushes = [None; SLOTS];
        let shots = std::array::from_fn(|i| {
            let rail = &book.slot(i as u8)?.0.0;
            let profile = SpellProfile::of_spell(t, &roles, i as u8, rail)?;
            if profile.is_paint {
                brushes[i] = wall::radius(t, rail, &profile.shot);
                return None;
            }
            let area = sim::cast_stats(t, rail).map_or(0, |stats| match stats.extent {
                CastExtent::Blast(n) | CastExtent::Field(n) | CastExtent::Sensor(n) => i32::from(n),
                _ => 0,
            });
            let (mixed, bolt) = elements(t, rail);
            Some(Shot {
                profile,
                clearance: (area + 12).clamp(SELF_SAFE_PX, SELF_SAFE_MAX_PX),
                weight: sim::spell_weight(t, rail),
                mixed,
                bolt,
            })
        });
        Self {
            shots,
            brushes,
            book: book.clone(),
            tables: t.content_hash,
        }
    }
}

impl Shot {
    pub fn cloud(&self) -> Option<bool> {
        let p = self.profile;
        (p.places_gas && (p.electric || p.fire_igniter || p.places_oil || p.corrosive))
            .then_some(p.electric)
    }
}

// Count distinct kinds, not the number of elemental runes. A mist's own
// pulse is not a paid bolt. A Line released by a trigger still is.
fn elements(t: &Tables, rail: &[ModuleRef]) -> (bool, bool) {
    let mut kinds = 0u8;
    let mut bolt = false;
    for ((r, owner), active) in rail
        .iter()
        .zip(sim::rune_targets(t, rail))
        .zip(sim::rune_activity(t, rail))
    {
        if !active {
            continue;
        }
        let id = |r: &ModuleRef| t.modules.get(usize::from(r.module)).map(|m| m.id.as_str());
        let source = owner.and_then(|i| rail.get(usize::from(i))).and_then(id);
        let kind = match id(r) {
            Some("explosive") => DamageKind::Blast,
            Some("volcano") => DamageKind::Burn,
            Some("element" | "liquid" | "create_terrain" | "transmute") => {
                let Some(mat) = r.material else { continue };
                if mat == t.flags.charged_as {
                    bolt |= matches!(source, Some("line" | "ball"));
                    DamageKind::Shock
                } else if source == Some("gas") && id(r) == Some("element") {
                    let Some(form) = t.reactions.field.form(mat) else {
                        continue;
                    };
                    match form.channel {
                        VaporChannel::Flame | VaporChannel::Steam => DamageKind::Burn,
                        VaporChannel::Heavy if form.corrosive => DamageKind::Corrode,
                        VaporChannel::Heavy => DamageKind::Choke,
                        _ => continue,
                    }
                } else if let Some(hit) = t.mat(mat).and_then(|m| m.contact_damage) {
                    hit.kind
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        kinds |= 1 << kind as u8;
    }
    (kinds.count_ones() > 1, bolt)
}

/// One point of spell weight is eight units. A roll can swap near peers,
/// moving a shot by less than five points before situational bonuses.
pub(super) fn priority(shot: &Shot, die: u32, recent: bool, conducting: bool) -> i32 {
    8 * i32::from(shot.weight) + (die % 40) as i32 - 26 * i32::from(recent)
        + 18 * i32::from(shot.mixed)
        + 40 * i32::from(shot.bolt && conducting)
}
