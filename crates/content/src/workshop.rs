//! Convert retired recipes when importing share codes or editing old saves.
//! Raw storage bytes keep the original module addresses.
use sim::tables::ModuleKind;
use sim::{MatId, ModuleRef, Spellbook, Tables, workshop_rune};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkshopUpgradeError {
    Invalid,
    Unsupported,
}

use WorkshopUpgradeError::{Invalid, Unsupported};

/// `true` means the draft changed. Validate the source and the full proposed
/// replacement before committing any changes to the caller's in-memory book.
/// An editor using pre-emitter tables (e.g. the UI walker) retains its grammar.
pub fn upgrade_workshop_book(
    t: &Tables,
    book: &mut Spellbook,
) -> Result<bool, WorkshopUpgradeError> {
    drop_free_splits(t, book);
    sim::validate_spellbook(t, book).map_err(|_| Invalid)?;
    if sim::workshop_book(t, book) {
        return Ok(false);
    }
    let current = |r: &ModuleRef| {
        let m = &t.modules[usize::from(r.module)];
        workshop_rune(m) || m.id == "stamp_row"
    };
    let mut candidate = book.clone();
    for spell in candidate.spells.iter_mut().chain(&mut candidate.ultimates) {
        if spell.0.iter().all(current) {
            continue;
        }
        let original = &spell.0;
        let mut next = Vec::new();
        let modern = sim::uses_emitters(t, original);
        let targets = sim::rune_targets(t, original);
        for (i, &r) in original.iter().enumerate() {
            let m = &t.modules[usize::from(r.module)];
            if modern {
                // An earlier fixed fan could be shadowed. Do not resurrect it
                // as extra levels when importing an old rail.
                if matches!(
                    m.id.as_str(),
                    "twin_fork" | "triple_cast" | "cluster_nova" | "starburst_ring"
                ) && targets[i].is_none()
                {
                    continue;
                }
                let owns = |key: &str| {
                    targets[i].is_some()
                        && original.iter().zip(targets).any(|(r, owner)| {
                            owner == targets[i] && t.modules[usize::from(r.module)].id == key
                        })
                };
                if m.id == "proximity" {
                    if !owns("ball") || owns("on_impact") {
                        continue;
                    }
                    // Preserve ordinary mine recipes with a single surface
                    // payload. Do not guess how to join an existing chain.
                    if original[i + 1..].iter().all(|v| {
                        matches!(
                            t.modules[usize::from(v.module)].id.as_str(),
                            "explosive"
                                | "shatter"
                                | "element"
                                | "size_up"
                                | "force_up"
                                | "power_up"
                                | "knockback_surge"
                        )
                    }) && i + 1 < original.len()
                    {
                        append(t, &mut next, "when_near line", None)?;
                        continue;
                    }
                    return Err(Unsupported);
                }
                if m.id == "on_impact" && owns("proximity") && owns("ball") {
                    append(t, &mut next, "when_near", None)?;
                    continue;
                }
                if m.id == "shed_echo"
                    && original.iter().zip(targets).any(|(v, owner)| {
                        owner == targets[i]
                            && matches!(
                                t.modules[usize::from(v.module)].kind,
                                ModuleKind::Trigger(_)
                            )
                    })
                {
                    return Err(Unsupported);
                }
            }
            if !modern && m.kind == ModuleKind::Modifier {
                // A dangling prefix would become active on the preceding
                // emitter. Refuse this ambiguous interpretation.
                if targets[i].is_none() {
                    return Err(Unsupported);
                }
                continue;
            }
            if matches!(m.id.as_str(), "brine" | "miasma" | "steam" | "aether") {
                let owner = targets[i].ok_or(Unsupported)?;
                if t.modules[usize::from(original[usize::from(owner)].module)].id != "gas" {
                    // A late gas burst on a projectile becomes a second stage.
                    // A pre-existing downstream group would change its timing.
                    if i + 1 != original.len() {
                        return Err(Unsupported);
                    }
                    append(t, &mut next, "on_impact gas", None)?;
                }
            }
            expand(t, &mut next, r)?;
            if !modern && matches!(m.kind, ModuleKind::Delivery(_)) {
                // Legacy modifiers look ahead. Reattach each to exactly the
                // same delivery before switching to suffix notation.
                for (j, &prefix) in original[..i].iter().enumerate() {
                    if targets[j] == Some(i as u8)
                        && t.modules[usize::from(prefix.module)].kind == ModuleKind::Modifier
                    {
                        expand(t, &mut next, prefix)?;
                    }
                }
            }
        }
        spell.0 = next;
    }
    sim::validate_spellbook(t, &candidate).map_err(|_| Invalid)?;
    if !sim::workshop_book(t, &candidate) {
        return Err(Unsupported);
    }
    *book = candidate;
    Ok(true)
}

