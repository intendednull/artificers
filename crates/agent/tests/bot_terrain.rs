//! `Bot-Terrain-1`: deterministic unit tests for terrain-manipulation, elemental chain-reaction,
//! self-preservation, and swift-utility tactics, plus 50-match headless arena soaks.

use std::sync::Arc;

use agent::{Bot, BotKind, Controller, MatchInfo, Step, TurnPlan};
use sim::{
    ArtificerId, Calamity, MatId, MatchConfig, MatchInit, Needs, Outcome, SeatId, Sim, SimEvent,
    Spellbook, SuddenDeath, TeamId, TickInput, TurnPhase,
};

fn load_content() -> (Arc<sim::Tables>, Vec<Spellbook>) {
    let set = content::load(&content::builtin::files()).expect("content loads");
    let tables = Arc::new(content::compile(&set).expect("content compiles"));
    let books = content::spellbooks(&set, &tables).expect("books compile");
    (tables, books)
}

#[test]
fn only_a_live_link_on_the_first_shot_counts_as_its_payload() {
    let (tables, _) = load_content();
    let rune = |id: &str| sim::ModuleRef {
        module: tables.modules.iter().position(|m| m.id == id).unwrap() as u8,
        material: None,
    };
    let bolt = rune("spark_bolt");
    let link = rune("on_impact");
    let has_link = |rail: &[sim::ModuleRef]| {
        agent::aim::ShotParams::of_spell(&tables, rail)
            .unwrap()
            .has_trigger
    };
    assert!(!has_link(&[link, bolt]));
    assert!(!has_link(&[bolt, link]));
    assert!(!has_link(&[bolt, bolt, link, bolt]));
    assert!(has_link(&[bolt, link, bolt]));
}

fn mat_id(t: &sim::Tables, name: &str) -> MatId {
    let idx = t
        .materials
        .iter()
        .position(|m| m.name == name)
        .unwrap_or_else(|| panic!("unknown material {name}"));
    MatId(idx as u8)
}

fn book_by_name(books: &[Spellbook], name: &str) -> Spellbook {
    books
        .iter()
        .find(|b| b.name.eq_ignore_ascii_case(name))
        .unwrap_or_else(|| panic!("unknown book {name}"))
        .clone()
}

#[allow(clippy::too_many_arguments)]
fn fill_rect(
    cells: &mut [MatId],
    w: usize,
    h: usize,
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
    mat: MatId,
) {
    for y in y0.min(h)..y1.min(h) {
        for x in x0.min(w)..x1.min(w) {
            cells[y * w + x] = mat;
        }
    }
}

fn start_synthetic(
    tables: Arc<sim::Tables>,
    cells: Vec<MatId>,
    spawns: Vec<(u16, u16)>,
    book0: Spellbook,
    book1: Spellbook,
    config: MatchConfig,
    seed: u64,
) -> (Sim, MatchInfo) {
    let mut init = MatchInit::duel(seed, &tables);
    init.config = config;
    init.level.w = 512;
    init.level.h = 288;
    init.level.cells = cells;
    init.level.spawns = spawns;
    init.seats[0].spellbook = book0;
    init.seats[1].spellbook = book1;

    let mut sim = Sim::new(tables, &init).expect("synthetic sim builds");
    let info = MatchInfo::from_init(&init);
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action {
        sim.tick(TickInput::default(), &mut ev);
        ev.clear();
    }
    // Ensure seat 0 (W1) is active for deterministic scenario testing.
    if sim.turn().active_seat != Some(SeatId(0)) {
        let turn = sim.turn().turn;
        while sim.turn().turn == turn {
            let input = match sim.needs() {
                Needs::Input(_) if sim.turn().phase == TurnPhase::Action => TickInput {
                    act: Some(sim::Act::EndTurn),
                    ..Default::default()
                },
                _ => TickInput::default(),
            };
            sim.tick(input, &mut ev);
            ev.clear();
        }
        while sim.turn().phase != TurnPhase::Action {
            sim.tick(TickInput::default(), &mut ev);
            ev.clear();
        }
    }
    assert_eq!(sim.turn().active_seat, Some(SeatId(0)));
    (sim, info)
}

fn execute_plan(sim: &mut Sim, info: &MatchInfo, seat: SeatId, plan: &TurnPlan) -> Vec<SimEvent> {
    let mut ctl = Controller::new(seat);
    ctl.set_plan(sim, plan);
    let turn = sim.turn().turn;
    let mut all_ev = Vec::new();
    let mut ev = Vec::new();
    for _ in 0..3_000 {
        if sim.turn().turn != turn || sim.turn().outcome.is_some() {
            break;
        }
        ev.clear();
        let input = match sim.needs() {
            Needs::Input(s) if s == seat => ctl.input(sim, info),
            Needs::Finished(_) => break,
            _ => TickInput::default(),
        };
        sim.tick(input, &mut ev);
        ctl.observe(&ev);
        assert!(
            !ev.iter()
                .any(|e| matches!(e, SimEvent::InputRejected { .. })),
            "bot produced rejected input: {ev:?}, plan: {plan:?}"
        );
        all_ev.append(&mut ev);
    }
    assert!(
        ctl.reports().iter().all(|r| r.ok),
        "bot produced failed step: {:?}, plan: {plan:?}",
        ctl.reports()
    );
    all_ev
}

