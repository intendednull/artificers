//! Canonical Artificers keyword glossary and plain-English descriptions for statuses,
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

/// Core Artificers keywords expanded at the bottom of tooltips.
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
        summary: "Deals Burn damage twice a second: through your own turn, or all the time in a Live Trial. Ignites fuel. Different kinds of damage add up; of one kind only the strongest counts.",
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
        summary: "Wet targets take double Shock damage.",
    },
    KeywordEntry {
        key: "Corroding",
        summary: "Acid deals Corrode damage during your turn or throughout a Live Trial.",
    },
    KeywordEntry {
        key: "Chilled",
        summary: "Cold stain that slows your walk, in your own next turn too.",
    },
    KeywordEntry {
        key: "Slimed",
        summary: "Sticky coating that detonates violently on Arcane Flux or Electricity.",
    },
    KeywordEntry {
        key: "Choking",
        summary: "Toxic gas deals Choke damage and flash-ignites on sparks.",
    },
    KeywordEntry {
        key: "Polymorphed",
        summary: "Transformed by Hex Ooze into a fragile creature until the stain fades.",
    },
    // Rune roles & spellbook rules
    KeywordEntry {
        key: "Apex",
        summary: "Part of a classic recipe, usable in any shortcut.",
    },
    KeywordEntry {
        key: "Enhancement",
        summary: "Select an enhancement on the rail to spend or refund points one level at a time.",
    },
    KeywordEntry {
        key: "Emitter",
        summary: "An emitter shapes the cast. A modifier after it changes what happens.",
    },
    KeywordEntry {
        key: "Delivery",
        summary: "Choose a Ball, Line, Gas, Liquid or Brush, then add modifiers.",
    },
    KeywordEntry {
        key: "Modifier",
        summary: "Changes how an emitter works. Place the modifier after it.",
    },
    KeywordEntry {
        key: "Fork",
        summary: "An older way to split a cast across several rays.",
    },
    KeywordEntry {
        key: "Split",
        summary: "Each level adds one ray. The rays share the spell: two have half of it each. Choose Fan or Ring.",
    },
    KeywordEntry {
        key: "Trigger",
        summary: "Connects this emission to the next one. Place the trigger between the two emitters.",
    },
    KeywordEntry {
        key: "Swift",
        summary: "Select Swift, aim, then cast. It has its own cooldown and leaves your spell available.",
    },
    KeywordEntry {
        key: "Ultimate",
        summary: "A spell with weight 9 or more. Greater direct impact, longer recovery.",
    },
    // Terrain-Flux core verbs & durability
    KeywordEntry {
        key: "Create",
        summary: "Forges new physical terrain (bridges, pillars, boulders, domes, or painted walls) into the arena.",
    },
    KeywordEntry {
        key: "Dig",
        summary: "Bores tunnels or beams through terrain up to its power rating; stops at harder armor like Metal or Bedrock.",
    },
    KeywordEntry {
        key: "Paint",
        summary: "Draws freehand terrain strokes directly onto the arena within your reach ring and ink budget.",
    },
    KeywordEntry {
        key: "Durability",
        summary: "Terrain hardness tiers: Loose (Sand) < Brittle (Wood/Ice/Crystal) < Sturdy (Stone) < Armored (Metal) < Bedrock.",
    },
    KeywordEntry {
        key: "Collapse",
        summary: "Shatters solid structures into cascading rubble and landslides that bury or drop targets.",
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
        summary: "Plain gas is a neutral white cloud. Add Element for reactive mists. Some sink and some rise.",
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
        "Lava" => "The worst thing to stand in; cools into Stone and Steam in Water.",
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

/// Only exact shipped recipes have a catalog name. An edited spell in the
/// same position must never inherit aiming instructions for a different shot.
pub(crate) fn breach_hint(name: &str) -> Option<&'static str> {
    Some(match name {
        "Fire Drill" => "Bore through the first wall and leave a trail of fire.",
        "Wire Cutter" | "Breach" => "Aim straight through a wall to carve a firing lane.",
        "Solvent" | "Scouring Mist" => "Wash a cloud over the surface to wear away a wide patch.",
        "Magma Lance" => "Aim straight through a wall to carve a firing lane.",
        "Thunder Cleaver" => "Hit the shelf under a rival to cut a shaft and drop them.",
        "Mole Acid" => "Lob slightly upward to reach a wall and eat through it with acid.",
        "Mole Shatter" => "Aim level at stone to turn it into a falling pile of sand.",
        "Gale Breach" => "Lob at stone cover to blast open a firing lane and ignite nearby clouds.",
        _ => return None,
    })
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

/// Human-friendly display name for any material (`"BouncyShroom"` -> `"Bouncy Shroom"`,
/// single-word names like `"Stone"` returned unchanged).
pub fn material_display(name: &str) -> &str {
    let t = material_title(name);
    if t.is_empty() { name } else { t }
}

/// Short captions shared by the Element picker, cast summary and inspectors.
/// Raw material keys remain unchanged for links, saves, keyboard and QA.
pub fn gas_effect(material: &str) -> &'static str {
    match material {
        "Oil" | "Gunpowder" | "Brimstone" => "Combustible vapor",
        "Acid" => "Corrosive conducting fog",
        "Slime" | "HexOoze" => "Choking conducting fog",
        "Water" => "Hot steam",
        "ArcaneFlux" => "Lifting cloud",
        "Ice" | "Snow" => "Freezing mist",
        "Electricity" => "Charged fog with lightning",
        "Fire" | "Lava" => "Burning vapor",
        _ => "Neutral white plume",
    }
}

