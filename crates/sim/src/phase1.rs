//! Phase 1 material and reaction tables built in Rust (CD §7 Phase 1), until track B1's compiled
//! RON content lands. Used by the CA scenario fixtures (`tests/ca/`), the INV-2 hash trail and
//! the `artificers-cli bench` arena. Numbers are first-pass tuning for B1 and Neon to start from, not canon.
//!
//! Ids are dense (`0..17`), not CD's `0..27`: fixtures and the harness address materials by
//! glyph and name only.

use crate::tables::ReactionProduct::Pixel;
use crate::tables::{
    AuxRole, BlastProps, Burn, FlagRules, MatProps, MatTags, ReactionEffect, ReactionRule,
    ReactionTable, SpawnAt, SpawnRule, Surface,
};
use crate::{CellFlags, FX_ONE, MatId, Phase, Tables};

/// Probability out of 10 000 as a [`ReactionRule::p`] threshold; 10 000 is certain.
const fn p(per10k: u32) -> u16 {
    if per10k >= 10_000 {
        u16::MAX
    } else {
        (per10k * 65_536 / 10_000) as u16
    }
}

// Dense ids of the stub (also the order of `materials`).
const AIR: MatId = MatId(0);
const STONE: MatId = MatId(2);
const DIRT: MatId = MatId(3);
const WOOD: MatId = MatId(4);
const METAL: MatId = MatId(5);
const ICE: MatId = MatId(6);
const GUNPOWDER: MatId = MatId(7);
const EMBER: MatId = MatId(8);
const WATER: MatId = MatId(9);
const OIL: MatId = MatId(10);
const ACID: MatId = MatId(11);
const LAVA: MatId = MatId(12);
const SMOKE: MatId = MatId(13);
const STEAM: MatId = MatId(14);
const FIRE: MatId = MatId(15);
const ELECTRICITY: MatId = MatId(16);
const N: u8 = 17;

/// Blast indices.
const BLAST_GUNPOWDER: u8 = 0;

fn rule(per10k: u32) -> ReactionRule {
    ReactionRule {
        verbs: Default::default(),
        p: p(per10k),
        a_becomes: None,
        b_becomes: None,
        a_flag: None,
        b_flag: None,
        a_aux: 0,
        b_aux: 0,
        spawn: Vec::new(),
        effect: None,
        sfx: None,
    }
}

fn spawn(mat: MatId, at: SpawnAt, per10k: u32) -> SpawnRule {
    SpawnRule {
        product: Pixel(mat),
        at,
        p: p(per10k),
    }
}

/// Audio classes used by the stub (indices into `TickStats::classes`).
pub mod sfx {
    pub const SIZZLE: u8 = 1;
    pub const FIZZ: u8 = 2;
    pub const IGNITE: u8 = 3;
    pub const ZAP: u8 = 4;
}

