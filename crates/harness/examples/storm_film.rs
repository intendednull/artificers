//! Film only. Script two Zephyr Live openings, with a stationary and a moving opponent.
use sim::{Act,DamageCause,MatchConfig,MatchMode,MatId,Sim,SimEvent,Tables,TickInput,buttons};
use std::sync::Arc;
#[path="league/storm_save.rs"]
mod film;

fn main(){
 let (t,_)=harness::play::content().unwrap();
 let entries:serde_json::Value=serde_json::from_str(include_str!("../../../content/five-candidates.json")).unwrap();
 for (n,tag) in ["A","B","C"].into_iter().enumerate(){
    let mut book=content::starter::books(&t).unwrap()[4].0.clone();
    for (j,row) in entries[2*n+1]["spells"].as_array().unwrap().iter().enumerate(){
        *book.slot_mut(j as u8).unwrap().0=content::starter::recipe(&t,j,row[1].as_str().unwrap()).unwrap();
    }
    assert_eq!(sim::book_points(&t,&book),100);
    for (map,run) in [("gallows_bridges",false),("crystal_conduit",true)]{
        let mut best=None;
        for dist in [90,110,76,98,64,120]{
            let level=stage(&t,map,run,dist);
            let seats=[0,1].map(|i|content::LocalSeat{team:sim::TeamId(i),spellbook:book.clone(),skin:None});
            let mut config=MatchConfig::duel();
            config.mode=MatchMode::Live;
            let (start,blobs)=content::local_start(42,config,&level,&seats).unwrap();
            let init=content::resolve(&start,&blobs,&t).unwrap();
            let mut sim=Sim::new(t.clone(),&init).unwrap();
            let mut inputs=vec![];
            let mut ev=vec![];
            let mut fog_damage=0;
            for tick in 0u32..148{
                if [86,94,103,111,119,127,135,143].contains(&tick) {
                    for lift in [0,3,6,-2,10]{
                        let mut copy=sim.clone();
                        let mut script=inputs.clone();
                        let (mut direct,mut arc,mut zap,mut recoil)=(0,0,0,0);
                        for u in tick..210{
                            let mut a=[TickInput::default();2];
                            if u==tick{
                                a[0].act=Some(Act::Cast{slot:3,power:100});
                                a[0].aim=agent::angle_from_decideg(if run {1800-lift*10} else {lift*10});
                            }
                            script.push(a);
                            ev.clear();
                            copy.tick_multi(&a,&mut ev);
                            for e in &ev{
                                if let SimEvent::Damage{artificer,kind:_,cause,ticked,amount,..}=*e{
                                    if artificer.0==0{recoil+=i32::from(amount);}
                                    if artificer.0==1 && cause==DamageCause::Hit {direct+=i32::from(amount);}
                                    if artificer.0==1 && cause==DamageCause::Arc && ticked && copy.recent_discharges().any(|d|d.tick==u+1) {arc+=i32::from(amount);}
                                }
                            }
                            for d in copy.recent_discharges().filter(|d|d.tick==u+1){zap+=d.cells.len() as i32;}
                            if u>tick+32 && arc==0 {break;}
                        }
                        let score=arc*80+zap+direct*2-recoil*8+fog_damage;
                        if arc>0 && best.as_ref().is_none_or(|(s,_,_)|score>*s){
                            let bytes=film::save(&t,&level,&init,&script,&["Zephyr","Rival"],copy.state_hash()).unwrap();
                            best=Some((score,bytes,format!("gap {dist} Dart at {tick} lift {lift}, fog {fog_damage}, direct {direct}, discharge {arc}, cells {zap}, recoil {recoil}")));
                        }
                    }
                }
                let mut a=[TickInput::default();2];
                if tick==42 {a[0].act=Some(Act::Cast{slot:0,power:100});}
                if (43..65).contains(&tick){a[0].buttons=if run{buttons::RIGHT}else{buttons::LEFT};}
                if run && tick<60{a[1].buttons=buttons::LEFT;}
                if run {a[0].aim=32768; a[1].buttons=if tick<60{buttons::RIGHT}else{0};}
                inputs.push(a);
                ev.clear();
                sim.tick_multi(&a,&mut ev);
                for e in &ev{
                    if let SimEvent::Damage{artificer,amount,..}=*e && artificer.0==1{fog_damage+=i32::from(amount);}
                }
            }
            if best.as_ref().is_some_and(|(s,_,_)|*s>=800){break;}
        }
        let (_,bytes,msg)=best.expect("a real paid discharge");
        println!("{tag} {map} {msg}");
        std::fs::write(format!("duel/{tag}{map}.artreplay"),bytes).unwrap();
    }
 }
}
fn stage(t:&Arc<Tables>,map:&str,run:bool,dist:u16)->content::LevelData{
 let mut level=content::builtin::levels().unwrap().into_iter().find(|(m,_)|*m==map).unwrap().1;
 let stone=MatId(t.materials.iter().position(|m|m.name=="Stone").unwrap()as u8);
 for y in 64..169 {for x in 103..410 {level.cells[y*512+x]=if y<156 {MatId::AIR}else{stone};}}
 level.meta.spawns=if run{vec![[316,155],[316-dist-60,155]]}else{vec![[192,155],[192+dist,155]]};
 assert!(level.validate(t).ok(),"{:?}",level.validate(t));
 level
}
