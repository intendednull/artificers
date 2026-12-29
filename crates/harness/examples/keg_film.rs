//! Film a self-shot or a shot down a row of barrels. Before and after take the
//! first position at which a reaction reaches the marked player, before it moves.
#[path = "league/film.rs"]
mod film;
use sim::{Act,DamageKind,Needs,Sim,SimEvent,TickInput,TurnPhase,MatId};

fn main(){
    let out=std::env::args().nth(1).unwrap();
    let (t,_)=harness::play::content().unwrap();
    let levels=content::builtin::levels().unwrap();
    for (map,id) in ["gallows_bridges","powder_mill","volcanic_forge"].iter().enumerate(){
        for shot in 0u16..5 {
            let mut saved=false;
            for trial in 0..40u16 {
                let mut level=levels.iter().find(|(k,_)|k==id).unwrap().1.clone();
                let mut book=t.default_spellbook.clone();
                for spell in book.spells.iter_mut().chain(&mut book.ultimates) {spell.0.clear();}
                book.spells[0]=content::starter::recipe(&t,0,"ball straight element:Fire explosive").unwrap();
                let frame=if map==0 { [90,96,108,90,108][shot as usize] } else {90+u32::from(shot)*3};
                let mut config=sim::MatchConfig::duel();
                config.hp=300;
                config.gravity=level.meta.gravity().unwrap();
                config.wind=level.meta.wind();
                let mut aim=0;
                if map==0 {
                    let mat=|s:&str| MatId(t.materials.iter().position(|m|m.name==s).unwrap() as u8);
                    let trail=shot>=3;
                    let gap=([0,1,0,2,0][shot as usize]+trial)%4;
                    level.meta.spawns=vec![[if trail{140}else{189},155],[295+gap*3,155]];
                    let mut rect=|a:usize,b:usize,c:usize,d:usize,m:MatId|{
                        for y in b..=d{for x in a..=c{level.cells[y*512+x]=m;}}
                    };
                    rect(114,0,398,155,MatId::AIR);
                    rect(118,156,394,161,mat("Stone"));
                    rect(118,162,394,164,mat("Wood"));
                    for x in [230,244,258,272]{
                        rect(x,142,x+13,155,mat("Wood"));
                        rect(x+1,143,x+12,154,mat("Gunpowder"));
                    }
                    if trail{
                        rect(160,142,285,155,MatId::AIR);
                        rect(160,152,285,155,mat("Gunpowder"));
                        rect(160,143,165,155,mat("Gunpowder"));
                    }
                    config.wind=sim::MatchConfig::duel().wind;
                } else {
                    // Unchanged terrain and physics, legal standing positions by
                    // the shipped barrels, then light your own fuse.
                    let near=(shot+trial%5)%5;
                    let right=shot%2==0;
                    let (x,y,angle)=if map==1 {
                        (if right {182-2*near}else{330+2*near},130,[0,2500,4700,1100,6000,9000,3100,1300][(trial/5)as usize])
                    }else{
                        (if right {344-2*near}else{168+2*near},217,[6500,8000,4700,10000,12000,14000,5500,9200][(trial/5)as usize])
                    };
                    aim=if right{angle}else{32768-angle};
                    level.meta.spawns=vec![[x,y],level.meta.spawns[if right && map==1 || !right && map==2 {1}else{0}]];
                }
                if !level.validate(&t).ok(){continue;}
                let seats=[0,1].map(|i|content::LocalSeat{team:sim::TeamId(i),spellbook:book.clone(),skin:None});
                let (start,blobs)=content::local_start(4,config,&level,&seats).unwrap();
                let init=content::resolve(&start,&blobs,&t).unwrap();
                let mut sim=Sim::new(t.clone(),&init).unwrap();
                let mut events=vec![];
                let mut inputs=vec![];
                let mut cast=false;
                let mut hit=None;
                let target=usize::from(map==0);
                let mut start=sim.artificers()[target].pos;
                let mut flight=vec![];
                let (mut peak,mut rise,mut burn)=(0,0,0u32);
                while sim.tick_count()<1400 {
                    let tick=sim.tick_count();
                    if tick>frame+55 && hit.is_none(){break;}
                    if sim.turn().turn>0 && matches!(sim.needs(),Needs::Input(_)) || matches!(sim.needs(),Needs::Finished(_)){break;}
                    let mut input=TickInput::default();
                    if tick>=frame && !cast && sim.turn().phase==TurnPhase::Action{
                        assert_eq!(sim.turn().active_seat,Some(sim::SeatId(0)));
                        assert!(sim.artificers()[target].grounded);
                        input.aim=aim;
                        input.act=Some(Act::Cast{slot:0,power:100});
                        cast=true;
                        start=sim.artificers()[target].pos;
                    }
                    if let Needs::Input(seat)=sim.needs(){inputs.push((seat,sim.turn().turn,input));}
                    events.clear();
                    sim.tick(input,&mut events);
                    for e in &events{
                        if let SimEvent::Damage{artificer,amount,ticked,kind,..}=*e
                            && usize::from(artificer.0)==target {
                            if ticked && kind==DamageKind::Blast {hit.get_or_insert(tick+1);}
                            if kind==DamageKind::Burn {burn+=u32::from(amount);}
                        }
                    }
                    let me=sim.artificers()[target];
                    if let Some(first)=hit{
                        peak=peak.max((me.pos.x-start.x).abs());
                        rise=rise.max(start.y-me.pos.y);
                        if tick<first+110{flight.push([tick as i32+1,me.pos.x,me.pos.y,me.vx,me.vy,i32::from(me.hp)]);}
                    }
                }
                if let Some(first)=hit {
                    assert!(cast);
                    let tag=format!("{map}-{shot}");
                    let log=serde_json::json!({"id":id,"shot":shot,"trial":trial,"spawns":level.meta.spawns,"aim":aim,"at":first,"rise":rise,"across":peak,"burn":burn,"trajectory":flight});
                    println!("{tag} {id} trial {trial} at {first}, rise {rise}, across {peak}, burn {burn}");
                    let names=if map==0{["Fuse","Catch"]}else{["Fuse","Guest"]};
                    let bytes=film::save(&t,&level,&init,&inputs,&names,sim.state_hash()).unwrap();
                    std::fs::write(format!("{out}/{tag}.artreplay"),bytes).unwrap();
                    std::fs::write(format!("{out}/{tag}.json"),log.to_string()).unwrap();
                    saved=true;
                    break;
                }
            }
            assert!(saved,"{id} {shot} had no powder reach them");
        }
    }
}