impl Tables {
    /// The 17 Phase 1 materials (CD §7) with their CD §2.2 reactions, as Rust data. See the
    /// module docs of `sim::phase1`. Its modules, utilities and default spellbook are those of
    /// [`Tables::minimal`].
    pub fn phase1_stub() -> Tables {
        let base = Tables::minimal();
        let air = base.materials[0].clone();
        let solid = |name: &str, glyph: u8, hardness: u8, tags: MatTags| MatProps {
            name: name.into(),
            glyph,
            phase: Phase::Solid,
            density: 255,
            hardness,
            tags,
            surface: Some(Surface {
                friction: 20,
                bounce: 0,
            }),
            obs_priority: 2,
            ..air.clone()
        };
        let mobile =
            |name: &str, glyph: u8, phase: Phase, density: u8, flow: u8, wind: u8| MatProps {
                name: name.into(),
                glyph,
                phase,
                density,
                flow,
                wind,
                obs_priority: 3,
                ..air.clone()
            };
        let materials = vec![
            air.clone(),
            solid("Bedrock", b'B', 255, MatTags::ANCHOR),
            solid("Stone", b'#', 120, MatTags::CORRODIBLE),
            solid("Dirt", b'd', 30, MatTags::CORRODIBLE | MatTags::SOFT),
            MatProps {
                burn: Some(Burn {
                    ticks_min: 150,
                    ticks_max: 240,
                    becomes: EMBER,
                    flame_p: p(600),
                    smoke_p: p(300),
                    smoke: Some(SMOKE),
                    dousable: true,
                }),
                ..solid("Wood", b'w', 40, MatTags::FLAMMABLE | MatTags::CORRODIBLE)
            },
            solid(
                "Metal",
                b'm',
                200,
                MatTags::CONDUCTIVE | MatTags::CORRODIBLE,
            ),
            solid(
                "Ice",
                b'i',
                40,
                MatTags::SLIPPERY | MatTags::MELTABLE | MatTags::CORRODIBLE,
            ),
            MatProps {
                tags: MatTags::EXPLOSIVE,
                ..mobile("Gunpowder", b'g', Phase::Powder, 150, 0, 0)
            },
            MatProps {
                tags: MatTags::IGNITER | MatTags::HAZARD,
                aux: AuxRole::Lifetime {
                    min: 90,
                    max: 180,
                    on_expire: AIR,
                },
                ..mobile("Ember", b'*', Phase::Powder, 140, 0, 0)
            },
            MatProps {
                tags: MatTags::CONDUCTIVE,
                ..mobile("Water", b'~', Phase::Liquid, 100, 6, 0)
            },
            MatProps {
                tags: MatTags::FLAMMABLE | MatTags::SLIPPERY,
                burn: Some(Burn {
                    ticks_min: 60,
                    ticks_max: 120,
                    becomes: AIR,
                    flame_p: p(1500),
                    smoke_p: p(500),
                    smoke: Some(SMOKE),
                    dousable: false,
                }),
                ..mobile("Oil", b'o', Phase::Liquid, 80, 5, 0)
            },
            MatProps {
                tags: MatTags::CORROSIVE | MatTags::HAZARD,
                aux: AuxRole::Budget(4),
                ..mobile("Acid", b'a', Phase::Liquid, 120, 4, 0)
            },
            MatProps {
                tags: MatTags::IGNITER | MatTags::HAZARD,
                ..mobile("Lava", b'L', Phase::Liquid, 200, 1, 0)
            },
            MatProps {
                // Mean life 65 536 / 110 ≈ 600 ticks = 10 s.
                aux: AuxRole::Decay {
                    p: 110,
                    on_expire: AIR,
                },
                ..mobile("Smoke", b's', Phase::Gas, 3, 0, 60)
            },
            MatProps {
                // Mean life ≈ 4 s.
                aux: AuxRole::Decay {
                    p: 270,
                    on_expire: AIR,
                },
                ..mobile("Steam", b'^', Phase::Gas, 2, 0, 40)
            },
            MatProps {
                tags: MatTags::IGNITER | MatTags::HAZARD,
                aux: AuxRole::Lifetime {
                    min: 12,
                    max: 30,
                    on_expire: AIR,
                },
                ..mobile("Fire", b'f', Phase::Energy, 1, 0, 30)
            },
            MatProps {
                tags: MatTags::HAZARD,
                aux: AuxRole::Lifetime {
                    min: 4,
                    max: 8,
                    on_expire: AIR,
                },
                ..mobile("Electricity", b'e', Phase::Energy, 0, 0, 0)
            },
        ];
        debug_assert_eq!(materials.len(), usize::from(N));

        let mut reactions = ReactionTable::empty(N);
        // Small standalone oracle used by the CA scenes and gas solver tests.
        use crate::tables::{
            Condensation, FieldReactions, HeatResponse, ReactionVerb as Verb, VaporChannel as Flow,
            VaporForm,
        };
        let f = &mut reactions.field;
        f.forms = vec![None; usize::from(N)];
        f.products = vec![None; usize::from(N)];
        f.products[usize::from(STEAM.0)] = Some(WATER);
        for (element, channel) in [
            (AIR, Flow::Neutral),
            (WATER, Flow::Steam),
            (ICE, Flow::Neutral),
            (OIL, Flow::Fuel),
            (ACID, Flow::Heavy),
            (FIRE, Flow::Flame),
            (LAVA, Flow::Flame),
            (ELECTRICITY, Flow::Heavy),
            (GUNPOWDER, Flow::Fuel),
        ] {
            f.forms[usize::from(element.0)] = Some(VaporForm {
                element,
                channel,
                settles: None,
                cold: element == ICE,
                corrosive: element == ACID,
            });
        }
        f.hot = FieldReactions::bit(FIRE) | FieldReactions::bit(LAVA);
        f.corrode_at = 170;
        f.corrode_hardness = 130;
        f.flame_above = 220;
        f.ignite_above = 1100;
        f.condensation = Some(Condensation {
            surface: ICE,
            into: WATER,
            amount: 400,
        });
        for (channel, verb, above) in [
            (Flow::Fuel, Verb::Ignite, 80),
            (Flow::Heavy, Verb::Heat, 200),
            (Flow::Buoyant, Verb::Ignite, 140),
        ] {
            f.heating[channel as usize] = Some(HeatResponse { verb, above });
        }
        f.classify_surfaces(&materials);
        let mut set = |a: MatId, b: MatId, r: ReactionRule| {
            reactions.rules[usize::from(a.0) * usize::from(N) + usize::from(b.0)] = Some(r);
        };
        let igniters = [FIRE, EMBER, LAVA];

        // Lava + Water → Stone + Steam (both rows, so whichever side is sampled reacts).
        set(
            LAVA,
            WATER,
            ReactionRule {
                a_becomes: Some(Pixel(STONE)),
                b_becomes: Some(Pixel(STEAM)),
                sfx: Some(sfx::SIZZLE),
                ..rule(5000)
            },
        );
        set(
            WATER,
            LAVA,
            ReactionRule {
                a_becomes: Some(Pixel(STEAM)),
                b_becomes: Some(Pixel(STONE)),
                sfx: Some(sfx::SIZZLE),
                ..rule(5000)
            },
        );
        // Water douses fire (and, through the BURNING stand-in, burning wood and oil).
        set(
            WATER,
            FIRE,
            ReactionRule {
                b_becomes: Some(Pixel(AIR)),
                spawn: vec![spawn(STEAM, SpawnAt::Adjacent, 3000)],
                sfx: Some(sfx::SIZZLE),
                ..rule(5000)
            },
        );
        set(
            FIRE,
            WATER,
            ReactionRule {
                a_becomes: Some(Pixel(STEAM)),
                sfx: Some(sfx::SIZZLE),
                ..rule(5000)
            },
        );
        set(
            EMBER,
            WATER,
            ReactionRule {
                a_becomes: Some(Pixel(STEAM)),
                sfx: Some(sfx::SIZZLE),
                ..rule(5000)
            },
        );
        // Burning: flammables catch from igniters.
        for ig in igniters {
            set(
                WOOD,
                ig,
                ReactionRule {
                    a_flag: Some(crate::tables::FlagOp::Set(CellFlags::BURNING)),
                    sfx: Some(sfx::IGNITE),
                    ..rule(300)
                },
            );
            set(
                OIL,
                ig,
                ReactionRule {
                    a_flag: Some(crate::tables::FlagOp::Set(CellFlags::BURNING)),
                    sfx: Some(sfx::IGNITE),
                    ..rule(2500)
                },
            );
        }
        // ... and igniters set them alight from their own side (a burning cell counts as Fire,
        // so this is also how fire spreads along a beam).
        for (ig, wood, oil) in [
            (FIRE, 3000, 10_000),
            (EMBER, 1000, 5000),
            (LAVA, 2000, 10_000),
        ] {
            for (b, per10k) in [(WOOD, wood), (OIL, oil)] {
                set(
                    ig,
                    b,
                    ReactionRule {
                        b_flag: Some(crate::tables::FlagOp::Set(CellFlags::BURNING)),
                        sfx: Some(sfx::IGNITE),
                        ..rule(per10k)
                    },
                );
            }
        }
        // Gunpowder chain detonation on fire, ember, lava, electricity.
        for ig in igniters.into_iter().chain([ELECTRICITY]) {
            set(
                GUNPOWDER,
                ig,
                ReactionRule {
                    a_becomes: Some(Pixel(AIR)),
                    effect: Some(ReactionEffect::Explode {
                        blast: BLAST_GUNPOWDER,
                    }),
                    ..rule(10_000)
                },
            );
        }
        // ... sampled from either side.
        for ig in igniters.into_iter().chain([ELECTRICITY]) {
            set(
                ig,
                GUNPOWDER,
                ReactionRule {
                    b_becomes: Some(Pixel(AIR)),
                    effect: Some(ReactionEffect::Explode {
                        blast: BLAST_GUNPOWDER,
                    }),
                    ..rule(10_000)
                },
            );
        }
        // Ice melts near heat.
        for (ig, per10k) in [(FIRE, 800), (EMBER, 400), (LAVA, 3000)] {
            set(
                ICE,
                ig,
                ReactionRule {
                    a_becomes: Some(Pixel(WATER)),
                    sfx: Some(sfx::SIZZLE),
                    ..rule(per10k)
                },
            );
        }
        set(
            STEAM,
            ICE,
            ReactionRule {
                a_becomes: Some(Pixel(WATER)),
                ..rule(1000)
            },
        );
        // Acid corrosion, spending budget.
        for (b, per10k, by) in [
            (STONE, 100, None),
            (DIRT, 600, None),
            (WOOD, 600, Some(SMOKE)),
            (METAL, 2000, Some(SMOKE)),
            (ICE, 1000, None),
        ] {
            set(
                ACID,
                b,
                ReactionRule {
                    a_aux: -1,
                    b_becomes: Some(Pixel(if b == ICE { WATER } else { AIR })),
                    spawn: by
                        .map(|m| vec![spawn(m, SpawnAt::Above, 2000)])
                        .unwrap_or_default(),
                    sfx: Some(sfx::FIZZ),
                    ..rule(per10k)
                },
            );
        }
        // Electricity floods conductors (Water, Metal).
        for b in [WATER, METAL] {
            set(
                ELECTRICITY,
                b,
                ReactionRule {
                    effect: Some(ReactionEffect::Conduct),
                    sfx: Some(sfx::ZAP),
                    ..rule(10_000)
                },
            );
            set(
                b,
                ELECTRICITY,
                ReactionRule {
                    effect: Some(ReactionEffect::Conduct),
                    sfx: Some(sfx::ZAP),
                    ..rule(10_000)
                },
            );
        }

        Tables {
            content_hash: 0x5048_4153_4531, // "PHASE1": a stand-in until B1 hashes real tables.
            materials,
            reactions,
            blasts: vec![BlastProps {
                name: "gunpowder_cell".into(),
                radius: 4,
                power: 60,
                damage: 6,
                impulse: 2 * FX_ONE,
                debris: None,
                ignite_pct: 0,
                halo_spawn: None,
                shatter: false,
            }],
            flags: FlagRules {
                burning_as: FIRE,
                charged_as: ELECTRICITY,
                charge_ticks: 20,
                chain_blast: Some(BLAST_GUNPOWDER),
                graded_band: 40,
            },
            ..base
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::Tables;

    #[test]
    fn stub_is_consistent() {
        let t = Tables::phase1_stub();
        assert_eq!(t.materials.len(), 17);
        assert_eq!(usize::from(t.reactions.n), t.materials.len());
        let mut glyphs: Vec<u8> = t.materials.iter().map(|m| m.glyph).collect();
        glyphs.sort_unstable();
        glyphs.dedup();
        assert_eq!(glyphs.len(), 17, "glyphs are unique");
        assert!(crate::validate_spellbook(&t, &t.default_spellbook).is_ok());
    }
}