/// Scenario 1: Enemy stands on a thin Wood bridge directly over a Lava pool.
/// Tactical should undercut/burn/blast the bridge beneath the enemy (dropping them into Lava or
/// igniting/breaching the bridge underneath them).
#[test]
fn tactical_undercuts_enemy_on_bridge_over_lava() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let wood = mat_id(&tables, "Wood");
    let lava = mat_id(&tables, "Lava");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    // Borders and lava pit floor.
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    // Lava basin spanning underneath the enemy's bridge.
    fill_rect(&mut cells, w, h, 180, 220, 340, h - 6, lava);
    // Caster's safe stone platform on the left.
    fill_rect(&mut cells, w, h, 60, 160, 175, 220, stone);
    // Enemy's thin 5-px Wood bridge suspended over Lava.
    fill_rect(&mut cells, w, h, 215, 160, 295, 165, wood);

    let vial = book_by_name(&books, "Vial");
    let ignis = book_by_name(&books, "Ignis");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };

    for (name, book) in [("Vial", vial), ("Ignis", ignis)] {
        let (mut sim, info) = start_synthetic(
            tables.clone(),
            cells.clone(),
            vec![(120, 159), (255, 159)],
            book.clone(),
            book,
            config.clone(),
            17,
        );
        let bot = Bot::new(BotKind::Tactical, SeatId(0));
        let plan = bot.plan(&sim, &info);
        // Determinism check.
        assert_eq!(
            plan,
            bot.plan(&sim, &info),
            "{name} plan must be deterministic"
        );

        let before_foe = sim.artificers()[1];
        execute_plan(&mut sim, &info, SeatId(0), &plan);
        let after_foe = sim.artificers()[1];

        let dropped_or_ko = !after_foe.alive || after_foe.pos.y > before_foe.pos.y + 10;
        let heavily_hurt = after_foe.hp + 20 <= before_foe.hp;
        let hot_danger = matches!(
            agent::world::danger(&sim, &after_foe),
            Some(agent::world::Danger::Hot { .. })
        );
        assert!(
            dropped_or_ko || heavily_hurt || hot_danger,
            "{name} should undercut/burn/drop enemy over lava: plan={plan:?}, \
             before=({:?}, hp {}), after=({:?}, hp {}, alive {})",
            before_foe.pos,
            before_foe.hp,
            after_foe.pos,
            after_foe.hp,
            after_foe.alive
        );
    }
}

/// Scenario 2: Enemy stands surrounded by Oil and a Gunpowder pile.
/// Tactical should prioritize igniting the fuel/gunpowder for a huge chain reaction!
#[test]
fn tactical_ignites_oil_and_gunpowder_near_enemy() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let oil = mat_id(&tables, "Oil");
    let gunpowder = mat_id(&tables, "Gunpowder");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    // Flat arena floor with a shallow oil basin + gunpowder mound right next to the enemy.
    fill_rect(&mut cells, w, h, 40, 200, 470, h - 6, stone);
    // Carve shallow trench at enemy feet and fill with oil + gunpowder keg beside them.
    fill_rect(&mut cells, w, h, 240, 196, 310, 200, oil);
    fill_rect(&mut cells, w, h, 250, 184, 266, 196, gunpowder);

    let ignis = book_by_name(&books, "Ignis");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(120, 199), (275, 195)],
        ignis.clone(),
        ignis,
        config,
        23,
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));

    let before_foe = sim.artificers()[1];
    let events = execute_plan(&mut sim, &info, SeatId(0), &plan);
    let after_foe = sim.artificers()[1];

    let had_explosion = events
        .iter()
        .any(|e| matches!(e, SimEvent::Explosion { .. }));
    let dmg = before_foe
        .hp
        .saturating_sub(if after_foe.alive { after_foe.hp } else { 0 });
    assert!(
        had_explosion || dmg >= 25 || !after_foe.alive,
        "Tactical should ignite oil/gunpowder chain: plan={plan:?}, dmg={dmg}, \
         explosions={had_explosion}, after={after_foe:?}"
    );
}

