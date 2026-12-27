//! Measurement only. Execute the league schedule without access to files on the runner.
//! Only the chain's flat damage differs. Never write replays using overlaid tables.
use super::*;
#[path = "../damage_types/books.rs"]
mod books;

const ROSTER: &str = include_str!("../../../../playtests/league/sonnet-s1/round-4-entries.json");

fn range(t: &Arc<Tables>, part: usize, parts: usize) -> Result<(), String> {
    let mut spells = vec![
        "ball explosive", "ball explosive power_up", "ball explosive power_up power_up",
        "ball explosive size_up", "ball on_impact ball explosive",
        "ball element:Gunpowder on_impact ball explosive",
        "ball element:Gunpowder explosive on_impact liquid:Lava",
        "ball element:Gunpowder explosive on_impact liquid:Acid",
        "ball element:Gunpowder on_impact liquid:Lava",
        "ball element:Gunpowder on_impact liquid:Acid",
        "ball element:Gunpowder explosive on_impact ball element:Lava",
        "ball element:Gunpowder explosive on_impact ball element:Acid",
        "liquid:Lava", "liquid:Acid", "line element:Electricity",
    ].into_iter().map(str::to_owned).collect::<Vec<_>>();
    for e in ["Gunpowder","Lava","Acid","Fire","Electricity","Slime","Water","Oil","ArcaneFlux"] {
        for tail in ["explosive", "explosive power_up", "explosive power_up power_up", "explosive size_up", "homing_drift explosive"] {
            spells.push(format!("ball element:{e} {tail}"));
        }
    }
    for (idx,text) in spells.iter().enumerate() {
        if idx % parts != part {continue;}
        let spell = content::starter::recipe(t, 0, text)?;
        let trial = json!({"pilot":"guided-3","risk":"normal","lift":15,"power":75});
        let result = measure::spell(t, &spell, &trial, 0);
        println!("{}",json!({"recipe":text,"points":sim::spell_points(t,&spell.0),
            "close": result["against_a_target_at_arms_length"],
            "far": result["against_a_standing_target"]}));
    }
    Ok(())
}

fn bot(book: Spellbook, template: &Entry) -> Entry {
    Entry {book, pilot:"tactical", script:template.script.clone()}
}

fn pair(t: &Tables, template: &Entry, recipes: [&str;7]) -> Vec<Entry> {
    [false,true].map(|lava| {
        let mut book=t.default_spellbook.clone();
        book.name=(if lava {"Lava"} else {"Mix"}).into();
        for (slot,text) in recipes.iter().enumerate() {
            let r=if lava {books::lava_only(text)} else {text.to_string()};
            *book.slot_mut(slot as u8).unwrap().0=content::starter::recipe(t,slot,&r).unwrap();
        }
        assert_eq!(sim::book_points(t,&book),100);
        sim::validate_spellbook(t,&book).unwrap();
        bot(book,template)
    }).to_vec()
}

pub(super) fn run(base: Arc<Tables>, args:&[String]) -> Result<(),String> {
    let part:usize=args[0].parse().unwrap();
    let parts:usize=args[1].parse().unwrap();
    let group=args[2].as_str();
    let roster: Vec<Value>=serde_json::from_str(ROSTER).unwrap();
    let levels=content::builtin::levels().unwrap();
    let options=Options {shake:shake::Shake::parse("3,3").unwrap(),..Options::default()};
    for arg in &args[3..] {
        let damage:u16=arg.parse().unwrap();
        let mut t=base.clone();
        let b=Arc::make_mut(&mut t).blasts.iter_mut().find(|b| b.name=="gunpowder_cell").unwrap();
        assert_eq!(b.damage,30);
        b.damage=damage;
        println!("powder {damage} {group}");
        if group=="range" {
            range(&t,part,parts)?;
            continue;
        }
        let entries=roster.iter().map(|e|parse(&t,e)).collect::<Result<Vec<_>,_>>()?;
        let play=|tag:&str,players:&[Entry],round:u64,repeats:usize|{
            for (i,(map,seed,seats)) in schedule(players.len(),levels.len(),round,repeats).into_iter().enumerate() {
                if i%parts!=part {continue;}
                let (name,level)=&levels[map];
                let mut row=duel(&t,name,level,seed,seats.map(|j|&players[j]),options,&mut Vec::new());
                row["panel"]=json!(tag);
                println!("{row}");
            }
        };
        match group {
            "round"|"fresh"=>{
                let start=if group=="round"{4}else{7};
                play("league",&entries,start,1);
                for round in start..start+3 {
                    for i in (part..60).step_by(parts) {
                        table::run(&t,&levels,&entries,(round,1),options,Some((i,1)),None)?;
                    }
                }
            }
            "books"=>{
                let starters:Vec<_>=content::starter::books(&t)?.into_iter().map(|(b,_)|bot(b,&entries[0])).collect();
                play("starter",&starters,9,18);
                play("burst",&pair(&t,&entries[0],books::BURST),10,180);
                play("pool",&pair(&t,&entries[0],books::FULL),11,180);
            }
            _=>return Err("choose round, fresh, books or range".into()),
        }
    }
    Ok(())
}
