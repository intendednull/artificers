//! Canonical Runebreak keyword glossary and plain-English descriptions for statuses,
//! rune roles, materials, runes, and swift utilities.
//!
//! Used by `UiModel` to populate two-tier [`crate::Tooltip`] payloads and by the Bevy
//! tooltip renderer to expand keyword keys into crisp 1-line definitions.

/// One canonical glossary entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeywordEntry {
    pub key: &'static str,
    pub summary: &'static str,
}

/// Core Runebreak keywords expanded at the bottom of tooltips.
pub const GLOSSARY: &[KeywordEntry] = &[
    // Statuses & hazards
    KeywordEntry {
        key: "Wet",
        summary: "Douses fire and halves Burn damage, but doubles Shock damage.",
    },
    KeywordEntry {
        key: "Oiled",
        summary: "Slick footing (+15% move speed), but doubles Burn damage and ignites fiercely.",
    },
    KeywordEntry {
        key: "Burning",
        summary: "Deals 10 Burn damage at turn start and spreads fire to nearby fuel.",
    },
    KeywordEntry {
        key: "Frozen",
        summary: "Chilled and brittle; slippery footing and vulnerable to shatter.",
    },
    KeywordEntry {
        key: "Acid",
        summary: "Corrodes Stone, Dirt, Wood, and Metal, and deals contact damage.",
    },
    KeywordEntry {
        key: "Shocked",
        summary: "Conducted electrical surge; deals double damage to Wet targets.",
    },
    KeywordEntry {
        key: "Corroding",
        summary: "Acid stain dealing 8 damage at turn start while eating through defenses.",
    },
    KeywordEntry {
        key: "Chilled",
        summary: "Cold stain that slows movement and leaves surfaces icy.",
    },
    KeywordEntry {
        key: "Slimed",
        summary: "Sticky coating that detonates violently on Arcane Flux or Electricity.",
    },
    KeywordEntry {
        key: "Choking",
        summary: "Toxic cloud that suffocates artificers and flash-ignites on sparks.",
    },
    KeywordEntry {
        key: "Polymorphed",
        summary: "Transformed by Hex Ooze into a fragile creature until the stain fades.",
    },
    // Rune roles & spellbook rules
    KeywordEntry {
        key: "Apex",
        summary: "High-power rune exclusive to Ultimate slots (U1/U2).",
    },
    KeywordEntry {
        key: "Delivery",
        summary: "Launches the spell into the arena (Bolt, Bomb, Flask, Arc, Saw, Drill).",
    },
    KeywordEntry {
        key: "Modifier",
        summary: "Alters the next Delivery rune in the chain (copies, bounce, trail, crater).",
    },
    KeywordEntry {
        key: "Trigger",
        summary: "Casts the next rune in the chain on impact, timer expiry, or arc apex.",
    },
    KeywordEntry {
        key: "Swift",
        summary: "Instant free utility cast that does not end your turn.",
    },
    KeywordEntry {
        key: "Legendary",
        summary: "Ultimate spell slot (U1/U2) with a 20 pt cap and Apex rune access.",
    },
    // Sudden Death
    KeywordEntry {
        key: "Lava Tide",
        summary: "Sudden Death calamity: rising lava floods the arena from below each round.",
    },
    // Material phases
    KeywordEntry {
        key: "Solid",
        summary: "Rigid terrain that holds its shape until blasted, melted, or corroded.",
    },
    KeywordEntry {
        key: "Powder",
        summary: "Granular material that falls under gravity and piles into slopes.",
    },
    KeywordEntry {
        key: "Liquid",
        summary: "Fluid that flows into basins, layers by density, and stains artificers.",
    },
    KeywordEntry {
        key: "Gas",
        summary: "Light vapor that rises, drifts with wind, and fades over time.",
    },
    KeywordEntry {
        key: "Energy",
        summary: "Short-lived reactive energy that ignites fuel or floods conductors.",
    },
];

/// Looks up a keyword's 1-line plain-English definition (case-insensitive).
pub fn lookup(key: &str) -> Option<&'static str> {
    GLOSSARY
        .iter()
        .find(|e| e.key.eq_ignore_ascii_case(key))
        .map(|e| e.summary)
}

