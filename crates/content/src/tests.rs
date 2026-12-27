//! Tests over the shipped `content/` and the compiler's validation.

use sim::tables::{AuxRole, CalamityProps, ReactionEffect, StatMod, StatusKind};
use sim::{Calamity, MatId, validate_spellbook};

use crate::schema::{Aux, ContentSet, Name, Tag};
use crate::{ContentError, Files, builtin, compile, load, load_presentation, spellbooks};

fn shipped() -> ContentSet {
    load(&builtin::files()).unwrap_or_else(|e| panic!("{e:#?}"))
}

fn mat_id(t: &sim::Tables, name: &str) -> MatId {
    MatId(t.materials.iter().position(|m| m.name == name).unwrap() as u8)
}

fn errors_of(set: &ContentSet) -> Vec<ContentError> {
    compile(set).expect_err("content should be rejected")
}

fn has(errors: &[ContentError], pred: impl Fn(&ContentError) -> bool) -> bool {
    errors.iter().any(pred)
}

// --------------------------------------------------------------------------------- shipped data

#[test]
fn shipped_content_loads_and_compiles() {
    let set = shipped();
    let t = compile(&set).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(t.materials.len(), 28);
    assert_ne!(t.content_hash, 0);
    assert_eq!(t.content_hash, t.compute_content_hash());
    assert_eq!(t.statuses.len(), 9);
    for (i, s) in t.statuses.iter().enumerate() {
        assert_eq!(s.kind as usize, i, "statuses indexed by StatusKind");
    }
}

#[test]
fn shipped_presentation_loads() {
    let set = shipped();
    let p = load_presentation(&builtin::files(), &set).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(p.theme.color("noir.void"), Some("#090A0F"));
    assert_eq!(p.render.player_colors.len(), 6);
    // Every sfx class has a patch of the same name.
    for class in &set.sfx_classes {
        assert!(
            p.audio.patches.iter().any(|pa| &pa.name == class),
            "no patch for sfx class {class}"
        );
    }
}

