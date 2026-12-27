//! P2b regressions from the QA1 multi-model playtest (`docs/playtest/qa-report-1.md`), on the
//! shipped content.

use std::sync::Arc;

use sim::{
    ArtificerId, Calamity, DamageCause, Level, MatId, MatchConfig, MatchInit, ModuleRef, Needs,
    PhaseTicks, SeatInit, ShotPreview, Sim, SimEvent, SpellRef, Spellbook, SuddenDeath, Tables,
    TeamId, TickInput, TombstoneMask, TurnPhase, WindPreset, buttons,
};

fn tables() -> Arc<Tables> {
    let set = content::load(&content::builtin::files()).expect("content loads");
    Arc::new(content::compile(&set).expect("content compiles"))
}

fn mat(t: &Tables, name: &str) -> MatId {
    let i = t.materials.iter().position(|m| m.name == name);
    MatId(u8::try_from(i.expect("material exists")).expect("< 64"))
}

const GRID_W: usize = 512;
const GRID_H: usize = 288;

/// A 512×288 level with a bedrock floor.
fn level(t: &Tables, spawns: Vec<(u16, u16)>) -> Level {
    let mut lv = Level::flat(512, 288);
    let bedrock = mat(t, "Bedrock");
    for c in &mut lv.cells[(GRID_H - 1) * GRID_W..] {
        *c = bedrock;
    }
    lv.spawns = spawns;
    lv
}

fn fill(t: &Tables, lv: &mut Level, x0: usize, y0: usize, x1: usize, y1: usize, name: &str) {
    let m = mat(t, name);
    for y in y0..=y1 {
        for x in x0..=x1 {
            lv.cells[y * GRID_W + x] = m;
        }
    }
}

fn init(t: &Arc<Tables>, level: Level, config: MatchConfig) -> MatchInit {
    MatchInit {
        seed: 2, // first_seat(2, 2) == seat 0
        config,
        level,
        seats: (0..2)
            .map(|team| SeatInit {
                team: TeamId(team),
                artificers: 1,
                spellbook: t.default_spellbook.clone(),
                tombstone: TombstoneMask::SOLID,
            })
            .collect(),
    }
}

fn tick(sim: &mut Sim, input: TickInput, all: &mut Vec<SimEvent>) {
    let i = match sim.needs() {
        Needs::Input(_) => input,
        _ => TickInput::default(),
    };
    sim.tick(i, all);
    sim.check_cells().expect("INV-4");
    sim.check_actors().expect("INV-5");
}

// ------------------------------------------------------------------------ F1

/// The m1 T20 pocket (QA1 F1, `playtests/m1-haiku-vs-bot`), cut from the replayed grid at
/// x 210..=251, y 225..=267: a metal drain pipe on the left, a stone slope over the right, a
/// 6 px gap above an 8 px artificer. `.` air, `#` stone, `m` metal, `~` water, `o` oil, `L` lava.
const M1_POCKET: [&str; 43] = [
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "............mmmm......####################",
    "o.....o.....mmmm......####################",
    "oooooooooooommmm......####################",
    "oooooooooooommmm......####################",
    "oooooooooooommmm......####################",
    "oooooooooooommmm......####################",
    "oooooooooooommmm......####################",
    "oooooooooooommmm......####################",
    "oooooooooooommmm......####################",
    "oooo~oooooo~mmmm..........################",
    "~~~~~~~~~~~~mmmm............##############",
    "~~~~~~~~~~~~mmmm.............#############",
    "~~~~~~~~~~~~mmmm..............############",
    "~~~~~~~~~~~~mmmm...............###########",
    "~~~~~~~~~~~~mmmm................##########",
    "~~~~~~~~~~~~mmmm................##########",
    "~~~~~~~~~~~~mmmm.................#########",
    "~~~~~~~~~~~~mmmm.................#########",
    "~~~~~~~~~~~~....~.....~~~~......~#########",
    "~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#########",
    "~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~########",
    "~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#########",
    "~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~~#########",
    "##########################################",
    "LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL#########",
    "LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##########",
    "LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL##########",
    "LLLLLLLLLLLLLLLLLLLLLLLLLLLLLLL###########",
    "LLLLLLLLLLLLLLLLLLLLLLLLLLLLLL############",
    "LLLLLLLLLLLLLLLLLLLLLLLLLLLLL#############",
    "LLLLLLLLLLLLLLLLLLLLLLLLLLLLL#############",
];

/// Sudden death from round 1 (the tide rises 14 px a round from round 2), short action phases.
fn tide_config() -> MatchConfig {
    MatchConfig {
        hp: 120,
        wind: WindPreset::Calm,
        phase_ticks: PhaseTicks {
            action: Some(120),
            ..PhaseTicks::default()
        },
        sudden_death: SuddenDeath {
            calamity: Some(Calamity::LavaTide),
            start_round: 1,
        },
        ..MatchConfig::duel()
    }
}

fn m1_pocket(t: &Tables) -> Level {
    let mut lv = level(t, vec![(230, 259), (400, 99)]);
    for (dy, row) in M1_POCKET.iter().enumerate() {
        for (dx, ch) in row.chars().enumerate() {
            let m = match ch {
                '#' => "Stone",
                'm' => "Metal",
                '~' => "Water",
                'o' => "Oil",
                'L' => "Lava",
                _ => "Air",
            };
            lv.cells[(225 + dy) * GRID_W + 210 + dx] = mat(t, m);
        }
    }
    // Under the cut, the rock the lava pool sits in; seat 1 waits on a ledge far away.
    fill(t, &mut lv, 200, 268, 259, 286, "Stone");
    fill(t, &mut lv, 380, 100, 419, 100, "Stone");
    lv
}