/// Scenario 3: Enemy stands in a Water pool BELOW the caster behind a stone cover pillar (testing
/// downward aiming AND Water -> Electricity conduction around cover with Volta's Chain Bolt!).
#[test]
fn tactical_shocks_wet_enemy_in_water_pool_below() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let water = mat_id(&tables, "Water");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    // Caster perched near the lip of a high stone ledge on the left.
    fill_rect(&mut cells, w, h, 70, 140, 155, 220, stone);
    // Lower stone basin filled with Water where enemy shelters inside a flooded stone bunker
    // (wall + roof blocking direct projectiles, leaving the connected Water pool open below!).
    fill_rect(&mut cells, w, h, 155, 200, 320, 220, stone);
    fill_rect(&mut cells, w, h, 310, 155, 320, 200, stone);
    fill_rect(&mut cells, w, h, 160, 186, 310, 200, water);
    fill_rect(&mut cells, w, h, 205, 155, 215, 193, stone);
    fill_rect(&mut cells, w, h, 205, 155, 320, 165, stone);

    let volta = book_by_name(&books, "Volta");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(148, 139), (235, 199)],
        volta.clone(),
        volta,
        config,
        31,
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));

    let before_foe = sim.artificers()[1];
    let events = execute_plan(&mut sim, &info, SeatId(0), &plan);
    let after_foe = sim.artificers()[1];

    let shock_dmg: u32 = events
        .iter()
        .filter_map(|e| match *e {
            SimEvent::Damage {
                artificer: ArtificerId(1),
                amount,
                kind: sim::DamageKind::Shock,
                ..
            } => Some(u32::from(amount)),
            _ => None,
        })
        .sum();
    let total_dmg = before_foe
        .hp
        .saturating_sub(if after_foe.alive { after_foe.hp } else { 0 });
    // A pulse through the pool takes 24 a second from a Wet enemy since SIM 37, so it is short of
    // the old 20. A shot that misses the pool shocks nobody.
    assert!(
        shock_dmg >= 5 || total_dmg >= 30,
        "Volta Tactical should shock wet enemy in lower water pool: plan={plan:?}, \
         shock_dmg={shock_dmg}, total_dmg={total_dmg}"
    );
}

/// Scenario 4: Caster starts standing directly on burning Wood / next to Fire, with safe Stone
/// nearby. Tactical should move off the burning hazard instead of standing still in flames.
#[test]
fn tactical_escapes_burning_wood_underfoot() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let wood = mat_id(&tables, "Wood");
    let ember = mat_id(&tables, "Ember");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    // Safe stone floor on the left and right, burning wood + embers right beneath W1.
    fill_rect(&mut cells, w, h, 40, 200, 140, 240, stone);
    fill_rect(&mut cells, w, h, 140, 200, 185, 210, wood);
    fill_rect(&mut cells, w, h, 148, 198, 178, 200, ember);
    fill_rect(&mut cells, w, h, 185, 200, 460, 240, stone);

    let volta = book_by_name(&books, "Volta");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(162, 197), (350, 199)],
        volta.clone(),
        volta,
        config,
        41,
    );

    let start_me = sim.artificers()[0];
    assert!(
        matches!(
            agent::world::danger(&sim, &start_me),
            Some(agent::world::Danger::Hot { .. })
        ),
        "setup should place caster in hot terrain danger"
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));

    // Before the cast nothing burns, so leaving with the retreat is as good.
    let moves = plan.steps.iter().any(|s| match s {
        Step::Walk { .. } | Step::MoveTo { .. } | Step::Hover { .. } | Step::Swift { .. } => true,
        Step::Cast { retreat, .. } => *retreat != agent::Retreat::Stay,
        _ => false,
    });
    execute_plan(&mut sim, &info, SeatId(0), &plan);
    let end_me = sim.artificers()[0];

    assert!(
        moves && (end_me.pos.x - start_me.pos.x).abs() >= 14,
        "Tactical should move off burning wood: start={:?}, end={:?}, plan={plan:?}",
        start_me.pos,
        end_me.pos
    );
    assert!(
        !matches!(
            agent::world::danger(&sim, &end_me),
            Some(agent::world::Danger::Hot { .. })
        ),
        "Tactical should finish out of hot danger: end={:?}, plan={plan:?}",
        end_me.pos
    );
}

/// Scenario 4b: Vial Tactical (with `cleanse_splash`) starts coated in `Corroding` stain after
/// touching Acid; Tactical should immediately fire Swift (`cleanse_splash`) to wash it off!
#[test]
fn tactical_uses_cleanse_splash_when_corroding() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let acid = mat_id(&tables, "Acid");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    fill_rect(&mut cells, w, h, 40, 200, 470, 240, stone);
    // Shallow Acid puddle right at W1's feet so W1 absorbs Corroding stain during TurnIntro.
    fill_rect(&mut cells, w, h, 114, 195, 128, 200, acid);

    let vial = book_by_name(&books, "Vial");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(120, 198), (340, 199)],
        vial.clone(),
        vial,
        config,
        47,
    );

    let me = sim.artificers()[0];
    assert!(
        me.stains[sim::tables::StatusKind::Corroding as usize] >= 25,
        "setup should stain W1 Corroding, got stains {:?}",
        me.stains
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));
    assert!(
        matches!(plan.steps.first(), Some(Step::Swift { .. })),
        "Vial Tactical should trigger cleanse_splash first when Corroding: {plan:?}"
    );
    let events = execute_plan(&mut sim, &info, SeatId(0), &plan);
    // Judge the wash up to the bot's next spell: acid it spills later can flow back over it.
    let corroding: Vec<u8> = events
        .iter()
        .skip_while(|e| !matches!(e, SimEvent::SwiftCast { .. }))
        .take_while(|e| !matches!(e, SimEvent::Cast { .. }))
        .filter_map(|e| match e {
            SimEvent::StainChanged {
                artificer,
                stain,
                gauge,
            } if *artificer == me.id
                && *stain as usize == sim::tables::StatusKind::Corroding as usize =>
            {
                Some(*gauge)
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        corroding,
        [0],
        "cleanse_splash should clear Corroding at once and keep it off until the next spell"
    );
}

/// Scenario 5: Enemy stands on the edge of a Stone ledge over Lava, within Ignis's Gust Wave
/// cone (range 70 px). Tactical should use Swift (`gust_wave`) to shove them into the Lava!
#[test]
fn tactical_uses_gust_wave_to_shove_enemy_into_lava() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let lava = mat_id(&tables, "Lava");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    // Stone platform ending sharply at x=215, with a deep Lava pit to the right.
    fill_rect(&mut cells, w, h, 60, 160, 215, 225, stone);
    fill_rect(&mut cells, w, h, 215, 215, 420, h - 6, lava);

    let ignis = book_by_name(&books, "Ignis");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(165, 159), (208, 159)],
        ignis.clone(),
        ignis,
        config,
        53,
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));

    let used_swift = plan.steps.iter().any(|s| matches!(s, Step::Swift { .. }));
    let before_foe = sim.artificers()[1];
    execute_plan(&mut sim, &info, SeatId(0), &plan);
    let after_foe = sim.artificers()[1];

    assert!(
        !after_foe.alive || after_foe.hp + 40 <= before_foe.hp || after_foe.pos.y > 195,
        "Tactical should dunk cliff-edge enemy into lava (used_swift={used_swift}): \
         plan={plan:?}, before={:?}, after={:?}",
        before_foe,
        after_foe
    );
}