#[test]
fn render_ron_shading_extensions() {
    let set = shipped();
    let files = builtin::files();
    let p = load_presentation(&files, &set).unwrap_or_else(|e| panic!("{e:#?}"));
    assert_eq!(p.render.occlusion_steps, vec![(2, 12), (5, 24), (10, 35)]);
    assert!(
        p.render
            .warm_rim
            .as_ref()
            .is_some_and(|w| !w.with.is_empty())
    );
    assert!(p.render.backdrop.is_some());
    assert_eq!(p.render.rain.layers.len(), 2);
    assert!(
        p.render
            .lighting
            .as_ref()
            .is_some_and(|l| l.explosion_frames == 10)
    );
    assert!(
        p.render
            .juice
            .as_ref()
            .is_some_and(|j| j.hitstop_ms == (25, 45))
    );
    let stone = set.materials.iter().find(|m| m.name == "Stone").unwrap();
    assert_eq!(stone.render.pattern, Some(Name("Coarse".into())));

    // A bad tint colour and an unknown warm-rim material are both rejected.
    let mut bad = files.clone();
    let text = bad["render.ron"]
        .replace(r##"(Oil, "#38284D")"##, r#"(Oil, "violet")"#)
        .replace("with: [Wood, Dirt]", "with: [Wood, Mud]")
        .replace(r##"arc_color: "#E4C07A""##, r#"arc_color: "amber""#);
    bad.insert("render.ron".into(), text);
    let errors = load_presentation(&bad, &set).expect_err("should be rejected");
    assert!(has(
        &errors,
        |e| matches!(e, ContentError::Invalid { message, .. } if message.contains("violet"))
    ));
    assert!(has(
        &errors,
        |e| matches!(e, ContentError::UnknownName { name, .. } if name == "Mud")
    ));
    assert!(has(
        &errors,
        |e| matches!(e, ContentError::Invalid { message, .. } if message.contains("amber"))
    ));

    // The fields are optional: a render.ron without them still loads.
    let mut old = files.clone();
    let cut = old["render.ron"].find("  // Neon's C1 review").unwrap();
    let text = format!("{})\n", &old["render.ron"][..cut]);
    old.insert("render.ron".into(), text);
    let p = load_presentation(&old, &set).unwrap_or_else(|e| panic!("{e:#?}"));
    assert!(p.render.occlusion_steps.is_empty() && p.render.backdrop.is_none());
    assert!(p.render.lighting.is_none() && p.render.juice.is_none());
}

#[test]
fn audio_ron_never_reaches_content_hash() {
    // audio.ron (synth patches and the G1 director section) is presentation: editing it must not
    // change content_hash, hence sim_id. Replace it wholesale and the hash is identical.
    let hash = |files: &Files| compile(&load(files).unwrap()).unwrap().content_hash;
    let shipped_files = builtin::files();
    assert!(shipped_files["audio.ron"].contains("director:"));
    let mut edited = shipped_files.clone();
    edited.insert("audio.ron".into(), "Audio(patches: [])".into());
    assert_eq!(hash(&shipped_files), hash(&edited));
    edited.remove("audio.ron");
    assert_eq!(hash(&shipped_files), hash(&edited));
}

#[test]
fn render_ron_never_reaches_content_hash() {
    // The C3 lighting/juice tunables are presentation: dropping them leaves content_hash alone.
    let hash = |files: &Files| compile(&load(files).unwrap()).unwrap().content_hash;
    let shipped_files = builtin::files();
    let mut edited = shipped_files.clone();
    let cut = shipped_files["render.ron"]
        .find("  // Neon's C3 list")
        .unwrap();
    edited.insert(
        "render.ron".into(),
        format!("{})\n", &shipped_files["render.ron"][..cut]),
    );
    assert_eq!(hash(&shipped_files), hash(&edited));
}

#[test]
fn the_17_phase1_materials_have_their_cd_ids() {
    let t = compile(&shipped()).unwrap();
    let phase1 = [
        (0, "Air"),
        (1, "Bedrock"),
        (2, "Stone"),
        (3, "Dirt"),
        (4, "Wood"),
        (5, "Metal"),
        (6, "Ice"),
        (10, "Gunpowder"),
        (11, "Ember"),
        (15, "Water"),
        (16, "Oil"),
        (17, "Acid"),
        (18, "Lava"),
        (22, "Smoke"),
        (23, "Steam"),
        (26, "Fire"),
        (27, "Electricity"),
    ];
    for (id, name) in phase1 {
        assert_eq!(t.materials[id].name, name);
    }
    // The glyphs the CA fixtures (tests/ca) use.
    for (name, g) in [
        ("Air", b'.'),
        ("Bedrock", b'B'),
        ("Stone", b'#'),
        ("Dirt", b'd'),
        ("Wood", b'w'),
        ("Metal", b'm'),
        ("Ice", b'i'),
        ("Gunpowder", b'g'),
        ("Ember", b'*'),
        ("Water", b'~'),
        ("Oil", b'o'),
        ("Acid", b'a'),
        ("Lava", b'L'),
        ("Smoke", b's'),
        ("Steam", b'^'),
        ("Fire", b'f'),
        ("Electricity", b'e'),
    ] {
        assert_eq!(
            t.materials[usize::from(mat_id(&t, name).0)].glyph,
            g,
            "{name}"
        );
    }
}

#[test]
fn every_shipped_spellbook_validates_with_cd_costs() {
    let set = shipped();
    let t = compile(&set).unwrap();
    let books = spellbooks(&set, &t).unwrap_or_else(|e| panic!("{e:#?}"));
    // Archived module weights and the actual waits including all extra deliveries.
    let expected = [
        (
            "Geoclast",
            [(3, 0), (3, 0), (6, 1), (7, 2), (9, 5), (9, 3), (12, 6)],
        ),
        (
            "Ignis",
            [(3, 0), (3, 0), (5, 3), (5, 1), (9, 5), (14, 6), (12, 6)],
        ),
        (
            "Vial",
            [(3, 0), (3, 0), (5, 1), (7, 4), (9, 6), (12, 7), (15, 6)],
        ),
        (
            "Volta",
            [(4, 0), (3, 0), (4, 0), (8, 5), (10, 6), (13, 7), (14, 6)],
        ),
        (
            "Zephyr",
            [(4, 3), (2, 0), (4, 0), (5, 1), (10, 6), (9, 2), (12, 6)],
        ),
    ];
    assert_eq!(books.len(), expected.len());
    for (book, (name, slots)) in books.iter().zip(expected) {
        assert_eq!(book.name, name);
        let costs = validate_spellbook(&t, book).unwrap();
        let got = std::array::from_fn(|i| {
            let (spell, _) = book.slot(i as u8).unwrap();
            (costs[i].pts, sim::spell_cooldown_turns(&t, &spell.0))
        });
        assert_eq!(got, slots, "{name} spell costs");
        assert!(
            got.iter().filter(|(_, turns)| *turns == 0).count() >= 2,
            "{name} needs repeatable options"
        );
    }
    assert_eq!(t.default_spellbook.name, "Ignis");
    assert_eq!(
        t.default_spellbook,
        crate::starter::books(&t)
            .unwrap()
            .into_iter()
            .find(|(b, _)| b.name == "Ignis")
            .unwrap()
            .0
    );
}

#[test]
fn apex_runes_and_meteor_blast_match_artificer_spec() {
    let set = shipped();
    let t = compile(&set).unwrap();
    assert_eq!(
        t.modules.len(),
        98,
        "the 96 existing addresses followed by Carry and Warp"
    );
    assert_eq!(
        t.modules[91..]
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        [
            "split",
            "split_ring",
            "sticky",
            "when_near",
            "on_expire",
            "carry",
            "warp"
        ]
    );
    assert_eq!(
        t.modules.iter().filter(|m| sim::workshop_rune(m)).count(),
        41
    );
    for (i, m) in t.modules[..20].iter().enumerate() {
        assert!(
            !m.ultimate_only,
            "module {i} ({}) must not be ultimate_only",
            m.id
        );
    }
    let expected_apex = [
        (20, "cluster_nova", 4),
        (21, "cataclysm_charge", 4),
        (22, "abyssal_homing", 3),
        (23, "brimstone_wake", 3),
        (24, "meteor_orb", 4),
        (25, "alchemical_deluge", 4),
    ];
    for (idx, id, pts) in expected_apex {
        let m = &t.modules[idx];
        assert_eq!(m.id, id, "append-only index {idx}");
        assert_eq!(m.pts, pts, "{id} pts");
        assert!(m.ultimate_only, "{id} must be ultimate_only");
    }
    let meteor = t
        .blasts
        .iter()
        .find(|b| b.name == "meteor")
        .expect("meteor blast row");
    assert_eq!(
        (meteor.radius, meteor.power, meteor.damage, meteor.impulse),
        (28, 210, 38, 12 * sim::FX_ONE)
    );
}

#[test]
fn utility_with_zero_cooldown_is_rejected() {
    let mut set = shipped();
    set.utilities[0].cooldown_turns = 0;
    let errs = compile(&set).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.to_string().contains("cooldown_turns")),
        "expected cooldown_turns rejection, got {errs:?}"
    );
}