/// Until SIM 39 a Split stopped at four levels, and further ones did nothing and cost nothing. Now
/// they count. Takes them out of a book that they put over budget, so that every spell stays what it
/// was. `true` if it changed. Call it on every book from storage, a share code or a file, before
/// validating it.
pub fn drop_free_splits(t: &Tables, book: &mut Spellbook) -> bool {
    const PAID: usize = 4;
    let over = |b: &Spellbook| sim::book_points(t, b) > sim::BOOK_MAX_PTS;
    let known = |s: &sim::SpellRef| s.0.iter().all(|r| usize::from(r.module) < t.modules.len());
    if !book.spells.iter().chain(&book.ultimates).all(known) || !over(book) {
        return false;
    }
    let id = |r: &ModuleRef| t.modules[usize::from(r.module)].id.as_str();
    let mut next = book.clone();
    for spell in next.spells.iter_mut().chain(&mut next.ultimates) {
        let targets = sim::rune_targets(t, &spell.0);
        // Levels at launch and on a rebound are counted apart.
        let mut levels = std::collections::BTreeMap::new();
        let mut keep = Vec::with_capacity(spell.0.len());
        for (i, r) in spell.0.iter().enumerate() {
            let mut kept = true;
            if matches!(id(r), "split" | "split_ring")
                && let Some(owner) = targets.get(i).copied().flatten()
            {
                let rebound = spell.0[usize::from(owner)..i]
                    .iter()
                    .any(|r| id(r) == "on_bounce");
                let n = levels.entry((owner, rebound)).or_insert(0);
                *n += 1;
                kept = *n <= PAID;
            }
            keep.push(kept);
        }
        let mut keep = keep.into_iter();
        spell.0.retain(|_| keep.next().unwrap_or(true));
    }
    if next == *book || over(&next) {
        return false;
    }
    *book = next;
    true
}

/// `*` carries the original binding. Only named modern runes can be emitted.
/// Numeric stencil rows are inserted through the simulator's checked helper.
fn append(
    t: &Tables,
    out: &mut Vec<ModuleRef>,
    recipe: &str,
    bound: Option<MatId>,
) -> Result<(), WorkshopUpgradeError> {
    for token in recipe.split_whitespace() {
        let (key, material) = match token.split_once(':') {
            Some((id, "*")) => (id, Some(bound.ok_or(Unsupported)?)),
            Some((id, name)) => (
                id,
                Some(MatId(
                    t.materials
                        .iter()
                        .position(|m| m.name == name)
                        .and_then(|i| u8::try_from(i).ok())
                        .ok_or(Unsupported)?,
                )),
            ),
            None => (token, None),
        };
        let module = t
            .modules
            .iter()
            .position(|m| m.id == key && workshop_rune(m))
            .and_then(|i| u8::try_from(i).ok())
            .ok_or(Unsupported)?;
        if out.len() >= sim::SPELL_MAX_MODULES {
            return Err(Invalid);
        }
        out.push(ModuleRef { module, material });
    }
    Ok(())
}

