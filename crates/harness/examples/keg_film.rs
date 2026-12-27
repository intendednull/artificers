//! Same Gallows test stage and input. The book label selects the film's rules.
use sim::{Act, MatId, Needs, Sim, SimEvent, TickInput, TurnPhase};
#[path = "league/film.rs"]
mod film;
fn main() {
    let part:usize=std::env::args().nth(1).unwrap().parse().unwrap();
    for style in ["keg","trail"] {
        for offset in 0..4 {
            for gap in part*3..part*3+3 {
                println!("trial {style} {offset} {gap}");
                run(gap,style,offset);
            }
        }
    }
}
fn run(part: usize, style:&str, offset:u32) {
    let file = "250".to_owned();
    let (t, _) = harness::play::content().unwrap();
    for (i,m) in t.materials.iter().enumerate(){println!("mat {i} {}",m.name);}
    let mut level = content::builtin::levels().unwrap().into_iter()
        .find(|(m,_)| *m == "gallows_bridges").unwrap().1;
    let mut book = t.default_spellbook.clone();
    book.name = file.clone();
    for s in book.spells.iter_mut().chain(&mut book.ultimates) { s.0.clear(); }
    book.spells[0] = content::starter::recipe(&t, 0, "ball straight element:Fire explosive").unwrap();
    let mut config = sim::MatchConfig::duel();
    config.hp = 300;
    let mat = |s: &str| MatId(t.materials.iter().position(|m| m.name == s).unwrap() as u8);
    level.meta.spawns = vec![[140, 155], [295+part as u16*3, 155]];
    if style=="keg" {level.meta.spawns[0][0]=189;}
    let mut rect = |a:usize,b:usize,c:usize,d:usize,m:MatId| {
        for y in b..=d {
            for x in a..=c { level.cells[y*512usize+x] = m; }
        }
    };
    rect(114usize,0usize,398usize,155usize,MatId::AIR);
    rect(118,156,394,161,mat("Stone"));
    rect(118,162,394,164,mat("Wood"));
    for x in [230,244,258,272] {
        rect(x,142,x+13,155,mat("Wood"));
        rect(x+1,143,x+12,154,mat("Gunpowder"));
    }
    if style=="trail" {
        rect(160,142,285,155,MatId::AIR);
        rect(160,152,285,155,mat("Gunpowder"));
        rect(160,143,165,155,mat("Gunpowder"));
    }
    assert!(level.validate(&t).ok(), "{:?}", level.validate(&t));
    let seats = [0,1].map(|i|content::LocalSeat{team:sim::TeamId(i),spellbook:book.clone(),skin:None});
    let (start, blobs) = content::local_start(4, config, &level, &seats).unwrap();
    let init = content::resolve(&start, &blobs, &t).unwrap();
    let mut sim = Sim::new(t.clone(), &init).unwrap();
    let mut inputs = Vec::new();
    let mut out = vec![];
    let mut cast=false;
    while sim.tick_count()<1400 {
        let tick = sim.tick_count();
        if sim.turn().turn>0 && matches!(sim.needs(),Needs::Input(_)) || matches!(sim.needs(),Needs::Finished(_)) {break;}
        let mut input=TickInput::default();
        if tick>=90 + offset * 6 && !cast && sim.turn().phase==TurnPhase::Action {
            input.aim=if sim.turn().active_seat==Some(sim::SeatId(0)) {0} else {32768};
            input.act=Some(Act::Cast{slot:0,power:100});
            cast=true;
        }
        if let Needs::Input(seat)=sim.needs(){inputs.push((seat,sim.turn().turn,input));}
        out.clear();
        sim.tick(input,&mut out);
        if sim.stats().damage_tick {println!("reset {tick}");}
        for e in &out {
            if matches!(e,SimEvent::Damage{..}|SimEvent::Cast{..}|SimEvent::InputRejected{..}) {println!("{tick} {e:?}");}
        }
        if tick>=90 + offset * 6 && tick<=150 + offset * 6 && part<=4 {
            let mut tiles=String::new();
            for y in 120..160 {
                for x in 260..340 {
                    let m=sim.cells()[y*512+x].mat;
                    let id=if sim.blocks_here(x as i32,y as i32){m.0+64}else{m.0};
                    tiles.push(char::from(id+40));
                }
            }
            let p=sim.artificers()[1];
            println!("grid {tick} {} {} {} {} {} {}",p.pos.x,p.pos.y,p.vx,p.vy,p.hp,tiles);
        }
        if tick%3==0 && tick>=90 + offset * 6 && tick<=280 {
            let p=sim.artificers()[1];
            println!("at {tick} {} {} {}",p.pos.x,p.pos.y,p.hp);
        }
    }
    let bytes=film::save(&t,&level,&init,&inputs,&["Fuse","Catch"],sim.state_hash()).unwrap();
    std::fs::write(format!("{}/{file}.artreplay",std::env::var("JSON").unwrap()),bytes).unwrap();
}