#[test]
fn decimals_become_fixed_point() {
    let t = compile(&shipped()).unwrap();
    let (gp, ign) = (mat_id(&t, "Gunpowder"), mat_id(&t, "Fire"));
    assert_eq!(
        t.reactions.get(gp, ign).unwrap().p,
        65535,
        "p: 1.00 is certain"
    );
    let (lava, water) = (mat_id(&t, "Lava"), mat_id(&t, "Water"));
    assert_eq!(t.reactions.get(lava, water).unwrap().p, 32768, "p: 0.50");
    let canister = t.modules.iter().find(|m| m.id == "canister").unwrap();
    assert_eq!(canister.stats.speed, 1408, "5.5 px/tick * 256");
    let triple = t.modules.iter().find(|m| m.id == "triple_cast").unwrap();
    assert!(
        triple.mods.contains(&StatMod::Spread(3277)),
        "18° = 3277/65536"
    );
    let smoke = &t.materials[usize::from(mat_id(&t, "Smoke").0)];
    assert!(
        matches!(smoke.aux, AuxRole::Decay { p: 110, .. }),
        "{:?}",
        smoke.aux
    );
}

#[test]
fn tag_rules_expand_and_names_resolve() {
    let t = compile(&shipped()).unwrap();
    let acid = mat_id(&t, "Acid");
    for solid in ["Stone", "Dirt", "Wood"] {
        let r = t.reactions.get(acid, mat_id(&t, solid)).expect(solid);
        assert_eq!(r.a_aux, -1);
        assert_eq!(
            r.b_becomes,
            Some(sim::tables::ReactionProduct::Pixel(MatId::AIR))
        );
    }
    // Tag rules expand: Conductive = Water, Metal, from both sides.
    let zap = mat_id(&t, "Electricity");
    for c in ["Water", "Metal"] {
        let c = mat_id(&t, c);
        assert_eq!(
            t.reactions.get(zap, c).unwrap().effect,
            Some(ReactionEffect::Conduct)
        );
        assert_eq!(
            t.reactions.get(c, zap).unwrap().effect,
            Some(ReactionEffect::Conduct)
        );
    }
    assert_eq!(t.reactions.get(zap, mat_id(&t, "Stone")), None);
    let metal = t.reactions.get(acid, mat_id(&t, "Metal")).unwrap();
    assert_eq!(
        metal.b_becomes,
        Some(sim::tables::ReactionProduct::Pixel(mat_id(&t, "ToxicGas")))
    );
    assert_eq!(t.reactions.get(acid, mat_id(&t, "Bedrock")), None);
    let sfx = t.sfx_classes.iter().position(|c| c == "acid").unwrap() as u8;
    assert_eq!(metal.sfx, Some(sfx));
    let explode = t
        .reactions
        .get(mat_id(&t, "Gunpowder"), mat_id(&t, "Ember"))
        .unwrap();
    let ReactionEffect::Explode { blast } = explode.effect.unwrap() else {
        panic!("{explode:?}")
    };
    assert_eq!(t.blasts[usize::from(blast)].name, "gunpowder_cell");
    assert_eq!(t.flags.burning_as, mat_id(&t, "Fire"));
    assert_eq!(t.flags.charged_as, mat_id(&t, "Electricity"));
}

