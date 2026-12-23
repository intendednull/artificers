//! Playable vocabulary shared by the editor, importers, bots and practice.
//! Obsolete table rows retain stable numeric addresses for reading old data.
use super::{SPELL_MAX_MODULES, id, rune_targets, uses_emitters};
use crate::tables::{ModuleKind, ModuleProps, StatMod};
use crate::{ModuleRef, Spellbook, Tables};

/// Deliberately opt in new behavior. A helper row or old bundled spell
/// cannot accidentally become a purchasable card by being appended to data.
pub fn workshop_rune(m: &ModuleProps) -> bool {
    matches!(
        m.id.as_str(),
        "ball"
            | "line"
            | "liquid"
            | "gas"
            | "brush"
            | "on_impact"
            | "on_bounce"
            | "short_fuse"
            | "timed_fuse"
            | "airburst"
            | "pulse"
            | "when_near"
            | "on_expire"
            | "element"
            | "dig"
            | "create_terrain"
            | "shatter"
            | "transmute"
            | "trail"
            | "explosive"
            | "volcano"
            | "black_hole"
            | "repulsion"
            | "sticky"
            | "carry"
            | "warp"
            | "split"
            | "split_ring"
            | "bounce"
            | "straight"
            | "lob"
            | "weightless"
            | "homing_drift"
            | "phase_step"
            | "boomerang"
            | "range_up"
            | "size_up"
            | "power_up"
            | "force_up"
            | "duration_up"
            | "cooldown_up"
    )
}

/// Vocabulary check only. The ordinary validator still owns shape, material,
/// stencil and price checks, including when reading archived recipes.
pub fn workshop_book(t: &Tables, book: &Spellbook) -> bool {
    !t.modules.iter().any(|m| m.id == "ball")
        || book
            .spells
            .iter()
            .chain(&book.ultimates)
            .flat_map(|s| &s.0)
            .all(|r| {
                t.modules
                    .get(usize::from(r.module))
                    .is_some_and(|m| workshop_rune(m) || m.id == "stamp_row")
            })
}

/// Apply the same deterministic fallback at match start, late join and
/// in the roster. Conversion is an editor action, before the match log.
pub fn match_book<'a>(t: &'a Tables, book: &'a Spellbook) -> &'a Spellbook {
    if super::validate_spellbook(t, book).is_ok() && workshop_book(t, book) {
        book
    } else {
        &t.default_spellbook
    }
}

fn family(key: &str) -> &str {
    match key {
        "straight" | "lob" | "weightless" => "flight",
        "black_hole" | "repulsion" => "well",
        "miasma" | "aether" | "brine" | "steam" => "vapor",
        other => other,
    }
}

/// Rays one release can have. The 100 points of a book always run out first, thus a player never
/// meets it. It bounds what a saved game or the network can ask for.
pub const MAX_RAYS: u8 = 100;

pub(super) fn is_split(key: &str) -> bool {
    matches!(key, "split" | "split_ring")
}

/// Only a trailing On Bounce + Split loop belongs to the carrier.
/// Before another emitter the entire stack modifies that next emitter.
fn bounce_joint(t: &Tables, rail: &[ModuleRef], owner: u8, i: usize) -> Option<usize> {
    let start = usize::from(owner) + 1;
    rail.get(start..i)?
        .iter()
        .position(|r| id(t, *r) == "on_bounce")
        .map(|j| start + j)
}

/// Active rays (including the original), Ring shape, and terminal rebound.
/// The last paid level sets the shape, even after drag-and-drop separated
/// the levels. An Idle stack describes one original ray.
pub fn split_info(t: &Tables, rail: &[ModuleRef], index: usize) -> Option<(u8, bool, bool)> {
    if !is_split(id(t, *rail.get(index)?)) {
        return None;
    }
    let targets = rune_targets(t, rail);
    let owner = targets.get(index).copied().flatten()?;
    let terminal = bounce_joint(t, rail, owner, index).is_some();
    let active = activity(t, rail, &targets);
    let first = bounce_joint(t, rail, owner, rail.len());
    let after_joint = |j: usize| first.is_some_and(|b| b < j);
    let mut rays = 1;
    let mut ring = id(t, rail[index]) == "split_ring";
    for (j, r) in rail.iter().enumerate().take(SPELL_MAX_MODULES) {
        if active[j]
            && targets[j] == Some(owner)
            && is_split(id(t, *r))
            && after_joint(j) == terminal
        {
            rays += 1;
            ring = id(t, *r) == "split_ring";
        }
    }
    Some((rays, ring, terminal))
}