fn expand(t: &Tables, out: &mut Vec<ModuleRef>, r: ModuleRef) -> Result<(), WorkshopUpgradeError> {
    let m = &t.modules[usize::from(r.module)];
    if workshop_rune(m) || m.id == "stamp_row" {
        out.push(r);
        return Ok(());
    }
    // These are editable approximations of retired combined effects.
    let recipe = match m.id.as_str() {
        "spark_bolt" => "ball straight element:Fire",
        "canister" => "ball lob",
        "lobbed_bomb" => "ball explosive",
        "flask" => "ball element:*",
        "alchemical_deluge" => "ball element:* size_up size_up",
        "crumble_wave" => "ball shatter",
        "tectonic_quake" => "ball shatter explosive size_up",
        "fault_cleaver" => "ball shatter explosive",
        "meteor_orb" => "ball explosive size_up power_up",
        "singularity_collapse" => "ball black_hole explosive",
        "rune_mine" => "ball when_near line explosive",
        "twin_fork" => "split",
        "triple_cast" => "split split",
        "cluster_nova" => "split split split split",
        "starburst_ring" => "split_ring split_ring split_ring split_ring",
        "shed_echo" => "pulse ball",
        "ricochet_saw" => "ball straight bounce bounce bounce",
        "tunnel_drill" => "line dig",
        "abyssal_drill" => "line dig range_up range_up",
        "carving_lance" => "line dig force_up",
        "obliteration_beam" => "line dig range_up range_up power_up size_up",
        "lightning_arc" => "line element:Electricity",
        "transmute_orb" | "petrify_wave" => "ball transmute:*",
        "runic_painter" => "brush:*",
        "world_brush" => "brush:* size_up range_up",
        "runic_bridge" => "line create_terrain:*",
        "bastion_dome" | "earth_pillar" | "boulder_drop" | "worldforge_monolith" => {
            "ball create_terrain:*"
        }
        "acid_geyser" => "liquid:*",
        "material_brush" => match r.material.and_then(|id| t.mat(id)) {
            Some(mat) if mat.name == "ToxicGas" => "gas element:Oil",
            Some(mat) if mat.phase == sim::Phase::Liquid => "liquid:*",
            _ => "brush:*",
        },
        "miasma_vent" => "gas element:Oil",
        "aether_plume" => "gas element:ArcaneFlux",
        "brine_sinker" => "ball on_impact gas element:Acid",
        "tempest_burst" => "ball on_impact gas element:Water",
        "miasma" => "element:Oil",
        "aether" => "element:ArcaneFlux",
        "brine" => "element:Acid",
        "steam" => "element:Water",
        "cryo" => "element:Ice",
        "lightning" => "element:Electricity",
        "rail_lens" => "straight",
        "heavy_mortar" => "lob force_up size_up",
        "float_rune" => "weightless bounce bounce",
        "bouncy" => "bounce bounce bounce",
        "abyssal_homing" => "homing_drift bounce bounce bounce bounce bounce",
        "digging_aura" | "burrow_mole" => "dig",
        "material_trail" => "element:* trail",
        "brimstone_wake" => "element:* trail dig",
        "vortex_core" => "black_hole",
        "knockback_surge" => "force_up",
        "cataclysm_charge" => "power_up size_up force_up",
        _ => return Err(Unsupported),
    };
    append(t, out, recipe, r.material)?;
    let shape = match m.id.as_str() {
        "runic_bridge" => 2,
        "bastion_dome" => 3,
        "earth_pillar" | "worldforge_monolith" => 1,
        _ => return Ok(()),
    };
    let before = out.len();
    sim::set_terrain_stamp(t, out, before - 1, sim::STAMP_PRESETS[shape].1);
    if out.len() != before + 8 {
        return Err(Invalid);
    }
    if m.id == "worldforge_monolith" {
        append(t, out, "size_up size_up", None)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn tables() -> &'static Tables {
        static TABLES: OnceLock<Tables> = OnceLock::new();
        TABLES.get_or_init(|| {
            crate::compile(&crate::load(&crate::builtin::files()).unwrap()).unwrap()
        })
    }

    fn book(t: &Tables, recipe: &str) -> Spellbook {
        let mut b = t.default_spellbook.clone();
        for s in b.spells.iter_mut().chain(&mut b.ultimates) {
            s.0.clear();
        }
        for token in recipe.split_whitespace() {
            let (id, material) = token.split_once(':').map_or((token, None), |(id, m)| {
                (
                    id,
                    Some(MatId(
                        t.materials.iter().position(|v| v.name == m).unwrap() as u8
                    )),
                )
            });
            b.spells[0].0.push(ModuleRef {
                module: t.modules.iter().position(|m| m.id == id).unwrap() as u8,
                material,
            });
        }
        b
    }

    #[test]
    fn old_prefixes_and_gas_are_upgraded_without_changing_the_raw_codec() {
        let t = tables();
        for (old, new) in [
            (
                "rail_lens canister bouncy lobbed_bomb",
                "ball lob straight ball explosive bounce bounce bounce",
            ),
            (
                "gas brine on_impact gas aether",
                "gas element:Acid on_impact gas element:ArcaneFlux",
            ),
            ("gas miasma", "gas element:Oil"),
            ("ball twin_fork", "ball split"),
            ("ball cluster_nova triple_cast", "ball split split"),
            (
                "ball starburst_ring",
                "ball split_ring split_ring split_ring split_ring",
            ),
            (
                "ball bounce on_bounce twin_fork",
                "ball bounce on_bounce split",
            ),
            ("ball shed_echo", "ball pulse ball"),
            ("ball proximity shatter", "ball when_near line shatter"),
            ("ball proximity on_impact gas", "ball when_near gas"),
            ("ball cataclysm_charge", "ball power_up size_up force_up"),
            ("ball steam", "ball on_impact gas element:Water"),
            (
                "miasma_vent timed_fuse aether_plume",
                "gas element:Oil timed_fuse gas element:ArcaneFlux",
            ),
        ] {
            let old = book(t, old);
            let code = crate::spellbook_code(&old);
            assert_eq!(
                crate::spellbook_from_bytes(&crate::spellbook_bytes(&old), t),
                Ok(old)
            );
            let mut upgraded = crate::decode_spellbook_code(&code, t).unwrap();
            assert_eq!(upgraded, book(t, new));
            assert_eq!(
                crate::decode_spellbook_doc_code(&code, t).unwrap().book,
                upgraded
            );
            let (report, converted) = crate::import_spellbook_doc_code(&code, t).unwrap();
            assert!(converted);
            assert_eq!(report.doc.book, upgraded);
            assert_eq!(upgrade_workshop_book(t, &mut upgraded), Ok(false));
        }
    }

    #[test]
    fn current_spells_and_every_byte_of_their_stencils_stay_intact() {
        let t = tables();
        let mut b = book(t, "gas element:Acid");
        b.ultimates[0] = book(t, "line create_terrain:Ice").spells[0].clone();
        sim::set_terrain_stamp(t, &mut b.ultimates[0].0, 1, 0xffaaff11_0000ff80);
        let raw = b.clone();
        assert_eq!(upgrade_workshop_book(t, &mut b), Ok(false));
        assert_eq!(b, raw);
        b.spells[0] = book(t, "gas miasma").spells[0].clone();
        assert_eq!(upgrade_workshop_book(t, &mut b), Ok(true));
        assert_eq!(b.ultimates, raw.ultimates);
    }

    #[test]
    fn invalid_and_overbudget_conversions_are_atomic() {
        let t = tables();
        for bad in [
            "world_brush:Metal",
            "petrify_wave:Metal",
            "gas brine on_impact",
        ] {
            let mut b = book(t, "miasma_vent");
            b.ultimates[1] = book(t, bad).spells[0].clone();
            if bad == "gas brine on_impact" {
                b.ultimates[1].0[0].module = u8::MAX;
            }
            let original = b.clone();
            let code = crate::spellbook_code(&b);
            assert!(crate::decode_spellbook_code(&code, t).is_err());
            assert!(crate::decode_spellbook_doc_code(&code, t).is_err());
            assert!(crate::decode_spellbook_doc_code_lenient(&code, t).is_err());
            assert!(upgrade_workshop_book(t, &mut b).is_err());
            assert_eq!(b, original);
        }
        let mut b = book(t, &format!("ball {}", "bouncy ".repeat(35)));
        assert!(sim::validate_spellbook(t, &b).is_ok());
        let original = b.clone();
        assert!(upgrade_workshop_book(t, &mut b).is_err());
        assert_eq!(b, original);
    }

    /// Two books that SIM 38 wrote and accepted. The first is worth 95 points there, with free
    /// levels past the fourth in four spells. The second is worth 29.
    const OLD_FULL: &str = "arb2.02084f6c64206f7665720b3a005b005b005b005b005c005c005c0042005a005a000b3a004400440020005b005b005b005b005b005b005c000c3b005b005b005b005b005b005b003f004c004c004c004c000f3a005b005b005b005b005b005b005b005b005b005b0009003c0041011042000a3a00550042004d004d004d004d004d0059005900063c0041011a4c004c004c004c00023d01024c0004";
    const OLD_SMALL: &str = "arb2.02084f6c642066697473073a005b005b005b005b005b005c00013d0102023a004200023c00410110023b003f00013a00013a0004";

    #[test]
    fn an_old_book_loses_its_free_split_levels_only_where_they_would_not_fit() {
        let t = tables();
        let rails =
            |b: &Spellbook| -> Vec<_> { (0..7).map(|i| b.slot(i).unwrap().0.0.clone()).collect() };
        let recipe = |r: &str| crate::starter::recipe(t, 0, r).unwrap().0;
        let full = crate::decode_spellbook_code(OLD_FULL, t).unwrap();
        assert_eq!(sim::book_points(t, &full), 95, "worth what it was");
        let fan = "split split split split";
        let expect = [
            // The fourth level set the shape, so the later Ring never showed.
            format!("ball {fan} explosive power_up power_up"),
            format!("ball bounce bounce on_bounce {fan}"),
            format!("line {fan} dig range_up range_up range_up range_up"),
            format!("ball {fan} on_impact gas element:Oil explosive"),
        ];
        for (rail, want) in rails(&full).iter().zip(&expect) {
            assert_eq!(*rail, recipe(want), "{want}");
        }
        // Every way in gives the same book, and storage keeps the smaller one.
        let hex = OLD_FULL.strip_prefix("arb2.").unwrap();
        let bytes: Vec<u8> = (0..hex.len() / 2)
            .map(|i| u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).unwrap())
            .collect();
        let doc = crate::decode_spellbook_doc(&bytes, t).unwrap();
        assert_eq!(doc.book, full);
        assert_eq!(
            crate::profile::decode_stored_book(&bytes, t).unwrap().book,
            full
        );
        assert_eq!(crate::decode_spellbook_doc_code(OLD_FULL, t).unwrap(), doc);

        // With points to spare the levels stay, and count now.
        let small = crate::decode_spellbook_code(OLD_SMALL, t).unwrap();
        assert_eq!(
            rails(&small)[0],
            recipe("ball split split split split split split_ring")
        );
        assert_eq!(sim::book_points(t, &small), 31);
        let mut again = small.clone();
        assert!(!drop_free_splits(t, &mut again));
    }

    /// A book that is over budget for another reason is left as it is, to be refused as before.
    #[test]
    fn an_impossible_book_is_not_trimmed_into_a_legal_one() {
        let t = tables();
        let mut b = book(t, &format!("ball{}", " split".repeat(6)));
        b.spells[1] = b.spells[0].clone();
        b.spells[1].0.extend(
            crate::starter::recipe(t, 0, &format!("ball{}", " power_up".repeat(110)))
                .unwrap()
                .0
                .drain(1..),
        );
        let before = b.clone();
        assert!(!drop_free_splits(t, &mut b));
        assert_eq!(b, before);
    }
}

#[cfg(test)]
mod why {
    use super::*;
    #[test]
    fn why_old_books_are_not_converted() {
        let set = crate::load(&crate::builtin::files()).unwrap();
        let t = crate::compile(&set).unwrap();
        for b in crate::spellbooks(&set, &t).unwrap() {
            let mut whole = b.clone();
            println!("WHY {}: {:?}", b.name, upgrade_workshop_book(&t, &mut whole));
            let mut sum = 0;
            for slot in 0..sim::SLOTS as u8 {
                let mut one = b.clone();
                for i in 0..sim::SLOTS as u8 {
                    if i != slot {
                        one.slot_mut(i).unwrap().0.0.clear();
                    }
                }
                let r = upgrade_workshop_book(&t, &mut one);
                let pts = sim::spell_points(&t, &one.slot(slot).unwrap().0.0);
                if r.is_ok() {
                    sum += pts;
                }
                println!("WHY   {} spell {}: {r:?}, {pts} points", b.name, slot + 1);
            }
            println!("WHY   {} converted spells: {sum} points", b.name);
        }
    }
}
