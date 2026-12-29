//! Experiment panel for the Simulations workflow. A commit pins the rules.
use super::*;
const ROSTER: &str = include_str!("../../../../playtests/league/sonnet-s1/round-4-entries.json");
const GUN: &str = "ball element:Gunpowder explosive";
const MIX: [&str; 2] = [
    "ball element:Gunpowder explosive on_impact liquid:Lava",
    "ball element:Gunpowder explosive on_impact liquid:Acid",
];

pub(super) fn run(t: &Arc<Tables>, args: &[String]) -> Result<(), String> {
    let part: usize = args[0].parse().unwrap();
    let parts: usize = args[1].parse().unwrap();
    let group = &args[2];
    if group == "churn" {
        for (i, (w,h)) in [(256,160),(256,512),(512,288),(1024,256),(768,432),(1024,576)].into_iter().enumerate() {
            if i%parts==part {
                for seed in [7,11,19] {
                    let trail=harness::hash_trail_sized(w,h,seed,300,60)?;
                    println!("trail {w}x{h} {seed} {trail:?}");
                }
            }
        }
        return Ok(());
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
                    for row in measure::walk::samples(t, recipe, gap, 8)? { println!("{row}"); }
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
    if group=="slow" {
        if part == 0 {table::run(t,&levels,&entries,(4,1),opts,Some((45,1)),None)?;}
        if part == 1 {table::run(t,&levels,&entries,(5,1),opts,Some((36,1)),None)?;}
        return Ok(());
    }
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
    let mut starters = Vec::new();
    for (book,_) in content::starter::books(t)? {
        starters.push(Entry{book,script:entries[0].script.clone(),pilot:"tactical"});
    }
    for (i,(map,seed,seats)) in schedule(5,levels.len(),4,9).into_iter().enumerate(){
        if i%parts==part {
            let (name,level)=&levels[map];
            println!("{}",duel(t,name,level,seed,seats.map(|j|&starters[j]),opts,&mut Vec::new()));
        }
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
        content::starter::recipe(&t, 0, "ball straight element:Fire explosive").unwrap();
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
    assert!(level.validate(&t).ok(), "{:?}", level.validate(&t));
    let seats = [0, 1].map(|i| content::LocalSeat {
        team: sim::TeamId(i),
        spellbook: book.clone(),
        skin: None,
    });
    let (start, blobs) = content::local_start(4, config, &level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let start = sim.artificers()[1];
    let mut out = vec![];
    let mut peak = 0;
    let mut rise = 0;
    let mut max_us=0;
    let mut first=None;
    let mut spans=Vec::new();
    let mut kinds=std::collections::BTreeMap::<String,u32>::new();
    let mut max_blast=0;
    let mut damage_tick=0;
    let mut after=0;
    let mut trace=Vec::new();
    let mut last_x=start.pos.x;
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
        let before=std::time::Instant::now();
        sim.tick(input, &mut out);
        max_us=max_us.max(before.elapsed().as_micros() as u64);
        if sim.stats().damage_tick {damage_tick=0;}
        let player=sim.artificers()[1];
        let mut explosions=Vec::new();
        for e in &out {
            if let SimEvent::Explosion{at,radius}=e {
                if (at.x-player.pos.x).abs()<=26 {explosions.push([at.x,at.y,i32::from(*radius)]);}
            }
            if let SimEvent::Damage {
                artificer: sim::ArtificerId(1),
                amount,
                kind,
                ticked,
                ..
            } = *e
            {
                *kinds.entry(format!("{kind:?}")).or_default()+=u32::from(amount);
                if ticked && kind == sim::DamageKind::Blast {
                    hit=true;
                    first.get_or_insert(tick);
                    damage_tick+=u32::from(amount);
                    max_blast=max_blast.max(damage_tick);
                    spans.push(tick);
                }
                if first.is_some_and(|n| tick>n) {after+=u32::from(amount);}
                if kind == sim::DamageKind::Burn {
                    burn += u32::from(amount);
                }
            }
        }
        if let Some(begin)=first {
            if tick-begin<7 || (tick-begin)%5==0 && tick-begin<=90 {
                trace.push(json!([tick-begin,player.pos.x,player.pos.y,player.vx,player.vy,explosions]));
            }
            if tick==begin+3 {last_x=player.pos.x;}
        }
        rise=rise.max(start.pos.y-player.pos.y);
        peak=peak.max(player.pos.x-start.pos.x);
    }
    assert!(cast);
    println!(
        "{}",
        json!({"barrel":style,"mark":part,"offset":offset,"hit":hit,"peak":peak,"burn":burn,"kinds":kinds,"after":after,"rise":rise,"max_us":max_us,"max_blast":max_blast,
          "spans":spans,"dx3":last_x-start.pos.x,"trace":trace})
    );
}