/// The first reaction reaching a player spends the entire Blast slot in blast_actors.
#[test]
fn reaction_blasts_share_one_flat_hit() {
    let t = compile(&shipped()).unwrap();
    let rules = t.reactions.rules.iter().flatten();
    let indices = rules.filter_map(|r| match r.effect {
        Some(ReactionEffect::Explode { blast } | ReactionEffect::FlashFill { blast }) => {
            Some(blast)
        }
        _ => None,
    });
    let mut names = std::collections::BTreeSet::new();
    for index in indices.chain(t.flags.chain_blast) {
        let blast = &t.blasts[usize::from(index)];
        assert_eq!(blast.damage, 20, "{}", blast.name);
        names.insert(blast.name.as_str());
    }
    for name in ["gunpowder_cell", "gas_flash", "slime_flux"] {
        assert!(names.contains(name), "missing reaction {name}");
    }
}

#[test]
fn lava_tide_is_present() {
    let t = compile(&shipped()).unwrap();
    assert_eq!(
        t.calamity(Calamity::LavaTide),
        Some(&CalamityProps::LavaTide {
            rise_px: 14,
            mat: mat_id(&t, "Lava"),
            warning_rounds: 1,
            per_tick: 15,
        })
    );
    assert_eq!(t.calamity(Calamity::ArcaneMeltdown), None);
}

#[test]
fn content_hash_tracks_sim_data_not_presentation() {
    let set = shipped();
    let base = compile(&set).unwrap().content_hash;
    let mut recolored = set.clone();
    recolored.materials[2].render.palette[0] = "#000000".into();
    assert_eq!(compile(&recolored).unwrap().content_hash, base);
    let mut denser = set.clone();
    denser.materials[15].density += 1;
    assert_ne!(compile(&denser).unwrap().content_hash, base);
    let mut renamed_sfx = set;
    renamed_sfx.sfx_classes.swap(0, 1);
    assert_ne!(compile(&renamed_sfx).unwrap().content_hash, base);
}

// ------------------------------------------------------------------------------ error reporting

#[test]
fn parse_errors_name_the_file() {
    let mut files = builtin::files();
    files.insert("modules.ron".into(), "[ Module(id: ".into());
    files.remove("sfx.ron");
    let e = load(&files).unwrap_err();
    assert!(has(
        &e,
        |e| matches!(e, ContentError::Parse { file, .. } if file == "modules.ron")
    ));
    assert!(has(
        &e,
        |e| matches!(e, ContentError::MissingFile { file } if file == "sfx.ron")
    ));
    let mut books = builtin::files();
    books.insert("spellbooks/broken.ron".into(), "Spellbook(".into());
    let e = load(&books).unwrap_err();
    assert!(has(
        &e,
        |e| matches!(e, ContentError::Parse { file, .. } if file == "spellbooks/broken.ron")
    ));
    assert!(load(&Files::new()).is_err());
}