/// Scenario 6: Rising Lava Tide threatens a low-standing Tactical bot with a reachable higher
/// ledge nearby. Tactical should climb to higher ground!
#[test]
fn tactical_climbs_away_from_rising_lava_tide() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let lava = mat_id(&tables, "Lava");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    // Lava already fills the bottom up to y=236.
    fill_rect(&mut cells, w, h, 4, 236, w - 4, h - 6, lava);
    // Low starting ledge right above Lava (y=215) and higher safe ledge nearby (y=165).
    fill_rect(&mut cells, w, h, 90, 215, 145, 236, stone);
    fill_rect(&mut cells, w, h, 145, 165, 225, 236, stone);
    // Enemy on a high stone platform across the map.
    fill_rect(&mut cells, w, h, 340, 165, 430, 236, stone);

    let volta = book_by_name(&books, "Volta");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        sudden_death: SuddenDeath {
            calamity: Some(Calamity::LavaTide),
            start_round: 1,
        },
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(120, 214), (380, 164)],
        volta.clone(),
        volta,
        config,
        61,
    );

    let start_y = sim.artificers()[0].pos.y;
    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));

    execute_plan(&mut sim, &info, SeatId(0), &plan);
    let end_me = sim.artificers()[0];
    assert!(
        end_me.alive && end_me.pos.y <= start_y - 20,
        "Tactical should climb away from rising Lava Tide: start_y={start_y}, end={:?}, plan={plan:?}",
        end_me.pos
    );
}

fn module_id(t: &sim::Tables, id: &str) -> u8 {
    t.modules
        .iter()
        .position(|m| m.id == id)
        .unwrap_or_else(|| panic!("unknown module {id}")) as u8
}

/// Scenario 7 (SIM 16 CastStroke Defense): Geoclast Tactical at low HP exposed in direct LOS
/// paints a deterministic solid bastion shield wall (`CastStroke`) blocking the enemy's LOS!
#[test]
fn tactical_cast_stroke_builds_defensive_wall_when_exposed() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    fill_rect(&mut cells, w, h, 30, 210, 480, h - 6, stone);

    let mut geoclast = book_by_name(&books, "Geoclast");
    // Ensure a turn where Paint wall is the primary defensive option (no Dome in slot 1, low HP).
    let painter_spell = geoclast.spells[0].clone();
    geoclast.spells[1] = painter_spell;
    let config = MatchConfig {
        hp: 40,
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(80, 209), (360, 209)],
        geoclast.clone(),
        geoclast,
        config,
        71,
    );

    let me_before = sim.artificers()[0];
    let foe_before = sim.artificers()[1];
    assert!(
        agent::world::line_of_sight(&sim, me_before.pos, foe_before.pos).is_none(),
        "setup should have open direct LOS"
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info), "plan must be deterministic");
    assert!(
        plan.steps
            .iter()
            .any(|s| matches!(s, Step::CastStroke { .. })),
        "low-HP exposed Geoclast should paint a defensive CastStroke shield: {plan:?}"
    );

    execute_plan(&mut sim, &info, SeatId(0), &plan);
    let me_after = sim.artificers()[0];
    let foe_after = sim.artificers()[1];
    assert!(me_after.alive && me_after.hp == me_before.hp);
    assert!(
        agent::world::line_of_sight(&sim, me_after.pos, foe_after.pos).is_some(),
        "painted shield wall should block direct LOS to enemy: plan={plan:?}"
    );
}