/// Plain-English 1-line reaction/property summary for a material by its catalog name.
pub fn material_summary(name: &str) -> &'static str {
    match name {
        "Air" => "Empty open space.",
        "Bedrock" => "Indestructible ancient foundation that anchors the arena.",
        "Stone" => "Dense, blast-resistant rock; slowly corroded by Acid.",
        "Dirt" => "Soft earth that blasts easily and crumbles into falling Sand.",
        "Wood" => "Flammable planks that catch fire and burn down into hot Embers.",
        "Metal" => "Blast-resistant conductive alloy; Acid reacts with it into Toxic Gas.",
        "Ice" => "Low-friction slippery solid that melts into Water under heat.",
        "Crystal" => "Fragile luminescent solid that shatters cleanly under blasts.",
        "BouncyShroom" => {
            "High-bounce fungal cushion that launches projectiles and ignites under sustained heat."
        }
        "Sand" => "Loose falling grains that pile into slopes and vitrify into Crystal in Lava.",
        "Gunpowder" => {
            "Volatile black powder that chain-detonates on Fire, Embers, Lava, or Electricity."
        }
        "Ember" => "Glowing hot cinders that ignite fuel, burn on contact, and cool into Ash.",
        "Snow" => "Light wind-drifting powder that melts into Water and douses small flames.",
        "Brimstone" => {
            "Sulfurous powder that burns with sticky flames, vents Toxic Gas, and hisses in Water."
        }
        "Ash" => "Light inert soot left behind after fires burn out.",
        "Water" => "Conducts Electricity, quenches Lava into Stone, douses Fire, and applies Wet.",
        "Oil" => {
            "Floats atop Water, makes footing slick, stains Oiled, and burns fiercely on ignition."
        }
        "Acid" => {
            "Eats through Stone, Dirt, Wood, Ice, and Metal (forming Toxic Gas) while corroding targets."
        }
        "Lava" => {
            "Heavy molten rock dealing heavy Burn damage; cools into Stone and Steam in Water."
        }
        "Slime" => {
            "Viscous clinging gel that explodes violently on contact with Arcane Flux or Electricity."
        }
        "ArcaneFlux" => "Volatile luminescent fluid that detonates Slime on contact.",
        "HexOoze" => "Mystic magenta ooze brewed for chaotic alchemical traps.",
        "Smoke" => "Rising dark plume that drifts with wind and dissipates over time.",
        "Steam" => "Hot rising vapor from quenched heat; condenses back to Water on Ice.",
        "ToxicGas" => {
            "Lingering poison cloud that drifts in wind and flash-ignites on sparks or flame."
        }
        "OilVapor" => "Volatile fuel mist that flash-detonates on Fire, Embers, or Electricity.",
        "Fire" => {
            "Short-lived flame that ignites Wood, Oil, Brimstone, and Gunpowder, and burns on contact."
        }
        "Electricity" => {
            "High-voltage surge that floods connected Water and Metal, detonates Gunpowder, and shocks targets."
        }
        _ => "Reactive falling-sand material.",
    }
}

/// Human-friendly display title for a material name (`BouncyShroom` -> `"Bouncy Shroom"`).
pub fn material_title(name: &str) -> &'static str {
    match name {
        "BouncyShroom" => "Bouncy Shroom",
        "ArcaneFlux" => "Arcane Flux",
        "HexOoze" => "Hex Ooze",
        "ToxicGas" => "Toxic Gas",
        "OilVapor" => "Oil Vapor",
        _ => "",
    }
}