#[test]
fn unknown_names_name_file_and_item() {
    let mut files = builtin::files();
    let forms = files.get_mut("element-families.ron").unwrap();
    *forms = forms.replacen("into: Air", "into: Unobtainium", 1);
    let mut set = load(&files).unwrap();
    set.modules[0].stats.as_mut().unwrap().blast = Some("nope".into());
    let e = errors_of(&set);
    assert!(has(&e, |e| matches!(e,
        ContentError::UnknownName { file, item, kind: "material", name }
            if file == "element-families.ron" && item.contains("Stone") && name == "Unobtainium")));
    assert!(has(&e, |e| matches!(e,
        ContentError::UnknownName { file, item, kind: "blast", .. }
            if file == "modules.ron" && item == "spark_bolt")));
    // Display carries file and item too.
    assert!(e[0].to_string().starts_with("element-families.ron: rule #"));
}

#[test]
fn overlapping_reaction_rules_conflict() {
    // Conduct already claims this pair via Metal's Conductive tag.
    let mut files = builtin::files();
    let forms = files.get_mut("element-families.ron").unwrap();
    *forms = forms.replace("a: Brimstone, b: [Water]", "a: Electricity, b: [Metal]");
    let set = load(&files).unwrap();
    let e = errors_of(&set);
    assert!(matches!(e.as_slice(),
        [ContentError::ReactionConflict { a, b, first, second }]
            if a == "Electricity" && b == "Metal" && first < second));
}

#[test]
fn burn_and_charge_timers_own_aux() {
    let idx = |set: &ContentSet, n: &str| set.materials.iter().position(|m| m.name == n).unwrap();
    let is_aux_error = |e: &ContentError, name: &str| {
        matches!(e, ContentError::Invalid { file, item, message }
            if file == "materials.ron" && item == name && message.contains("aux"))
    };

    // (a) burnable with an aux role
    let mut set = shipped();
    let wood = idx(&set, "Wood");
    set.materials[wood].aux = Aux::Budget(3);
    assert!(has(&errors_of(&set), |e| is_aux_error(e, "Wood")));

    // (b) conductive with an aux role
    let mut set = shipped();
    let water = idx(&set, "Water");
    set.materials[water].aux = Aux::Decay(0.01, Name("Air".into()));
    assert!(has(&errors_of(&set), |e| is_aux_error(e, "Water")));

    // (c) burnable and conductive
    let mut set = shipped();
    let metal = idx(&set, "Metal");
    set.materials[metal].burn = set.materials[wood].burn.clone();
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { item, message, .. }
            if item == "Metal" && message.contains("both burn and be Conductive"))));

    // The shipped data obeys all three.
    let set = shipped();
    for m in &set.materials {
        if m.burn.is_some() || m.tags.contains(&Tag::Conductive) {
            assert_eq!(m.aux, Aux::None, "{}", m.name);
        }
        assert!(
            !(m.burn.is_some() && m.tags.contains(&Tag::Conductive)),
            "{}",
            m.name
        );
    }
}

#[test]
fn material_ids_must_be_dense_and_unique() {
    let mut set = shipped();
    set.materials[5].id = 40;
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { item, message, .. } if item == "Metal" && message.contains("gap"))));
    let mut set = shipped();
    set.materials[5].glyph = "#".into();
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { item, message, .. } if item == "Metal" && message.contains("glyph"))));
}

#[test]
fn authored_books_reject_overspending_across_seven_spells() {
    let mut set = shipped();
    let def = set.spellbooks.iter_mut().find(|b| b.default).unwrap();
    for spell in def.spells.iter_mut().chain(&mut def.ultimates) {
        spell.slots =
            vec![crate::schema::Slot::Bound("world_brush".into(), Name("Metal".into())); 5];
    }
    assert!(
        errors_of(&set)
            .iter()
            .any(|e| e.to_string().contains("BookOverBudget"))
    );
}

