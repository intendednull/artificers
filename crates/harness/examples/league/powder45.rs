//! Experiment panel for the Simulations workflow. A commit pins the rules.
use super::*;
const ROSTER: &str = include_str!("../../../../playtests/league/sonnet-s1/round-4-entries.json");
const GUN: &str = "ball element:Gunpowder explosive";
const MIX: [&str; 2] = [
    "ball element:Gunpowder explosive on_impact liquid:Lava",
    "ball element:Gunpowder explosive on_impact liquid:Acid",
];

pub(super) fn run(t: &Arc<Tables>, args: &[String]) -> Result<(), String> {
    let [part, parts, group] = args else {
        return Err("expected PART PARTS shots|duels|round|all".into());
    };
    let part = part.parse::<usize>().map_err(|_| "invalid part")?;
    let parts = parts.parse::<usize>().map_err(|_| "invalid parts")?;
    if part >= parts || !matches!(group.as_str(), "shots" | "duels" | "round" | "all") {
        return Err("invalid shard or group".into());
    }
    let levels = content::builtin::levels().unwrap();
    if group == "shots" || group == "all" {
        let mut index = 0;
        for gap in [40, 100, 220] {
            for recipe in [
                GUN,
                MIX[0],
                MIX[1],
                "ball explosive",
                "ball explosive size_up",
                "ball element:Acid explosive",
                "ball element:Lava explosive",
                "liquid:Lava size_up size_up",
                "liquid:Acid size_up size_up",
            ] {
                if index % parts == part {
                    measure::walk::run(t, recipe, gap, 8)?;
                }
                index += 1;
            }
        }
        for style in ["keg", "trail"] {
            for offset in 0..4 {
                for gap in 0..12 {
                    if index % parts == part {
                        barrels(t, gap, style, offset);
                    }
                    index += 1;
                }
            }
        }
    }
    if group == "shots" {
        return Ok(());
    }
    let roster: Vec<Value> = serde_json::from_str(ROSTER).unwrap();
    let entries = roster
        .iter()
        .map(|e| parse(t, e))
        .collect::<Result<Vec<_>, _>>()?;
    let opts = Options {
        shake: shake::Shake::parse("3,3").unwrap(),
        ..Options::default()
    };
    for (i, (map, seed, seats)) in schedule(entries.len(), levels.len(), 4, 1)
        .into_iter()
        .enumerate()
    {
        if i % parts == part {
            let (name, level) = &levels[map];
            let row = duel(
                t,
                name,
                level,
                seed,
                seats.map(|j| &entries[j]),
                opts,
                &mut Vec::new(),
            );
            println!("{row}");
        }
    }
    if group == "duels" {
        return Ok(());
    }
    for round in 4..=6 {
        for i in (part..60).step_by(parts) {
            table::run(t, &levels, &entries, (round, 1), opts, Some((i, 1)), None)?;
        }
    }
    Ok(())
}

fn barrels(t: &Arc<Tables>, part: usize, style: &str, offset: u32) {
    use sim::{Act, MatId, SimEvent, TurnPhase};
    let mut level = content::builtin::levels()
        .unwrap()
        .into_iter()
        .find(|(m, _)| *m == "gallows_bridges")
        .unwrap()
        .1;
    let mut book = t.default_spellbook.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) {
        s.0.clear();
    }
    book.spells[0] =
        content::starter::recipe(t, 0, "ball straight element:Fire explosive").unwrap();
    let mut config = sim::MatchConfig::duel();
    config.hp = 300;
    let mat = |s: &str| MatId(t.materials.iter().position(|m| m.name == s).unwrap() as u8);
    level.meta.spawns = vec![[140, 155], [295 + part as u16 * 3, 155]];
    if style == "keg" {
        level.meta.spawns[0][0] = 189;
    }
    let mut rect = |a: usize, b: usize, c: usize, d: usize, m: MatId| {
        for y in b..=d {
            for x in a..=c {
                level.cells[y * 512usize + x] = m;
            }
        }
    };
    rect(114usize, 0usize, 398usize, 155usize, MatId::AIR);
    rect(118, 156, 394, 161, mat("Stone"));
    rect(118, 162, 394, 164, mat("Wood"));
    for x in [230, 244, 258, 272] {
        rect(x, 142, x + 13, 155, mat("Wood"));
        rect(x + 1, 143, x + 12, 154, mat("Gunpowder"));
    }
    if style == "trail" {
        rect(160, 142, 285, 155, MatId::AIR);
        rect(160, 152, 285, 155, mat("Gunpowder"));
        rect(160, 143, 165, 155, mat("Gunpowder"));
    }
    assert!(level.validate(t).ok(), "{:?}", level.validate(t));
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: sim::TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let (start, blobs) = content::local_start(4, config, &level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let start = sim.artificers()[1];
    let mut out = vec![];
    let mut peak = 0;
    let mut hit = false;
    let mut burn = 0u32;
    let mut cast = false;
    while sim.tick_count() < 1400 {
        let tick = sim.tick_count();
        if sim.turn().turn > 0 && matches!(sim.needs(), Needs::Input(_))
            || matches!(sim.needs(), Needs::Finished(_))
        {
            break;
        }
        let mut input = TickInput::default();
        if tick >= 90 + offset * 6 && !cast && sim.turn().phase == TurnPhase::Action {
            assert_eq!(sim.turn().active_seat, Some(sim::SeatId(0)));
            input.act = Some(Act::Cast {
                slot: 0,
                power: 100,
            });
            cast = true;
        }
        out.clear();
        sim.tick(input, &mut out);
        for e in &out {
            if let SimEvent::Damage {
                artificer: sim::ArtificerId(1),
                amount,
                kind,
                ticked,
                ..
            } = *e
            {
                hit |= ticked && kind == sim::DamageKind::Blast;
                if kind == sim::DamageKind::Burn {
                    burn += u32::from(amount);
                }
            }
        }
        peak = peak.max((sim.artificers()[1].pos.x - start.pos.x).abs());
    }
    assert!(cast);
    println!(
        "{}",
        json!({"barrel":style,"mark":part,"offset":offset,"hit":hit,"peak":peak,"burn":burn})
    );
}