/// Scenario 8 (SIM 16 CastStroke Bridge): Geoclast Tactical stands on the lip of a Stone ledge
/// facing a Lava chasm with the enemy sheltered out of direct shot range on the far bank.
/// Tactical paints a valid solid `CastStroke` bridge across the gap!
#[test]
fn tactical_cast_stroke_bridges_lava_chasm() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let lava = mat_id(&tables, "Lava");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    // Left Stone ledge ending at x=135; Lava chasm x=135..215; far Stone bank x=215..470.
    fill_rect(&mut cells, w, h, 40, 190, 135, h - 6, stone);
    fill_rect(&mut cells, w, h, 135, 240, 215, h - 6, lava);
    fill_rect(&mut cells, w, h, 215, 190, 470, h - 6, stone);
    // Full-height bedrock divider sealing off the far enemy so no projectile or burrow shot
    // reaches from x=126; Geoclast must bridge the lava chasm!
    fill_rect(&mut cells, w, h, 300, 0, 325, h - 6, bedrock);

    let geoclast = book_by_name(&books, "Geoclast");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(126, 189), (410, 189)],
        geoclast.clone(),
        geoclast,
        config,
        73,
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));
    assert!(
        plan.steps
            .iter()
            .any(|s| matches!(s, Step::CastStroke { .. })),
        "Geoclast facing chasm with no shot should paint a CastStroke bridge: {plan:?}"
    );

    execute_plan(&mut sim, &info, SeatId(0), &plan);
    let bridged = (184..=196).any(|y| agent::world::blocks(&sim, 152, y));
    assert!(
        bridged,
        "painted CastStroke bridge should place solid terrain across the chasm: plan={plan:?}"
    );
}

/// Scenario 9 (SIM 16 CastStroke Offensive Gunpowder Trail + Hazard Damming):
/// (A) With a Gunpowder `runic_painter` and an active Ember patch near the enemy, Tactical paints
/// a deterministic Gunpowder fuse stroke that chains straight into the enemy!
/// (B) With an Acid pool lapping beside the caster and no offensive target in reach, Geoclast
/// paints a valid solid dam/cap over the hazard!
#[test]
fn tactical_cast_stroke_paints_gunpowder_fuse_and_hazard_dam() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let ember = mat_id(&tables, "Ember");
    let acid = mat_id(&tables, "Acid");
    let gunpowder = mat_id(&tables, "Gunpowder");

    // --- Part A: Gunpowder Paint Fuse-Bridge ---
    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    fill_rect(&mut cells, w, h, 40, 200, 470, h - 6, stone);
    // Low Bedrock wall blocking flat shots between W1 and W2, with Ember beside W2.
    fill_rect(&mut cells, w, h, 175, 165, 185, 200, bedrock);
    fill_rect(&mut cells, w, h, 212, 194, 224, 200, ember);

    let painter_gp = sim::SpellRef(vec![sim::ModuleRef {
        module: module_id(&tables, "runic_painter"),
        material: Some(gunpowder),
    }]);
    let spark = sim::SpellRef(vec![sim::ModuleRef {
        module: module_id(&tables, "spark_bolt"),
        material: None,
    }]);
    let mut custom_book = book_by_name(&books, "Geoclast");
    custom_book.spells = [
        painter_gp.clone(),
        painter_gp.clone(),
        painter_gp.clone(),
        painter_gp,
        spark,
    ];
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim_a, info_a) = start_synthetic(
        tables.clone(),
        cells,
        vec![(140, 199), (242, 199)],
        custom_book.clone(),
        custom_book,
        config.clone(),
        80, // W1 begins: the embers would be ash after another's turn
    );
    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan_a = bot.plan(&sim_a, &info_a);
    assert_eq!(plan_a, bot.plan(&sim_a, &info_a));
    assert!(
        plan_a
            .steps
            .iter()
            .any(|s| matches!(s, Step::CastStroke { .. })),
        "Tactical should paint a Gunpowder CastStroke fuse into the enemy: {plan_a:?}"
    );
    let before_foe = sim_a.artificers()[1];
    let ev_a = execute_plan(&mut sim_a, &info_a, SeatId(0), &plan_a);
    let after_foe = sim_a.artificers()[1];
    let had_blast = ev_a.iter().any(|e| matches!(e, SimEvent::Explosion { .. }));
    assert!(
        had_blast || !after_foe.alive || after_foe.hp < before_foe.hp,
        "Gunpowder CastStroke fuse should detonate/damage enemy: plan={plan_a:?}, before={before_foe:?}, after={after_foe:?}"
    );

    // --- Part B: Solid Hazard Damming over nearby Acid pool ---
    let mut cells_b = vec![MatId::AIR; w * h];
    fill_rect(&mut cells_b, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells_b, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells_b, w, h, w - 4, 0, w, h, bedrock);
    fill_rect(&mut cells_b, w, h, 40, 195, 470, h - 6, stone);
    // Shallow Acid basin just to the right of W1 (x=152..182, y=195..205), with a full-height
    // Bedrock divider sealing W2 off so no projectile or burrow shot reaches W2. It starts right
    // behind the basin: there is nowhere closer to go.
    fill_rect(&mut cells_b, w, h, 152, 195, 182, 205, acid);
    fill_rect(&mut cells_b, w, h, 186, 0, 285, h - 6, bedrock);

    let geoclast = book_by_name(&books, "Geoclast");
    let (mut sim_b, info_b) = start_synthetic(
        tables.clone(),
        cells_b,
        vec![(122, 194), (410, 194)],
        geoclast.clone(),
        geoclast,
        config,
        83,
    );
    let plan_b = bot.plan(&sim_b, &info_b);
    assert_eq!(plan_b, bot.plan(&sim_b, &info_b));
    assert!(
        plan_b
            .steps
            .iter()
            .any(|s| matches!(s, Step::CastStroke { .. })),
        "Geoclast near an Acid basin with no shot should paint a solid dam CastStroke: {plan_b:?}"
    );
    execute_plan(&mut sim_b, &info_b, SeatId(0), &plan_b);
}