#[test]
fn every_rune_is_available_in_every_slot() {
    use sim::tables::ModuleKind;
    let t = compile(&shipped()).unwrap();
    let bolt = sim::ModuleRef {
        module: t.modules.iter().position(|m| m.id == "spark_bolt").unwrap() as u8,
        material: None,
    };
    for (idx, m) in t.modules.iter().enumerate() {
        if m.id == "stamp_row" {
            continue;
        }
        let rune = sim::ModuleRef {
            module: idx as u8,
            material: m.materials.first().copied(),
        };
        let rail = match m.kind {
            ModuleKind::Delivery(_) => vec![rune],
            ModuleKind::Modifier => vec![rune, bolt],
            ModuleKind::Trigger(_) => vec![bolt, rune, bolt],
        };
        let raw = u16::from(m.pts) + rail.len() as u16 - 1;
        let expected = if m.id == "cooldown_up" {
            1
        } else if m.ultimate_only {
            raw.max(9)
        } else {
            raw
        };
        let mut book = t.default_spellbook.clone();
        for sp in book.spells.iter_mut().chain(&mut book.ultimates) {
            sp.0.clone_from(&rail);
        }
        let costs = validate_spellbook(&t, &book).unwrap_or_else(|e| panic!("{}: {e:?}", m.id));
        assert_eq!(costs.map(|c| c.pts), [expected; 7], "{}", m.id);
        assert_eq!(sim::spell_weight(&t, &rail), expected, "{}", m.id);
        assert_eq!(sim::is_ultimate(expected), expected >= 9);
    }
}

#[test]
fn idle_apex_and_unpaired_triggers_are_free_but_a_shot_is_required() {
    let mut set = shipped();
    let def = set
        .spellbooks
        .iter_mut()
        .find(|b| b.name == "Vial")
        .unwrap();
    let plain = |id: &str| crate::schema::Slot::Plain(id.into());
    def.ultimates[1].slots = vec![
        plain("on_impact"),
        plain("spark_bolt"),
        plain("short_fuse"),
        plain("on_impact"),
        plain("cataclysm_charge"),
    ];
    let t = compile(&set).unwrap();
    let vial = spellbooks(&set, &t)
        .unwrap()
        .into_iter()
        .find(|b| b.name == "Vial")
        .unwrap();
    let cost = validate_spellbook(&t, &vial).unwrap()[6];
    assert_eq!((cost.pts, cost.triggers), (1, 0));
    let mut no_shot = vial;
    no_shot.ultimates[1].0.remove(1);
    assert_eq!(
        validate_spellbook(&t, &no_shot),
        Err(vec![sim::SpellbookError::MissingDelivery { slot: 6 }])
    );
}

#[test]
fn invalid_spellbooks_are_rejected_with_their_name() {
    // Reject input beyond the wire limit even before computing price.
    let mut set = shipped();
    set.spellbooks
        .iter_mut()
        .find(|b| b.name == "Vial")
        .unwrap()
        .spells[0]
        .slots = vec![crate::schema::Slot::Plain("spark_bolt".into()); sim::SPELL_MAX_MODULES + 1];
    let e = errors_of(&set);
    assert!(has(&e, |e| matches!(e,
        ContentError::Invalid { file, message, .. }
            if file == "spellbooks/Vial" && message.contains("ModuleCount"))));

    // A material the module does not allow.
    let mut set = shipped();
    set.spellbooks
        .iter_mut()
        .find(|b| b.name == "Ignis")
        .unwrap()
        .spells[0]
        .slots[0] = crate::schema::Slot::Bound("material_trail".into(), Name("Lava".into()));
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { file, message, .. }
            if file == "spellbooks/Ignis" && message.contains("BadMaterial"))));

    // No default, or two.
    let mut set = shipped();
    set.spellbooks
        .iter_mut()
        .find(|b| b.name == "Ignis")
        .unwrap()
        .default = false;
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { item, .. } if item == "default")));
    let mut set = shipped();
    set.spellbooks
        .iter_mut()
        .find(|b| b.name == "Vial")
        .unwrap()
        .default = true;
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { item, .. } if item == "default")));
}

#[test]
fn probabilities_out_of_range_are_rejected() {
    let mut files = builtin::files();
    let forms = files.get_mut("element-families.ron").unwrap();
    *forms = forms.replacen("rate: 45", "rate: 101", 1);
    assert!(has(&load(&files).unwrap_err(), |e| matches!(e,
        ContentError::Parse { file, message }
            if file == "element-families.ron" && message.contains("1..=100"))));
}