/// Plain-English 1-line effect and related keyword keys for a Spellcraft rune id.
pub fn module_summary(id: &str) -> (&'static str, &'static [&'static str]) {
    match id {
        // Deliveries
        "spark_bolt" => (
            "Fast low-gravity bolt that sparks flammable fuel on impact.",
            &["Delivery", "Burning"],
        ),
        "canister" => (
            "Inert lobbed shell with no blast — cheap carrier for Trigger payloads.",
            &["Delivery", "Trigger"],
        ),
        "lobbed_bomb" => (
            "Heavy arcing bomb that carves a crater and blasts nearby targets. Hazard: self-blast at close range.",
            &["Delivery"],
        ),
        "flask" | "alchemical_flask" => (
            "Glass flask that shatters on impact, flooding the area with its bound material.",
            &["Delivery", "Liquid"],
        ),
        "material_brush" => (
            "Sprays a directed stream of your bound material to build cover or coat terrain.",
            &["Delivery"],
        ),
        "lightning_arc" | "arc_lightning" => (
            "Instant electrical bolt that floods connected Water and Metal conductors.",
            &["Delivery", "Shocked", "Wet"],
        ),
        "ricochet_saw" => (
            "Spinning blade that ricochets off walls up to 3 times. Hazard: can bounce back at you.",
            &["Delivery"],
        ),
        "tunnel_drill" => (
            "Short-range borer that carves a clean tunnel through solid rock.",
            &["Delivery", "Solid"],
        ),
        "rune_mine" => (
            "Proximity mine that arms where it lands and detonates when approached. Hazard: arms near caster too.",
            &["Delivery"],
        ),
        // Triggers
        "on_impact" => (
            "Triggers the next rune in the chain the moment the delivery hits terrain or an artificer.",
            &["Trigger"],
        ),
        "timed_fuse" => (
            "Triggers the next rune in the chain after a 1.5s fuse delay.",
            &["Trigger"],
        ),
        "airburst" => (
            "Triggers the next rune in the chain at the top of the projectile's arc.",
            &["Trigger"],
        ),
        // Modifiers
        "triple_cast" => (
            "Splits the next delivery into 3 projectiles in an 18-degree fan.",
            &["Modifier", "Delivery"],
        ),
        "bouncy" => (
            "Adds 3 lively bounces to the next delivery before it detonates.",
            &["Modifier"],
        ),
        "heavy_mortar" | "heavy_payload" => (
            "Steeper arc with +50% crater radius and +75% knockback impulse.",
            &["Modifier"],
        ),
        "knockback_surge" => (
            "Trades damage (-30%) for massive +160% knockback to launch foes into hazards.",
            &["Modifier"],
        ),
        "material_trail" => (
            "Drizzles a stream of your bound material behind the projectile in flight.",
            &["Modifier"],
        ),
        "cryo" => (
            "Chills the impact zone, freezing Water into Ice and leaving slippery frost.",
            &["Modifier", "Frozen"],
        ),
        "digging_aura" => (
            "Carves a tunnel ahead of the projectile as it travels through terrain.",
            &["Modifier", "Solid"],
        ),
        "homing_drift" => (
            "Gently curves the projectile toward nearby artificers within 85 px.",
            &["Modifier"],
        ),
        // Apex Runes (Ultimate-only)
        "cluster_nova" | "apex_nova" => (
            "Apex scatter: splits the next delivery into a 5-way 36-degree barrage.",
            &["Apex", "Modifier", "Legendary"],
        ),
        "cataclysm_charge" => (
            "Apex blast: +100% crater, +160% knockback, and +50% damage. Hazard: extreme self-blast risk.",
            &["Apex", "Modifier", "Legendary"],
        ),
        "abyssal_homing" => (
            "Apex seeker: +5 bounces, +30% damage, and aggressive 190 px target tracking.",
            &["Apex", "Modifier", "Legendary"],
        ),
        "brimstone_wake" => (
            "Apex drill-trail: burrows through rock while pouring bound Lava, Acid, or fuel. Hazard: burns ground behind cast.",
            &["Apex", "Modifier", "Legendary"],
        ),
        "meteor_orb" | "apex_meteor" => (
            "Apex delivery: colossal falling meteor that obliterates terrain in a massive blast. Hazard: extreme crater.",
            &["Apex", "Delivery", "Legendary"],
        ),
        "alchemical_deluge" => (
            "Apex flask: unleashes a 360-cell flood of your bound material across the battlefield.",
            &["Apex", "Delivery", "Legendary"],
        ),
        // Tier 1 Noita Runes (`Juice-2` / `SB-4`, indices 26..=31)
        "short_fuse" => (
            "Triggers the next rune in the chain after a rapid 0.5s fuse delay.",
            &["Trigger"],
        ),
        "rail_lens" => (
            "Flattens trajectory to 10% gravity with +20% direct-hit damage for laser-straight shots.",
            &["Modifier"],
        ),
        "twin_fork" => (
            "Splits the next delivery into 2 projectiles in a wide 44-degree fork.",
            &["Modifier", "Delivery"],
        ),
        "float_rune" | "float" => (
            "Removes gravity for weightless flight and adds 2 wall bounces.",
            &["Modifier"],
        ),
        "abyssal_drill" => (
            "Apex borer: carves a deep 150 px tunnel straight through solid rock.",
            &["Apex", "Delivery", "Solid", "Legendary"],
        ),
        "starburst_ring" => (
            "Apex ring: fires 5 copies evenly in a full radial starburst.",
            &["Apex", "Modifier", "Legendary"],
        ),
        // Tier 2 Noita Runes (`Juice-2` / `SB-5`, indices 32..=37)
        "on_bounce" => (
            "Triggers the next rune on each of the first 3 bounces (or on final impact if it never bounced).",
            &["Trigger"],
        ),
        "phase_step" => (
            "Warps the cast point up to 48 px forward along your aim line, firing cleanly past thin cover.",
            &["Modifier"],
        ),
        "boomerang" => (
            "Pulls the projectile back along its launch line to curve around cover. Hazard: can return to sender.",
            &["Modifier"],
        ),
        "transmute_orb" => (
            "Apex orb: converts terrain in a 20 px radius on impact into your bound material.",
            &["Apex", "Delivery", "Legendary"],
        ),
        "vortex_core" => (
            "Apex gravity well: pulls nearby artificers and projectiles within 88 px toward the shot in flight.",
            &["Apex", "Modifier", "Legendary"],
        ),
        "shed_echo" => (
            "Apex carpet-bomb: drops up to 3 reduced echo copies straight down along the shot's flight path.",
            &["Apex", "Modifier", "Legendary"],
        ),
        _ => ("Runic spell component.", &[]),
    }
}

/// Plain-English 1-line effect and related keyword keys for a Swift utility id.
pub fn utility_summary(id: &str) -> (&'static str, &'static [&'static str]) {
    match id {
        "blink_step" => (
            "Short-range teleport (75 px) through hazards and thin walls.",
            &["Swift"],
        ),
        "bridge_wood" | "painters_bridge" => (
            "Paints a sturdy 38 px Wood plank across gaps for instant footing.",
            &["Swift", "Solid"],
        ),
        "bridge_ice" => (
            "Paints a slick 38 px Ice bridge for fast slides or quenching flames.",
            &["Swift", "Frozen"],
        ),
        "vine_grapple" | "grapple_hook" => (
            "Fires a 105 px grapple line to pull yourself onto ledges or away from pits.",
            &["Swift"],
        ),
        "gust_wave" => (
            "Shoves nearby foes, projectiles, powders, and gases away with a 70 px wind blast.",
            &["Swift"],
        ),
        "cleanse_splash" => (
            "Douses yourself in Water to extinguish Burning and wash off stains.",
            &["Swift", "Wet"],
        ),
        _ => (
            "Instant utility cast that does not end your turn.",
            &["Swift"],
        ),
    }
}

/// Plain-English summary for an artificer's active stain badge.
pub fn stain_summary(stain: &str) -> &'static str {
    lookup(stain).unwrap_or("Active elemental stain affecting this artificer.")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn core_keywords_present_and_case_insensitive() {
        let required = [
            "Wet",
            "Oiled",
            "Burning",
            "Frozen",
            "Acid",
            "Shocked",
            "Apex",
            "Delivery",
            "Modifier",
            "Trigger",
            "Swift",
            "Lava Tide",
            "Legendary",
            "Solid",
            "Powder",
            "Liquid",
            "Gas",
        ];
        for key in required {
            let def = lookup(key).unwrap_or_else(|| panic!("missing keyword {key}"));
            assert!(!def.is_empty(), "empty summary for {key}");
            assert_eq!(lookup(&key.to_lowercase()), Some(def));
        }
    }

    #[test]
    fn every_builtin_module_has_bespoke_tooltip_summary() {
        let files = content::builtin::files();
        let set = content::load(&files).expect("builtin content loads");
        let tables = content::compile(&set).expect("builtin content compiles");
        assert!(
            tables.modules.len() >= 38,
            "expected at least 38 modules in content/modules.ron, got {}",
            tables.modules.len()
        );

        for m in &tables.modules {
            let (summary, kws) = module_summary(&m.id);
            assert_ne!(
                summary, "Runic spell component.",
                "module {:?} fell back to generic tooltip summary",
                m.id
            );
            assert!(!summary.is_empty(), "module {:?} has empty summary", m.id);
            assert!(!kws.is_empty(), "module {:?} has no tooltip keywords", m.id);
            for k in kws {
                assert!(
                    lookup(k).is_some(),
                    "module {:?} references unknown keyword {:?}",
                    m.id,
                    k
                );
            }
        }

        // Verify the 5 refreshed Juice-2 stat tooltips match content/modules.ron.
        assert!(module_summary("heavy_mortar").0.contains("+50% crater"));
        assert!(module_summary("heavy_mortar").0.contains("+75% knockback"));
        assert!(
            module_summary("knockback_surge")
                .0
                .contains("+160% knockback")
        );
        assert!(
            module_summary("cataclysm_charge")
                .0
                .contains("+100% crater")
        );
        assert!(
            module_summary("cataclysm_charge")
                .0
                .contains("+160% knockback")
        );
        assert!(module_summary("cataclysm_charge").0.contains("+50% damage"));
        assert!(module_summary("abyssal_homing").0.contains("+30% damage"));
        assert!(module_summary("abyssal_homing").0.contains("190 px"));
        assert!(
            module_summary("alchemical_deluge")
                .0
                .contains("360-cell flood")
        );
    }
}