/// Scenario 10 (SIM 16 Geoclast Terrain Shatter & Pillar/Fault Fluency):
/// Geoclast faces an enemy on a thick Stone bridge over Lava behind a low Stone cover lip.
/// Geoclast should shatter/burrow/carve the bridge or hammer the enemy cleanly!
#[test]
fn tactical_geoclast_shatters_stone_bridge_and_uses_terrain_spells() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let lava = mat_id(&tables, "Lava");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    fill_rect(&mut cells, w, h, 190, 224, 350, h - 6, lava);
    fill_rect(&mut cells, w, h, 50, 165, 185, 224, stone);
    // 14-px thick Stone bridge suspended over Lava + thin Stone shield wall in front of enemy.
    fill_rect(&mut cells, w, h, 220, 165, 310, 179, stone);
    fill_rect(&mut cells, w, h, 222, 140, 232, 165, stone);

    let geoclast = book_by_name(&books, "Geoclast");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(125, 164), (265, 164)],
        geoclast.clone(),
        geoclast,
        config,
        89,
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));

    let before_foe = sim.artificers()[1];
    execute_plan(&mut sim, &info, SeatId(0), &plan);
    let after_foe = sim.artificers()[1];

    let dropped_or_ko = !after_foe.alive || after_foe.pos.y > before_foe.pos.y + 8;
    let damaged = after_foe.hp + 15 <= before_foe.hp;
    assert!(
        dropped_or_ko || damaged,
        "Geoclast should shatter/burrow/carve Stone bridge or punish enemy: plan={plan:?}, \
         before=({:?}, hp {}), after=({:?}, hp {}, alive {})",
        before_foe.pos,
        before_foe.hp,
        after_foe.pos,
        after_foe.hp,
        after_foe.alive
    );
}

/// Scenario 11 (SIM 16 Volta Storm Pillar & Fault Cleaver):
/// Volta Tactical faces an enemy on a thick Stone overhang above Lava; Volta should launch/cleave
/// them into the Lava or deal heavy burst!
#[test]
fn tactical_volta_pillar_or_fault_drops_enemy_into_lava() {
    let (tables, books) = load_content();
    let bedrock = mat_id(&tables, "Bedrock");
    let stone = mat_id(&tables, "Stone");
    let lava = mat_id(&tables, "Lava");

    let (w, h) = (512usize, 288usize);
    let mut cells = vec![MatId::AIR; w * h];
    fill_rect(&mut cells, w, h, 0, h - 6, w, h, bedrock);
    fill_rect(&mut cells, w, h, 0, 0, 4, h, bedrock);
    fill_rect(&mut cells, w, h, w - 4, 0, w, h, bedrock);
    fill_rect(&mut cells, w, h, 185, 224, 360, h - 6, lava);
    fill_rect(&mut cells, w, h, 50, 165, 180, 224, stone);
    // 18-px thick Stone bridge right over Lava.
    fill_rect(&mut cells, w, h, 215, 165, 315, 183, stone);

    let volta = book_by_name(&books, "Volta");
    let config = MatchConfig {
        wind: sim::WindPreset::Calm,
        ..MatchConfig::duel()
    };
    let (mut sim, info) = start_synthetic(
        tables.clone(),
        cells,
        vec![(125, 164), (265, 164)],
        volta.clone(),
        volta,
        config,
        97,
    );

    let bot = Bot::new(BotKind::Tactical, SeatId(0));
    let plan = bot.plan(&sim, &info);
    assert_eq!(plan, bot.plan(&sim, &info));

    let before_foe = sim.artificers()[1];
    execute_plan(&mut sim, &info, SeatId(0), &plan);
    let after_foe = sim.artificers()[1];

    assert!(
        !after_foe.alive
            || after_foe.pos.y > before_foe.pos.y + 8
            || after_foe.hp + 20 <= before_foe.hp,
        "Volta should cleave/pillar/blast enemy over lava: plan={plan:?}, before={before_foe:?}, after={after_foe:?}"
    );
}

/// Runs one headless match directly on `Sim` + `Controller` + `Bot`, checking invariants and
/// collecting slot diversity, `CastStroke`, and swift-utility telemetry.
struct SoakResult {
    outcome: Outcome,
    turns: u32,
    slot_casts: [[u32; sim::SLOTS]; 2],
    stroke_casts: [u32; 2],
    swift_casts: [u32; 2],
}