#[test]
fn missing_statuses_compile_inert() {
    let t = compile(&shipped()).unwrap();
    let toad = &t.statuses[StatusKind::Polymorphed as usize];
    assert_eq!(toad.duration_turns, 0);
    let burning = &t.statuses[StatusKind::Burning as usize];
    assert_eq!(burning.duration_turns, 2);
}

#[test]
fn blast_halo_and_chain_blast_validation() {
    // Explosive debris is rejected (structural chain termination, tech §3.2).
    let mut set = shipped();
    set.blasts[0].debris = Some(Name("Gunpowder".into()));
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { file, item, message }
            if file == "blasts.ron" && item == "bomb" && message.contains("Explosive"))));

    // Explosive halo_spawn is rejected.
    let mut set = shipped();
    set.blasts[0].halo_spawn = Some((Name("Gunpowder".into()), 6));
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { file, item, message }
            if file == "blasts.ron" && item == "bomb" && message.contains("Explosive"))));

    // halo_spawn with one_in == 0 is rejected.
    let mut set = shipped();
    set.blasts[0].halo_spawn = Some((Name("Ember".into()), 0));
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { file, item, message }
            if file == "blasts.ron" && item == "bomb" && message.contains("one_in"))));

    // ignite_pct > 100 is rejected.
    let mut set = shipped();
    set.blasts[0].ignite_pct = 101;
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::Invalid { file, item, message }
            if file == "blasts.ron" && item == "bomb" && message.contains("ignite_pct"))));

    // Unknown flags.chain_blast is rejected.
    let mut set = shipped();
    set.flags.chain_blast = Some("nonexistent".into());
    assert!(has(&errors_of(&set), |e| matches!(e,
        ContentError::UnknownName { file, item, kind: "blast", name }
            if file == "flags.ron" && item == "chain_blast" && name == "nonexistent")));

    // Valid halo_spawn, ignite_pct, and chain_blast compile cleanly.
    let mut set = shipped();
    set.blasts[0].ignite_pct = 60;
    set.blasts[0].halo_spawn = Some((Name("Ember".into()), 6));
    set.flags.chain_blast = Some("gunpowder_cell".into());
    let t = compile(&set).unwrap();
    assert_eq!(t.blasts[0].ignite_pct, 60);
    assert_eq!(t.blasts[0].halo_spawn, Some((mat_id(&t, "Ember"), 6)));
    let gp_idx = t
        .blasts
        .iter()
        .position(|b| b.name == "gunpowder_cell")
        .unwrap() as u8;
    assert_eq!(t.flags.chain_blast, Some(gp_idx));
}

#[test]
fn terrain_flux_schema_and_validation() {
    let t = compile(&shipped()).unwrap();
    // Material durability & rubble & keep_out (§3).
    assert_eq!(
        t.materials[usize::from(mat_id(&t, "Stone").0)].hardness,
        130
    );
    assert_eq!(
        t.materials[usize::from(mat_id(&t, "Stone").0)].rubble,
        Some(mat_id(&t, "Sand"))
    );
    assert_eq!(t.materials[usize::from(mat_id(&t, "Metal").0)].keep_out, 18);
    assert_eq!(t.flags.graded_band, 40);

    // Reject non-Powder rubble (§3.1).
    let mut bad_rubble = shipped();
    bad_rubble.materials[2].rubble = Some(Name("Water".into()));
    assert!(has(&errors_of(&bad_rubble), |e| matches!(e,
        ContentError::Invalid { file, item, message }
            if file == "materials.ron" && item == "Stone" && message.contains("Powder"))));

    // Reject Construct without material list.
    let mut bad_construct = shipped();
    bad_construct.modules[38].param = None;
    assert!(has(&errors_of(&bad_construct), |e| matches!(e,
        ContentError::Invalid { file, item, message }
            if file == "modules.ron" && item == "runic_bridge" && message.contains("Material"))));

    // Reject Explosive edge_spawn on Drill/Beam.
    let mut bad_edge = shipped();
    bad_edge.modules[43].stats.as_mut().unwrap().edge_spawn = Some((Name("Gunpowder".into()), 6));
    assert!(has(&errors_of(&bad_edge), |e| matches!(e,
        ContentError::Invalid { file, item, message }
            if file == "modules.ron" && item == "carving_lance" && message.contains("Explosive"))));
}