/// Residue is replaced by an explicit Create Terrain coating.
pub fn gas_residue(material: &str) -> Option<&'static str> {
    Some(match material {
        "Slime" | "HexOoze" => "film",
        "Gunpowder" | "Brimstone" | "Snow" => "grains",
        "Lava" => "embers",
        _ => return None,
    })
}

pub fn liquid_replacement(material: &str) -> bool {
    matches!(
        material,
        "Water" | "Oil" | "Acid" | "Slime" | "HexOoze" | "Lava" | "ArcaneFlux"
    )
}

pub fn element_effect(emitter: &str, material: &str) -> &'static str {
    if emitter == "gas" {
        return gas_effect(material);
    }
    match (emitter, material) {
        ("liquid", "Electricity") => "Electrify the jet",
        ("liquid", "Ice" | "Snow") => "Chill the jet",
        ("liquid", "Gunpowder" | "Brimstone") => "Powder down the center",
        ("liquid", "Fire") => "Burning jet",
        ("liquid", _) => "Replace the liquid",
        ("brush", "Ice") => "Paint ice and chill",
        ("brush", "Electricity") => "Paint and discharge",
        (_, "Ice") => "Release ice and chill",
        (_, "Electricity") => "Discharge lightning",
        ("brush", _) => "Replace brush material",
        ("line", _) => "Lay along the line",
        ("ball", _) => "Spill on impact",
        _ => "Choose an emitter",
    }
}