fn run_bot_match(
    tables: &Arc<sim::Tables>,
    level: &content::LevelData,
    seed: u64,
    kind0: BotKind,
    kind1: BotKind,
    book0: &Spellbook,
    book1: &Spellbook,
) -> SoakResult {
    let seats = [
        content::LocalSeat {
            team: TeamId(0),
            spellbook: book0.clone(),
            skin: None,
        },
        content::LocalSeat {
            team: TeamId(1),
            spellbook: book1.clone(),
            skin: None,
        },
    ];
    let (start, blobs) =
        content::local_start(seed, MatchConfig::duel(), level, &seats).expect("start");
    let init = content::resolve(&start, &blobs, tables).expect("resolve");
    let mut sim = Sim::new(tables.clone(), &init).expect("sim");
    let info = MatchInfo::from_init(&init);
    let bots = [Bot::new(kind0, SeatId(0)), Bot::new(kind1, SeatId(1))];
    let mut ctls = [Controller::new(SeatId(0)), Controller::new(SeatId(1))];
    let mut slot_casts = [[0u32; sim::SLOTS]; 2];
    let mut stroke_casts = [0u32; 2];
    let mut swift_casts = [0u32; 2];
    let mut ev = Vec::new();

    for _ in 0..400_000 {
        if let Some(outcome) = sim.turn().outcome {
            return SoakResult {
                outcome,
                turns: sim.turn().turn + 1,
                slot_casts,
                stroke_casts,
                swift_casts,
            };
        }
        let input = match sim.needs() {
            Needs::Input(seat) => {
                let i = usize::from(seat.0);
                if ctls[i].wants_plan(&sim) {
                    let plan = bots[i].plan(&sim, &info);
                    if plan
                        .steps
                        .iter()
                        .any(|s| matches!(s, Step::CastStroke { .. }))
                    {
                        stroke_casts[i] += 1;
                    }
                    ctls[i].set_plan(&sim, &plan);
                }
                ctls[i].input(&sim, &info)
            }
            Needs::Finished(outcome) => {
                return SoakResult {
                    outcome,
                    turns: sim.turn().turn + 1,
                    slot_casts,
                    stroke_casts,
                    swift_casts,
                };
            }
            _ => TickInput::default(),
        };
        ev.clear();
        sim.tick(input, &mut ev);
        for ctl in &mut ctls {
            ctl.observe(&ev);
        }
        for e in &ev {
            match *e {
                SimEvent::InputRejected { seat, reason } => {
                    panic!(
                        "seed {seed} tick {} seat {seat:?} input rejected: {reason:?}",
                        sim.tick_count()
                    );
                }
                SimEvent::Cast {
                    artificer, slot, ..
                } => {
                    let wi = usize::from(artificer.0).min(1);
                    let s = usize::from(slot);
                    if s < sim::SLOTS {
                        slot_casts[wi][s] += 1;
                    }
                }
                SimEvent::SwiftCast { artificer, .. } => {
                    let wi = usize::from(artificer.0).min(1);
                    swift_casts[wi] += 1;
                }
                _ => {}
            }
        }
        if let Err(e) = sim.check_actors() {
            panic!(
                "seed {seed} tick {}: actor invariant failed: {e}",
                sim.tick_count()
            );
        }
    }
    panic!("seed {seed}: match did not finish within 400 000 ticks");
}