pub fn rune_activity(t: &Tables, rail: &[ModuleRef]) -> [bool; SPELL_MAX_MODULES] {
    activity(t, rail, &rune_targets(t, rail))
}

/// Keep target positions for tooltips even when the rune is dormant.
/// Compiler, cooldown and price all use the same activation mask.
pub(super) fn activity(
    t: &Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>; SPELL_MAX_MODULES],
) -> [bool; SPELL_MAX_MODULES] {
    let mut active = candidates(t, rail, targets);
    if rail
        .iter()
        .zip(active)
        .any(|(r, on)| on && id(t, *r) == "cooldown_up")
    {
        super::price_purchases(t, rail, targets, &mut active);
    }
    active
}

/// Eligibility before the whole-spell cooldown floor is known. Pricing
/// uses this pass directly, so neither pricing nor activity calls itself.
pub(super) fn candidates(
    t: &Tables,
    rail: &[ModuleRef],
    targets: &[Option<u8>; SPELL_MAX_MODULES],
) -> [bool; SPELL_MAX_MODULES] {
    let mut active = targets.map(|x| x.is_some());
    if !uses_emitters(t, rail) {
        return active;
    }
    let rail = &rail[..rail.len().min(SPELL_MAX_MODULES)];
    // A spell can have a hundred Split levels, and this runs many times a frame, so they are
    // counted on the way: those before the emitter's first On Bounce, and those after it.
    let mut levels = [[0u8; 2]; SPELL_MAX_MODULES];
    let mut next_bounce = [None; SPELL_MAX_MODULES + 1];
    for (i, r) in rail.iter().enumerate().rev() {
        next_bounce[i] = if id(t, *r) == "on_bounce" {
            Some(i)
        } else {
            next_bounce[i + 1]
        };
    }
    for (i, r) in rail.iter().enumerate() {
        let Some(owner) = targets[i] else { continue };
        let Some(props) = t.modules.get(usize::from(r.module)) else {
            continue;
        };
        let key = props.id.as_str();
        if key == "cooldown_up" {
            continue;
        }
        if props.kind != ModuleKind::Modifier && !matches!(key, "when_near" | "on_expire") {
            continue;
        }
        let emitter = id(t, rail[usize::from(owner)]);
        let owned = || {
            rail.iter()
                .enumerate()
                .filter(|(j, _)| targets[*j] == Some(owner))
        };
        let has = |k: &str| owned().any(|(_, m)| id(t, *m) == k);
        let before = |k: &str| owned().any(|(j, m)| j < i && id(t, *m) == k);
        // A caster cannot follow two simultaneous carriers. A trigger
        // starts a fresh stage, so its payload can take over in turn.
        let can_steer = || {
            let start = rail[..usize::from(owner)]
                .iter()
                .rposition(|r| {
                    t.modules
                        .get(usize::from(r.module))
                        .is_some_and(|m| matches!(m.kind, ModuleKind::Trigger(_)))
                })
                .map_or(0, |j| j + 1);
            !rail.iter().zip(targets).any(|(r, &target)| {
                target.is_some_and(|index| index < owner && usize::from(index) >= start)
                    && matches!(id(t, *r), "carry" | "warp")
            })
        };
        // Instant release has already consumed the Ball at contact.
        // A trailing rebound split without a payload is different: Sticky
        // takes away its bounces, leaving a standalone adhesive charge.
        let sticky = || {
            emitter == "ball"
                && has("sticky")
                && !owned().any(|(j, r)| {
                    matches!(id(t, *r), "on_impact" | "airburst" | "pulse")
                        || id(t, *r) == "on_bounce"
                            && rail[j + 1..].iter().any(|r| {
                                t.modules
                                    .get(usize::from(r.module))
                                    .is_some_and(|m| matches!(m.kind, ModuleKind::Delivery(_)))
                            })
                })
        };
        if is_split(key) {
            let joint = next_bounce[usize::from(owner) + 1].filter(|j| *j < i);
            let n = &mut levels[usize::from(owner)][usize::from(joint.is_some())];
            *n = n.saturating_add(1);
            active[i] = *n < MAX_RAYS;
            if let Some(j) = joint
                && (emitter != "ball" || !has("bounce") || sticky())
            {
                active[i] = false;
                active[j] = false;
            }
            continue;
        }
        let sticky = sticky();
        let element = owned()
            .rev()
            .find(|(_, m)| id(t, **m) == "element")
            .and_then(|(_, m)| m.material);
        let grows = || {
            let prior = owned().filter(|(j, m)| *j < i && id(t, **m) == key).count() as u16;
            crate::sim::enhancement_grows(t, rail[usize::from(owner)], key, prior, |k| {
                if k == "sticky" { sticky } else { has(k) }
            })
        };
        let replaces_paint = || {
            owned()
                .rev()
                .find(|(_, m)| id(t, **m) == "create_terrain")
                .is_some_and(|(_, m)| m.material != rail[usize::from(owner)].material)
        };
        let substance = element
            .and_then(|m| t.mat(m))
            .map_or("", |m| m.name.as_str());
        let well = has("black_hole") || has("repulsion") || has("vortex_core");
        let field = well || has("volcano");
        if (key == "on_expire" && emitter != "gas" || key == "when_near" && emitter == "line")
            && !field
        {
            // Dropping just the joint would fire its payload immediately.
            // Keep the entire unconnected branch editable and free instead.
            active[i..].fill(false);
            break;
        }
        let cut = has("transmute") || has("shatter") || has("dig");
        active[i] = match family(key) {
            "stamp_row" => false,
            "carry" | "warp" if !can_steer() => false,
            "flight" | "well" | "element" | "create_terrain" | "transmute" | "vapor"
                if owned().any(|(j, m)| j > i && family(id(t, *m)) == family(key)) =>
            {
                false
            }
            "proximity" | "flight" | "bounce" | "homing_drift" | "boomerang" | "shed_echo"
            | "sticky"
                if emitter != "ball" =>
            {
                false
            }
            "vapor" if emitter == "gas" && element.is_some() => false,
            "sticky" if !sticky => false,
            "dig" | "bounce" if sticky => false,
            "shatter" if has("transmute") => false,
            "dig" if emitter != "ball" && (has("transmute") || has("shatter")) => false,
            "create_terrain" if emitter == "brush" && (cut || !replaces_paint()) => false,
            "element" if emitter == "brush" && has("trail") && substance == "Fire" => false,
            "element"
                if emitter == "brush"
                    && !has("trail")
                    && !matches!(substance, "Ice" | "Electricity")
                    && (cut
                        || replaces_paint()
                        || element == rail[usize::from(owner)].material) =>
            {
                false
            }
            "element" if emitter == "liquid" && element == rail[usize::from(owner)].material => {
                false
            }
            "trail" if emitter == "line" && element.is_some() => false,
            "trail"
                if emitter == "liquid"
                    && matches!(
                        substance,
                        "Fire" | "Gunpowder" | "Brimstone" | "Electricity"
                    ) =>
            {
                false
            }
            "duration_up" => {
                emitter == "gas"
                    || field
                    || has("short_fuse")
                    || has("timed_fuse")
                    || matches!(emitter, "brush" | "liquid") && has("when_near")
                    || owned().any(|(_, m)| family(id(t, *m)) == "vapor")
            }
            "range_up" | "size_up" => grows(),
            "force_up" => {
                has("carry") && can_steer()
                    || !matches!(emitter, "brush" | "gas" | "liquid")
                    || has("explosive")
                    || emitter == "gas" && !matches!(substance, "" | "Ice" | "Snow")
                    || well && grows()
            }
            "power_up" => {
                has("explosive")
                    || !(emitter == "brush"
                        || emitter == "gas" && matches!(substance, "" | "Ice" | "Snow"))
            }
            "carry" | "warp" | "dig" | "shatter" | "explosive" | "proximity" | "trail"
            | "volcano" | "shed_echo" | "homing_drift" | "boomerang" | "sticky" => !before(key),
            "phase_step" => owned().filter(|(j, m)| *j < i && id(t, **m) == key).count() < 3,
            _ => true,
        };
        // A terminal fan spends an existing rebound and cannot split
        // instant or stationary emissions. Leave unfinished drafts editable.
        if props.mods.iter().any(|s| matches!(s, StatMod::Copies(_)))
            && i > 0
            && id(t, rail[i - 1]) == "on_bounce"
            && targets[i - 1] == Some(owner)
            && (emitter != "ball"
                || !has("bounce") && !has("bouncy") && !has("abyssal_homing") && !has("float_rune"))
        {
            active[i] = false;
            active[i - 1] = false;
        }
    }
    active
}