/// QA1 F1 (blocker): in the m1 pocket hover and walking cannot get the 8 px artificer through the
/// 6 px gap, and the lava tide burned it to death. It still cannot hover out, but once the tide
/// floods the sealed pocket the artificer is moved out of it after a few ticks' burn.
#[test]
fn m1_pocket_tide_frees_a_sealed_artificer() {
    let t = tables();
    let mut sim = Sim::new(t.clone(), &init(&t, m1_pocket(&t), tide_config())).expect("init");
    let start = sim.artificers()[0].pos;
    assert_eq!((start.x, start.y), (230, 253), "the m1 position");
    let mut ev = Vec::new();

    // Boxed in: a whole action phase of hover-left then hover-right goes nowhere.
    let mut probe = sim.clone();
    while probe.turn().phase != TurnPhase::Action {
        tick(&mut probe, TickInput::default(), &mut ev);
    }
    assert_eq!(probe.turn().active_artificer, Some(ArtificerId(0)));
    for k in 0..110 {
        let side = if k < 55 {
            buttons::LEFT
        } else {
            buttons::RIGHT
        };
        let input = TickInput {
            buttons: buttons::HOVER | side,
            ..TickInput::default()
        };
        tick(&mut probe, input, &mut ev);
    }
    let p = probe.artificers()[0].pos;
    assert!(
        p.y >= 250 && (226..=236).contains(&p.x),
        "still boxed in: {p:?}"
    );

    // Idle until the tide floods the pocket.
    ev.clear();
    let mut freed = None;
    for _ in 0..40_000 {
        if matches!(sim.needs(), Needs::Finished(_)) {
            break;
        }
        tick(&mut sim, TickInput::default(), &mut ev);
        let w = sim.artificers()[0];
        if freed.is_none() && !(222..=240).contains(&w.pos.x) {
            freed = Some((sim.turn().round, w.pos, w.hp));
            break;
        }
    }
    let (round, p, hp) = freed.expect("the tide moved the wizard out of the pocket");
    let tide: u32 = ev
        .iter()
        .map(|e| match e {
            SimEvent::Damage {
                artificer: ArtificerId(0),
                amount,
                cause: DamageCause::Tide,
                by: None,
                ..
            } => u32::from(*amount),
            _ => 0,
        })
        .sum();
    eprintln!("freed in round {round} at {p:?} with {hp} HP; tide damage {tide}");
    assert!(sim.artificers()[0].alive);
    assert!(
        tide <= 15,
        "one tick of the tide at most: {tide} before the rescue"
    );
}

// ------------------------------------------------------------------------ range (Neon's ruling B)

fn book(t: &Tables, name: &str) -> Spellbook {
    let set = content::load(&content::builtin::files()).expect("content loads");
    content::spellbooks(&set, t)
        .expect("books compile")
        .into_iter()
        .find(|b| b.name == name)
        .expect("book exists")
}

/// The farthest a spell lands on flat ground at full power, Calm wind, best 1° aim between 5° and
/// 85°, from a artificer standing at x = 20 (through the aim preview: up to 600 ticks).
fn max_flat_range(t: &Arc<Tables>, spell_slots: SpellRef) -> i32 {
    let mut b = book(t, "Vial");
    b.spells[1] = spell_slots;
    let mut seat0 = init(
        t,
        level(t, vec![(20, 286), (500, 286)]),
        MatchConfig {
            wind: WindPreset::Calm,
            ..MatchConfig::duel()
        },
    );
    seat0.seats[0].spellbook = b;
    let mut sim = Sim::new(t.clone(), &seat0).expect("init");
    let mut ev = Vec::new();
    while sim.turn().phase != TurnPhase::Action {
        tick(&mut sim, TickInput::default(), &mut ev);
    }
    let x0 = sim.artificers()[0].pos.x;
    let mut out = ShotPreview::default();
    let mut best = 0;
    for deg in 5..=85u32 {
        let aim = u16::try_from(deg * 65_536 / 360).expect("< 2^16");
        sim.preview_shot(ArtificerId(0), 1, aim, 100, 600, &mut out)
            .expect("preview");
        if let Some(i) = out.impact
            && i.at.y >= 280
        {
            best = best.max(i.at.x - x0);
        }
    }
    best
}

fn wand(t: &Tables, slots: &[(&str, Option<&str>)]) -> SpellRef {
    SpellRef(
        slots
            .iter()
            .map(|&(id, m)| ModuleRef {
                module: u8::try_from(
                    t.modules
                        .iter()
                        .position(|x| x.id == id)
                        .expect("module exists"),
                )
                .expect("< 256"),
                material: m.map(|m| mat(t, m)),
            })
            .collect(),
    )
}

/// Neon's ruling B: a full-power lob comfortably spans ~240–320 px on flat ground (Ignis spell 3,
/// the Brimstone Mortar, and a plain flask).
#[test]
fn full_power_lobs_span_the_duel_distance() {
    let t = tables();
    let mortar = max_flat_range(
        &t,
        wand(
            &t,
            &[
                ("heavy_mortar", None),
                ("lobbed_bomb", None),
                ("on_impact", None),
                ("flask", Some("Brimstone")),
            ],
        ),
    );
    let bomb = max_flat_range(&t, wand(&t, &[("lobbed_bomb", None)]));
    let flask = max_flat_range(&t, wand(&t, &[("flask", Some("Oil"))]));
    eprintln!(
        "max flat range: Brimstone Mortar {mortar} px, lobbed bomb {bomb} px, flask {flask} px"
    );
    for (name, r) in [("mortar", mortar), ("bomb", bomb), ("flask", flask)] {
        assert!((240..=330).contains(&r), "{name} spans {r} px");
    }
}