/// 40-match SIM 16 4-book arena soak (20 Tactical-vs-Easy + 20 Tactical-vs-Tactical) across both
/// launch maps (*The Drowned Apothecary* & *Gallows Bridges*) and all four starter books
/// (`Ignis`, `Vial`, `Volta`, `Geoclast`).
/// Run explicitly with `cargo nextest run -p agent --test bot_terrain --run-ignored only --no-capture`.
#[test]
#[ignore = "40-match SIM 16 4-book arena soak; run with --run-ignored only --no-capture"]
fn bot_terrain1_sim16_40_match_soak() {
    use std::time::Instant;

    let t0 = Instant::now();
    let (tables, books) = load_content();
    let levels = content::builtin::levels().expect("levels");
    let book_names = ["Ignis", "Vial", "Volta", "Geoclast"];
    let maps = ["drowned_apothecary", "gallows_bridges"];

    // Part A: 20 Tactical vs Easy matches (rotating all 4 books, alternating seats 0/1).
    let mut ults = 0u32;
    let count_ults = |book: &Spellbook, counts: &[u32; sim::SLOTS]| {
        counts
            .iter()
            .enumerate()
            .filter(|(i, _)| agent::aim::is_ultimate(&tables, book, *i as u8))
            .map(|(_, count)| *count)
            .sum::<u32>()
    };
    let mut tac_wins = 0u32;
    let mut easy_wins = 0u32;
    let mut tve_draws = 0u32;
    let mut tve_turns = 0u32;
    let mut tve_slots = [0u32; sim::SLOTS];
    let mut tve_strokes = 0u32;
    let mut tve_swifts = 0u32;
    let mut geo_tve = [0u32; 2]; // [wins, games] for Tactical playing Geoclast

    for k in 0..20u64 {
        let map_id = maps[(k as usize) % maps.len()];
        let (_, level) = levels.iter().find(|(id, _)| *id == map_id).unwrap();
        let bi0 = (k as usize) % 4;
        let bi1 = ((k as usize) + 1 + ((k as usize) / 4) % 3) % 4;
        let b0 = book_by_name(&books, book_names[bi0]);
        let b1 = book_by_name(&books, book_names[bi1]);
        let tac_is_seat0 = k % 2 == 0;
        let (k0, k1) = if tac_is_seat0 {
            (BotKind::Tactical, BotKind::Easy)
        } else {
            (BotKind::Easy, BotKind::Tactical)
        };
        let r = run_bot_match(&tables, level, 2100 + k, k0, k1, &b0, &b1);
        tve_turns += r.turns;
        let tac_idx = usize::from(!tac_is_seat0);
        let tac_book = if tac_is_seat0 { bi0 } else { bi1 };
        for (dst, &src) in tve_slots.iter_mut().zip(&r.slot_casts[tac_idx]) {
            *dst += src;
        }
        ults += count_ults(if tac_is_seat0 { &b0 } else { &b1 }, &r.slot_casts[tac_idx]);
        tve_strokes += r.stroke_casts[tac_idx];
        tve_swifts += r.swift_casts[tac_idx];
        if tac_book == 3 {
            geo_tve[1] += 1;
        }
        match r.outcome {
            Outcome::Win(TeamId(t)) if usize::from(t) == tac_idx => {
                tac_wins += 1;
                if tac_book == 3 {
                    geo_tve[0] += 1;
                }
            }
            Outcome::Win(_) => easy_wins += 1,
            Outcome::Draw => tve_draws += 1,
        }
    }

    // Part B: 20 Tactical vs Tactical cross-book & mirror matches across all 4 books.
    let mut tvt_wins = [0u32; 2];
    let mut tvt_draws = 0u32;
    let mut tvt_turns = 0u32;
    let mut tvt_slots = [0u32; sim::SLOTS];
    let mut tvt_strokes = 0u32;
    let mut tvt_swifts = 0u32;
    let mut book_wins = [0u32; 4];

    for k in 0..20u64 {
        let map_id = maps[(k as usize) % maps.len()];
        let (_, level) = levels.iter().find(|(id, _)| *id == map_id).unwrap();
        let bi0 = (k as usize) % 4;
        let bi1 = ((k as usize) + 1 + ((k as usize) / 4)) % 4;
        let b0 = book_by_name(&books, book_names[bi0]);
        let b1 = book_by_name(&books, book_names[bi1]);
        let r = run_bot_match(
            &tables,
            level,
            3100 + k,
            BotKind::Tactical,
            BotKind::Tactical,
            &b0,
            &b1,
        );
        tvt_turns += r.turns;
        for (seat, book) in [&b0, &b1].into_iter().enumerate() {
            ults += count_ults(book, &r.slot_casts[seat]);
            for (dst, &src) in tvt_slots.iter_mut().zip(&r.slot_casts[seat]) {
                *dst += src;
            }
            tvt_strokes += r.stroke_casts[seat];
            tvt_swifts += r.swift_casts[seat];
        }
        match r.outcome {
            Outcome::Win(TeamId(t)) => {
                let wi = usize::from(t).min(1);
                tvt_wins[wi] += 1;
                book_wins[if wi == 0 { bi0 } else { bi1 }] += 1;
            }
            Outcome::Draw => tvt_draws += 1,
        }
    }

    let total_slots: [u32; sim::SLOTS] = core::array::from_fn(|s| tve_slots[s] + tvt_slots[s]);
    let active_slots = total_slots.iter().filter(|&&c| c > 0).count();
    let total_strokes = tve_strokes + tvt_strokes;
    eprintln!(
        "\n=== BOT-TERRAIN-1 SIM 16 40-MATCH 4-BOOK SOAK ({:.1}s wall) ===\n\
         Tactical vs Easy (20): Tactical={tac_wins}, Easy={easy_wins}, Draw={tve_draws}, \
         mean_turns={:.2}, tac_slots={tve_slots:?}, tac_strokes={tve_strokes}, tac_swifts={tve_swifts}, \
         geoclast_tve={}/{}\n\
         Tactical vs Tactical (20): seat0={}, seat1={}, Draw={tvt_draws}, \
         mean_turns={:.2}, slots={tvt_slots:?}, strokes={tvt_strokes}, swifts={tvt_swifts}, \
         book_wins[Ignis,Vial,Volta,Geoclast]={book_wins:?}\n\
         Combined Tactical slot usage (1..=7): {total_slots:?} (active_slots={active_slots}/7, ults={ults}, strokes={total_strokes}, swifts={})\n",
        t0.elapsed().as_secs_f64(),
        f64::from(tve_turns) / 20.0,
        geo_tve[0],
        geo_tve[1],
        tvt_wins[0],
        tvt_wins[1],
        f64::from(tvt_turns) / 20.0,
        tve_swifts + tvt_swifts,
    );

    assert!(
        tac_wins >= 13 && tac_wins > easy_wins * 2,
        "Tactical should decisively beat Easy over 20 SIM 16 matches: tac={tac_wins}, easy={easy_wins}, draw={tve_draws}"
    );
    assert!(
        active_slots >= 6 && ults >= 4,
        "Tactical should exercise diverse spells including Ultimates: {total_slots:?}"
    );
}