/// Plain-English 1-line effect and related keyword keys for a Spellcraft rune id.
pub fn module_summary(id: &str) -> (&'static str, &'static [&'static str]) {
    match id {
        "ball" => (
            "Launch one projectile. Add Bounce for ricochets or Dig to bore through rock.",
            &["Emitter"],
        ),
        "line" => (
            "Reach straight along your aim. Dig cuts a channel. Create Terrain builds at the far end.",
            &["Emitter"],
        ),
        "gas" => (
            "Channel a neutral white plume. Choose Element to make steam, acid fog, fuel vapor or other clouds.",
            &["Emitter", "Gas"],
        ),
        "liquid" => (
            "Direct a stream of liquid. Select the material to spray. Try it after Ball and On Impact.",
            &["Emitter", "Liquid"],
        ),
        "brush" => (
            "Drag a stroke inside your reach. Select a material or add Dig to carve a path.",
            &["Emitter", "Paint"],
        ),
        "dig" => (
            "Cut through terrain. Try Ball for a moving drill or Line for an instant tunnel.",
            &["Dig"],
        ),
        "create_terrain" => (
            "Build in empty space. Select the material and draw a shape for Ball or Line.",
            &["Create"],
        ),
        "element" => (
            "Choose the element for this emission. Ice chills and Electricity delivers a shock. Select again to change it for free.",
            &["Modifier"],
        ),
        "explosive" => ("Set off a blast at the point of contact.", &["Modifier"]),
        "trail" => (
            "Lay down your chosen element along the path of the spell.",
            &["Modifier"],
        ),
        "bounce" => (
            "Add one rebound. End with On Bounce and Split for a cascade. Sticky prevents rebounds.",
            &["Modifier"],
        ),
        "miasma" => (
            "Release violet gas that catches fire from sparks or blasts.",
            &["Gas", "Burning"],
        ),
        "aether" => (
            "Release a buoyant cloud that lifts players and projectiles.",
            &["Gas"],
        ),
        "brine" => (
            "A sinking mist that wets targets and conducts lightning.",
            &["Gas", "Wet"],
        ),
        "steam" => (
            "Surround your target with a cloud of scalding steam.",
            &["Gas"],
        ),
        "lightning" => (
            "Send electricity through connected conductors, including Brine.",
            &["Shocked"],
        ),
        "black_hole" => (
            "Draw nearby players and projectiles toward a gravity well. Extend its life with Duration.",
            &["Modifier"],
        ),
        "volcano" => (
            "Erupt periodically at the target. Invest in Duration to keep it active.",
            &["Modifier"],
        ),
        "range_up" => (
            "Add 20% of base reach, flight speed or drilling distance per level.",
            &["Enhancement"],
        ),
        "size_up" => (
            "Add 20% of base size. Select an emitter to see the actual width.",
            &["Enhancement"],
        ),
        "duration_up" => (
            "Add one turn to a field or cloud. Before Fuse, each level also adds 5s.",
            &["Enhancement"],
        ),
        "cooldown_up" => (
            "Remove up to 5s of recovery per level, down to 1.2s. Extra levels are idle and free.",
            &["Enhancement"],
        ),
        "transmute" => (
            "Turn existing terrain into a material you choose. Empty space stays empty.",
            &["Modifier"],
        ),
        "shatter" => (
            "Break terrain into loose rubble. Try it under a ledge.",
            &["Collapse"],
        ),
        "straight" => (
            "Fly straight. The Ball ignores wind and gravity.",
            &["Modifier"],
        ),
        "weightless" => (
            "Drift with the wind on a floating trajectory.",
            &["Modifier"],
        ),
        "lob" => (
            "Give the Ball a heavier arc with 150% gravity.",
            &["Modifier"],
        ),
        "repulsion" => (
            "Push nearby players and projectiles away. Duration keeps the field active.",
            &["Modifier"],
        ),
        "pulse" => (
            "Release every 40 px and at the end. Up to three pulses, plus one per Range level. Short paths may release fewer.",
            &["Trigger"],
        ),
        "force_up" => (
            "Add 20% to knockback, a gravity field's pull or push, or Carry movement. Nothing throws faster than 720 px/s sideways. Beyond that, Force adds height and helps hits that are slanted or a little off.",
            &["Enhancement"],
        ),
        "power_up" => (
            "Add 20% direct and blast damage. Terrain and environmental reactions keep their own damage.",
            &["Enhancement"],
        ),
        "split" | "split_ring" => (
            "Add one ray per level. The rays share the spell: two have half of it each. Choose a Fan or Ring. Try Split after On Bounce.",
            &["Modifier", "Split"],
        ),
        "carry" => (
            "Move with your spell. Ride a Ball, grapple with a Line, lift in Gas, recoil from Liquid or dash along a Brush stroke.",
            &["Modifier"],
        ),
        "warp" => (
            "Jump to where the spell ends, even in mid-air. The silhouette shows where. A cross means the jump is blocked.",
            &["Modifier"],
        ),
        "sticky" => (
            "Attach a Ball to the first surface or player for 0.3s. Pair it with Fuse for a timed charge. Sticky overrides Bounce and Dig.",
            &["Modifier"],
        ),
        "when_near" => (
            "Release the next emission when a player approaches a resting Ball, cloud, pool, stroke or field. Range extends detection.",
            &["Trigger"],
        ),
        "on_expire" => (
            "Release the next emission once when a cloud or field ends. A field takes priority over a cloud.",
            &["Trigger"],
        ),
        "proximity" => (
            "Turn a Ball into a mine. It arms next turn or after 1s in practice. Anyone nearby can set it off, including you.",
            &["Modifier"],
        ),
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
            "Start another emission where this one lands or ends.",
            &["Trigger"],
        ),
        "timed_fuse" => (
            "Long waits 1.5s from cast. Each Duration level before Fuse adds 5s.",
            &["Trigger"],
        ),
        "airburst" => (
            "Release the next emission at the top of a Ball’s arc.",
            &["Trigger"],
        ),
        // Modifiers
        "triple_cast" => (
            "Spread a cast across three rays in a narrow fan.",
            &["Fork"],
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
        // Multiple rays, force and archived recipes
        "cluster_nova" | "apex_nova" => (
            "Send five rays through a 36-degree fan.",
            &["Modifier", "Fork"],
        ),
        "cataclysm_charge" => (
            "Adds +100% crater, +160% knockback, and +50% damage. Watch for your own blast.",
            &["Modifier"],
        ),
        "abyssal_homing" => (
            "Adds +5 bounces, +30% damage, and aggressive 190 px target tracking.",
            &["Modifier"],
        ),
        "brimstone_wake" => (
            "Burrows through rock while pouring bound Lava, Acid, or fuel. Hazard: burns ground behind cast.",
            &["Modifier"],
        ),
        "meteor_orb" | "apex_meteor" => (
            "Apex delivery: colossal falling meteor that obliterates terrain in a massive blast. Hazard: extreme crater.",
            &["Apex", "Delivery", "Ultimate"],
        ),
        "alchemical_deluge" => (
            "Apex flask: unleashes a torrential 640-cell flood of your bound material across the arena.",
            &["Apex", "Delivery", "Ultimate"],
        ),
        // Tier 1 Noita Runes (`Juice-2` / `SB-4`, indices 26..=31)
        "short_fuse" => (
            "Short waits 0.5s from cast. Each Duration level before Fuse adds 5s.",
            &["Trigger"],
        ),
        "rail_lens" => (
            "Flattens gravity to 10% and boosts direct damage (+20%) for laser-straight snipes.",
            &["Modifier"],
        ),
        "twin_fork" => ("Split one cast into two rays in a wide V.", &["Fork"]),
        "float_rune" | "float" => (
            "Removes gravity and adds 2 wall bounces so shots glide cleanly through tunnels.",
            &["Modifier"],
        ),
        "abyssal_drill" => (
            "Apex long-range borer (150 px) that slices straight through Stone walls; stops at Metal.",
            &["Apex", "Delivery", "Dig", "Durability"],
        ),
        "starburst_ring" => (
            "Fire five rays evenly around the cast point.",
            &["Modifier", "Fork"],
        ),
        // Tier 2 Noita Runes (`Juice-2` / `SB-5`, indices 32..=37)
        "on_bounce" => (
            "Release a payload on bounce. End with Split to divide the Ball at each rebound.",
            &["Trigger"],
        ),
        "phase_step" => (
            "Shift the launch point forward by 48 px, up to 128 px. Brush gains that much reach.",
            &["Modifier", "Paint"],
        ),
        "boomerang" => (
            "Curve the Ball back toward you after the top of its arc.",
            &["Modifier"],
        ),
        "transmute_orb" => (
            "Apex alchemical orb that transmutes existing terrain in a 28 px radius into your bound material.",
            &["Apex", "Delivery", "Create"],
        ),
        "vortex_core" => (
            "A gravity well that yanks nearby artificers and loose terrain inward in an 88 px radius.",
            &["Modifier"],
        ),
        "shed_echo" => (
            "Drop falling copies of a Ball along its flight path.",
            &["Modifier"],
        ),
        // Terrain-Flux Runes (indices 38..=51)
        "runic_bridge" => (
            "Instantly projects a 120x10 span of bound terrain along your aim to cross chasms or block fire.",
            &["Delivery", "Create", "Durability"],
        ),
        "earth_pillar" => (
            "Bolt that raises a 22x92 terrain column from impact, lifting and launching anyone on top.",
            &["Delivery", "Create"],
        ),
        "boulder_drop" => (
            "Heavy lobbed boulder that knocks foes back, then drops a huge 24 px radius terrain mass.",
            &["Delivery", "Create", "Collapse"],
        ),
        "worldforge_monolith" => (
            "Apex colossal 40x176 pillar rising from impact to crush ceilings and launch targets sky-high.",
            &["Apex", "Delivery", "Create"],
        ),
        "burrow_mole" => (
            "Tunnels up to 130 px straight through Stone before triggering payload; stops at Metal or Bedrock.",
            &["Modifier", "Dig", "Durability"],
        ),
        "carving_lance" => (
            "Instant 210 px excavating beam that slices through Stone, shoves foes, and scatters hot Embers.",
            &["Delivery", "Dig", "Durability"],
        ),
        "acid_geyser" => (
            "High-volume 420-cell directional hose of corrosive Acid or volatile fluid to dissolve bunkers.",
            &["Delivery", "Acid", "Dig"],
        ),
        "obliteration_beam" => (
            "Apex 380x28 cataclysmic beam that vaporizes even armored Metal walls and leaves blazing Embers.",
            &["Apex", "Delivery", "Dig", "Durability"],
        ),
        "crumble_wave" => (
            "Lobbed seismic shockwave that shatters Stone and brittle terrain into collapsing rubble.",
            &["Delivery", "Collapse", "Durability"],
        ),
        "fault_cleaver" => (
            "Bolt that splits a jagged 140 px vertical fissure downward, shattering floors into falling rubble.",
            &["Delivery", "Collapse", "Dig"],
        ),
        "tectonic_quake" => (
            "Apex seismic catastrophe: expands a 64 px shatter wave that breaks even Metal into a landslide.",
            &["Apex", "Delivery", "Collapse", "Durability"],
        ),
        "singularity_collapse" => (
            "Apex vortex bomb that pulls foes and debris inward before tearing an armor-piercing crater.",
            &["Apex", "Delivery", "Collapse", "Dig"],
        ),
        "bastion_dome" => (
            "Lobs a protective 38 px radius ring bunker of bound terrain around the landing spot.",
            &["Delivery", "Create", "Durability"],
        ),
        "petrify_wave" => (
            "Transmutes existing terrain in a 30 px radius into Stone, armored Metal, or solid rock (never fills Air).",
            &["Delivery", "Create", "Durability"],
        ),
        // Terrain-Flux Freehand Paint Runes (indices 52..=53)
        "runic_painter" => (
            "Freehand terrain brush! Drag within 180 px reach to paint up to 220 px of bound material (no Metal).",
            &["Delivery", "Paint", "Create"],
        ),
        "world_brush" => (
            "Apex colossal freehand brush (380 px reach, 560 px ink) — paints huge walls, even armored Metal!",
            &["Apex", "Delivery", "Paint", "Create", "Durability"],
        ),
        // Reactive Gas Fluid Runes (indices 54..=57)
        "miasma_vent" => (
            "Breathe a stream of violet Miasma. Use a blast-to-ignite combo, a spark or fire to send a flame wave through the cloud.",
            &["Delivery", "Gas", "Burning"],
        ),
        "brine_sinker" => (
            "Lob a canister of lime Brine. The mist sinks, wets and chokes foes, boils into steam and conducts lightning arcs back to you.",
            &["Delivery", "Gas", "Choking", "Shocked"],
        ),
        "aether_plume" => (
            "Spray a rising cyan Aether cloud. It lifts players and shots, blasts downward when lit and condenses to snow under cold.",
            &["Delivery", "Gas", "Frozen"],
        ),
        "tempest_burst" => (
            "Lob a canister of scalding Steam. The blast launches artificers, clouds and shots in every direction.",
            &["Apex", "Delivery", "Gas"],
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
            "Paints a sturdy 56x7 Wood plank across gaps for instant footing.",
            &["Swift", "Create", "Solid"],
        ),
        "bridge_ice" => (
            "Paints a slick 56x7 Ice bridge for fast slides or quenching flames.",
            &["Swift", "Create", "Frozen"],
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

    /// Every Lava tooltip expands Burning, so the rule is said there, once.
    #[test]
    fn burning_states_how_often_the_world_hurts() {
        assert_eq!(
            sim::TICKS_PER_SECOND / sim::DAMAGE_TICK,
            2,
            "the text says twice"
        );
        assert!(lookup("Burning").unwrap().contains("twice a second"));
        assert!(!material_summary("Lava").contains("twice a second"));
    }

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
            "Fork",
            "Trigger",
            "Swift",
            "Lava Tide",
            "Ultimate",
            "Solid",
            "Powder",
            "Liquid",
            "Gas",
            "Create",
            "Dig",
            "Paint",
            "Durability",
            "Collapse",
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
            tables.modules.len() >= 54,
            "expected at least 54 modules in content/modules.ron, got {}",
            tables.modules.len()
        );

        for m in tables.modules.iter().filter(|m| m.id != "stamp_row") {
            let (summary, kws) = module_summary(&m.id);
            assert_ne!(
                summary, "Runic spell component.",
                "module {:?} fell back to generic tooltip summary",
                m.id
            );
            assert!(!summary.is_empty(), "module {:?} has empty summary", m.id);
            assert!(!kws.is_empty(), "module {:?} has no tooltip keywords", m.id);
            let is_fork = m
                .mods
                .iter()
                .any(|m| matches!(m, sim::tables::StatMod::Copies(n) if *n > 1));
            assert_eq!(
                kws.contains(&"Fork") || kws.contains(&"Split"),
                is_fork,
                "{}",
                m.id
            );
            for k in kws {
                assert!(
                    lookup(k).is_some(),
                    "module {:?} references unknown keyword {:?}",
                    m.id,
                    k
                );
            }
        }

        // Verify the refreshed stat tooltips match content/modules.ron.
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
                .contains("640-cell flood")
        );

        // Verify gas delivery & glossary tooltips mention the core reactive gas verbs.
        assert!(lookup("Gas").unwrap().contains("cloud"));
        assert!(lookup("Gas").unwrap().contains("mist"));
        assert!(lookup("Gas").unwrap().to_lowercase().contains("some sink"));
        assert!(lookup("Gas").unwrap().contains("some rise"));
        assert!(module_summary("miasma_vent").0.contains("cloud"));
        assert!(module_summary("miasma_vent").0.contains("blast-to-ignite"));
        assert!(module_summary("brine_sinker").0.contains("mist"));
        assert!(
            module_summary("brine_sinker")
                .0
                .contains("conducts lightning arcs")
        );
        assert!(module_summary("aether_plume").0.contains("cloud"));
        assert!(
            module_summary("aether_plume")
                .0
                .contains("condenses to snow")
        );
        assert!(
            module_summary("tempest_burst")
                .0
                .contains("launches artificers")
        );
    }

    #[test]
    fn all_juice2_and_terrain_flux_runes_have_rich_summaries() {
        let ids = [
            // Juice-2 Noita runes (26..=37)
            "short_fuse",
            "rail_lens",
            "twin_fork",
            "float_rune",
            "abyssal_drill",
            "starburst_ring",
            "on_bounce",
            "phase_step",
            "boomerang",
            "transmute_orb",
            "vortex_core",
            "shed_echo",
            // Terrain-Flux runes (38..=53)
            "runic_bridge",
            "earth_pillar",
            "boulder_drop",
            "worldforge_monolith",
            "burrow_mole",
            "carving_lance",
            "acid_geyser",
            "obliteration_beam",
            "crumble_wave",
            "fault_cleaver",
            "tectonic_quake",
            "singularity_collapse",
            "bastion_dome",
            "petrify_wave",
            "runic_painter",
            "world_brush",
            "miasma_vent",
            "brine_sinker",
            "aether_plume",
            "tempest_burst",
        ];
        for id in ids {
            let (summary, kws) = module_summary(id);
            assert_ne!(
                summary, "Runic spell component.",
                "rune `{id}` fell back to generic tooltip"
            );
            assert!(!kws.is_empty(), "rune `{id}` missing keywords");
            for &kw in kws {
                assert!(
                    lookup(kw).is_some(),
                    "rune `{id}` references unknown keyword `{kw}`"
                );
            }
        }
    }
}
