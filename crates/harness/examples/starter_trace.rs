//! Measurement only: mirrored starter duels, real accepted casts and cloud contact.
//! Simulations: starter_trace {part} {parts} turns|live|exact|stock START REPEATS.
use std::sync::Arc;
use agent::{Bot,BotKind,Controller,MatchInfo,LiveBot};
use sim::{Sim,SimEvent,Tables,SeatId,TickInput,Act,Needs,MatchMode,MatchInit,DamageKind,DamageCause,Px,ArtificerView};
use serde_json::json;
#[path="league/shake.rs"]
mod shake;

fn dist(a:Px,b:Px)->i32{((a.x-b.x).pow(2)+(a.y-b.y).pow(2)).isqrt()}
fn mask(a:&ArtificerView, s:&Sim,live:bool)->u8{
    let cd=if live {s.live_cooldowns(a.id).unwrap().0} else {a.cooldowns.map(u16::from)};
    cd.iter().enumerate().fold(0,|r,(j,&n)|r | if n==0{1<<j}else{0})
}
fn cloud(book:usize,slot:u8)->Option<DamageKind>{
    use DamageKind::*;
    match (book,slot) {
        (0,4)|(4,5|6)=>Some(Burn),
        (1,4)|(4,0)=>Some(Shock),
        (2,3)=>Some(Corrode),
        (2,5)=>Some(Choke),
        _=>None
    }
}
fn bolt(book:usize,slot:u8)->bool{(book==1 && matches!(slot,2|3|5|6)) || (book==4 && slot==3)}

#[derive(Default)]
struct Shot {
    who:usize,slot:u8,tick:u32,turn:u32,gap:i32,ready:u8,wet:bool,fog:bool,own_fog:bool,
    before:bool, elapsed:u32, stream:Option<i32>, first:Option<(u32,Px)>,
    inside:u32, fixed:u32, self_inside:u32,
    after:[u8;3], // Bit 0 sampled, 1 still at first point, 2 following victim
    dealt:[u32;6], own:[u32;6], taken:[u32;2], // Whole turn loss of rival and self
    active:bool,
}
impl Shot{
    fn value(&self)->serde_json::Value{
        json!([self.who,self.slot,self.tick,self.turn,self.gap,self.ready,self.wet,self.fog,self.own_fog,
               self.before,self.elapsed,self.stream,self.first.map(|f|f.0),self.inside,self.fixed,self.self_inside,
               self.after,self.dealt,self.own,self.taken])
    }
}

fn play(t:&Arc<Tables>, init:&MatchInit, ids:[usize;2], map:&str, mode:&str){
    let labels=ids;
    let ids=ids.map(|v|if v==5{1}else{v});
    let live=matches!(mode,"live"|"stock");
    let noisy=matches!(mode,"turns"|"live"|"probe");
    let mut checked=[[0u8;7];2];
    let info=MatchInfo::from_init(init);
    let mut sim=Sim::new(t.clone(),init).unwrap();
    let mut bots=[SeatId(0),SeatId(1)].map(|i| LiveBot::new(BotKind::Tactical,i));
    let mut ctrl=[SeatId(0),SeatId(1)].map(Controller::new);
    let error=shake::Shake::parse("3,3").unwrap();
    let mut shots=Vec::<Shot>::new();
    let mut last=[None::<usize>;2];
    let mut last_cloud=[[None::<usize>;6];2];
    let mut pending=Vec::<usize>::new();
    let mut count=[0u64;2];
    let mut steps=[0u32;2];
    let mut available=[[0u32;7];2];
    let mut dry=[0u32;2];
    let mut wet=[0u32;2];
    let mut fog=[0u32;2];
    let mut bolt_ready=[0u32;2];
    let mut turn_slot=None::<(u32,usize)>;
    let mut dec=None;
    let mut ev=vec![];
    let mut streams=vec![];
    let mut marks=vec![];
    let mut fallen=vec![];
    let mut ko=false;
    let mut rejections=0;
    let mut all=[0u32;2];
    let mut by_type=[[[0u32;6];3];2];

    let mut unavailable=[0u32;2];
    let mut neither_alive=[0u32;2];
    let mut paid=[0u32;2];
    let first=sim.turn().active_seat.map(|s|s.0);
    let winner=loop{
        if let Needs::Finished(end)=sim.needs(){
            break match end { sim::Outcome::Win(team)=>Some(team.0),_=>None };
        }
        let tick=sim.tick_count();
        assert!(tick<400000);
        let turn=sim.turn().turn;
        let actors=sim.artificers();
        let mut actions=[TickInput::default();2];
        let mut decision=[false;2];
        if live {
            for i in 0..2{
                actions[i]=bots[i].input(&sim,&info);
                decision[i]=actors[i].alive && actors[i].hp>0 && actors[1-i].hp>0 && actors[1-i].alive && sim.live_cooldowns(actors[i].id).is_some_and(|z|z.2==0);
            }
        }else if let Needs::Input(s)=sim.needs(){
            let i=usize::from(s.0);
            if dec!=Some(turn){decision[i]=true;dec=Some(turn);}
            if ctrl[i].wants_plan(&sim){ctrl[i].set_plan(&sim,&Bot::new(BotKind::Tactical,s).plan(&sim,&info));}
            actions[i]=ctrl[i].input(&sim,&info);
        }
        let mut before=[None;2];
        for i in 0..2{
            let a=&actors[i];let b=&actors[1-i];
            let casting=matches!(actions[i].act, Some(Act::Cast{..}|Act::CastStroke{..}));
            if live && !(a.alive && a.hp>0 && b.alive && b.hp>0) {neither_alive[i]+=1;}
            if live && a.alive && a.hp>0 && b.alive && b.hp>0 && !decision[i]{unavailable[i]+=1;}
            if decision[i]||casting {
                let ready=mask(a,&sim,live);
                let damp=b.stains[sim::tables::StatusKind::Wet as usize]>=30;
                let mist=sim.trace_mist(b.pos);
                let mine=sim.trace_mist(a.pos);
                if decision[i]{
                    steps[i]+=1;

                    if damp {wet[i]+=1;}
                    if mist && !mine {
                        fog[i]+=1;
                        if (0..7).any(|j|ready&(1<<j)!=0 && bolt(ids[i],j)){bolt_ready[i]+=1;}
                    }
                    for j in 0..7{if ready&(1<<j)!=0{available[i][j]+=1;}}
                    if ready & ![2,1,1,1,0][ids[i]]==0 {dry[i]+=1;}
                }
                if casting {
                    if mode=="probe" && matches!(ids[i],1|4) && let Some(Act::Cast{slot:actual,..})=actions[i].act {
                        for slot in 0..7u8 {
                            if cloud(ids[i],slot).is_none()||ready&(1<<slot)==0 {continue;}
                            let seen=&mut checked[i][usize::from(slot)];
                            let flag=if actual==slot {1} else if dist(a.pos,b.pos)<=155 {2} else {4};
                            if *seen&flag!=0 {continue;}
                            *seen|=flag;
                            probe(&sim,ids[i],i,slot,actions[i],init.seed,map);
                        }
                    }
                    let in_gas=sim.trace_cloud(i as u8,b.pos);
                    before[i]=Some((ready,damp,mist,mine,in_gas));
                    if noisy {
                        let key=if live {2*count[i]+i as u64}else{u64::from(turn)};
                        actions[i]=error.apply(init.seed,key,actions[i]);
                    }
                }
            }
        }
        ev.clear();
        if live {sim.tick_multi(&actions,&mut ev);} else {
            let active=if let Needs::Input(s)=sim.needs(){Some(usize::from(s.0))}else{None};
            sim.tick(active.map_or_else(TickInput::default,|i|actions[i]),&mut ev);
            if let Some(i)=active{ctrl[i].observe(&ev);}
        }
        for event in &ev {
            if let SimEvent::Cast{artificer,slot,..}=*event {
                let i=usize::from(artificer.0);
                let (ready,damp,mist,mine,in_gas)=before[i].unwrap();
                let kind=cloud(ids[i],slot);
                let n=shots.len();
                shots.push(Shot{who:i,slot,tick,turn,gap:dist(actors[i].pos,actors[1-i].pos),ready,wet:damp,
                    fog:mist,own_fog:mine,before:kind.is_some_and(|k|in_gas&(1<<k as u8)!=0),active:true,..Default::default()});
                last[i]=Some(n);
                if let Some(k)=kind{
                    if let Some(old)=last_cloud[i][k as usize]{shots[old].active=false;}
                    last_cloud[i][k as usize]=Some(n);
                    pending.push(n);
                }
                if !live{turn_slot=Some((turn,n));}
                count[i]+=1;
            }
        }
        sim.trace_streams(&mut streams);
        for &(seat,slot,origin) in &streams{
            let i=usize::from(seat);
            if let Some(n)=shots.iter_mut().rev().find(|q|q.who==i&&q.slot==slot){
                n.stream.get_or_insert(dist(origin,actors[1-i].pos));
            }
        }
        let discharge=sim.recent_discharges().any(|d|d.tick==tick+1);
        if discharge {marks.push(tick);}
        for e in &ev {
            match *e {
                SimEvent::Damage{artificer,by,amount,kind,cause,ticked,..}=>{
                    let a=usize::from(artificer.0);
                    let hp=u32::from(amount);
                    all[a]+=hp;
                    let source=match by {None=>0,Some(id) if id.0==artificer.0=>1,_=>2};
                    by_type[a][source][kind as usize]+=hp;
                    if let Some((tr,n))=turn_slot && tr==turn {
                        let q=&mut shots[n];
                        q.taken[usize::from(a==q.who)]+=hp;
                    }
                    if let Some(s)=by{
                        let i=usize::from(s.0);
                        let cat=match cause {
                            DamageCause::Status{..}=>0,
                            DamageCause::Arc if ticked && discharge=>1,
                            DamageCause::Arc if ticked=>2,
                            DamageCause::Arc=>3,
                            DamageCause::Hit=>4,
                            _=>5,
                        };
                        let idx=if cat==0 || cat==2 {last_cloud[i][kind as usize].or(last[i])} else {last[i]};
                        if let Some(n)=idx{
                            let q=&mut shots[n];
                            if a==i{q.own[cat]+=hp;}else{q.dealt[cat]+=hp;}
                        }
                        if cat==1 && i!=a {paid[i]+=hp;}
                    }
                }
                SimEvent::Knockout{artificer,..}|SimEvent::RingOut{artificer,..}=>{
                    ko|=!live && turn==0;
                    fallen.push((tick,artificer.0));
                    for &n in &pending{shots[n].active=false;}
                }
                SimEvent::InputRejected{..}=>rejections+=1,
                _=>{}
            }
        }
        if !pending.is_empty() && (live||!sim.world_stands()){
            let now=sim.artificers();
            pending.retain(|&n|{
                let q=&mut shots[n];
                if !q.active || q.elapsed>=300 {return false;}
                let i=q.who;
                let target=now[1-i].pos;
                let flag=1<<(cloud(ids[i],q.slot).unwrap() as u8);
                let inside=sim.trace_cloud(i as u8,target)&flag!=0;
                if inside {
                    q.inside+=1;
                    q.first.get_or_insert((q.elapsed,target));
                }
                if sim.trace_cloud(i as u8,now[i].pos)&flag!=0{q.self_inside+=1;}
                if let Some((start,at))=q.first{
                    let fixed=sim.trace_cloud(i as u8,at)&flag!=0;
                    q.fixed+=u32::from(fixed);
                    for (j,later) in [30,60,120].into_iter().enumerate(){
                        if q.elapsed==start+later{q.after[j]=1+2*u8::from(fixed)+4*u8::from(inside);}
                    }
                }
                q.elapsed+=1;
                true
            });
        }
    };
    let rows=shots.iter().map(Shot::value).collect::<Vec<_>>();
    println!("{}",json!({"books":labels,"map":map,"seed":init.seed,"mode":mode,"ticks":sim.tick_count(),
        "causes":by_type,"cooling":unavailable,"down":neither_alive,"ko":ko,"winner":winner,"first":first,"steps":steps,"ready":available,"dry":dry,"wet":wet,"fog":fog,
        "available_bolt":bolt_ready,"discharge":marks,"paid":paid,"damage":all,"falls":fallen,"reject":rejections,"shots":rows}));
}
// Only existing starter slots are tried. No trial input reaches the actual match.
fn trial(sim:&Sim,seat:usize,act:TickInput)->[i32;4]{
    let mut s=sim.clone();
    let from=s.artificers();
    let turn=s.turn().turn;
    let mut ev=vec![];
    let mut cloud=0;
    let mut accepted=false;
    for frame in 0..300 {
        if s.turn().turn!=turn || matches!(s.needs(),Needs::Finished(_)){break;}
        ev.clear();
        s.tick(if frame==0{act}else{TickInput::default()},&mut ev);
        for e in &ev {
            match *e {
                SimEvent::Cast{..}=>accepted=true,
                SimEvent::Damage{artificer,by:Some(owner),amount,cause,ticked:true,..}
                  if usize::from(owner.0)==seat && owner.0!=artificer.0
                  && matches!(cause,DamageCause::Status{..}|DamageCause::Arc)=>cloud+=i32::from(amount),
                _=>{}
            }
        }
    }
    let to=s.artificers();
    let lost=|i:usize|i32::from(from[i].hp)-i32::from(to[i].hp);
    [lost(1-seat),lost(seat),cloud,i32::from(accepted)]
}

fn probe(sim:&Sim,book:usize,seat:usize,slot:u8,chosen:TickInput,seed:u64,arena:&str){
    let Act::Cast{slot:actual,..}=chosen.act.unwrap() else{return;};
    let actors=sim.artificers();
    let (me,foe)=(actors[seat],actors[1-seat]);
    let turn=sim.turn().turn;
    let error=shake::Shake::parse("3,3").unwrap();
    let human=|act|error.apply(seed,turn.into(),act);
    let Some(preview)=sim.lead_previewer(me.id,slot,300) else {return;};
    let mut candidates=vec![];
    let mut pv=sim::ShotPreview::default();
    for a in (0..3600).step_by(40){
        let aim=agent::angle_from_decideg(a);
        for power in [100,80,65,50,35] {
            preview(aim,power,&mut pv);
            if let Some(at)=pv.impact.map(|p|p.at).or_else(||pv.path.last().copied()){
                candidates.push((dist(at,foe.pos),a,power));
            }
            if pv.instant{break;}
        }
    }
    candidates.sort_unstable();
    let mut choices:Vec<(i32,u8)>=vec![];
    let mut tests=vec![];
    for (_,a,power) in candidates{
        if choices.iter().any(|(z,p)|*p==power&&(a-z).abs()<80){continue;}
        choices.push((a,power));
        let act=TickInput{act:Some(Act::Cast{slot,power}),aim:agent::angle_from_decideg(a),..chosen};
        tests.push(trial(sim,seat,human(act)));
        if tests.len()>=4 {break;}
    }
    let out=json!({"aimtest":true,"arena":arena,"seed":seed,"book":book,"slot":slot,"seat":seat,"turn":turn,
        "gap":dist(me.pos,foe.pos),"actual":actual,"held":trial(sim,seat,human(chosen)),
        "exact":trial(sim,seat,chosen),"tests":tests});
    println!("{out}");
}

fn main(){
    let args:Vec<_>=std::env::args().collect();
    let part:usize=args[1].parse().unwrap();
    let parts:usize=args[2].parse().unwrap();
    let mode=&args[3];
    let seed:u64=args[4].parse().unwrap();
    let repeats:usize=args[5].parse().unwrap();
    let (t,_)=harness::play::content().unwrap();
    let mut books=content::starter::books(&t).unwrap();
    // Compare both waits against precisely the same four rivals.
    let (mut other,names)=books[1].clone();
    let is_slow=other.spells[0].0.len()>2;
    let alt=if is_slow {["brush:Ice range_up","ball element:Electricity bounce power_up cooldown_up cooldown_up"]} else {["brush:Ice range_up size_up size_up","ball element:Electricity bounce power_up cooldown_up"]};
    for (j,text) in [0usize,2].into_iter().zip(alt){*other.slot_mut(j as u8).unwrap().0=content::starter::recipe(&t,j,text).unwrap();}
    books.push((other,names));
    println!("primary_slow {is_slow} hash {:016x} sim {:016x}",t.content_hash,sim::sim_id(t.content_hash));
    let levels=content::builtin::levels().unwrap();
    assert_eq!(levels.len(),15);
    if part==0{
        for (i,(b,names)) in books.iter().enumerate(){
            assert_eq!(sim::book_points(&t,b),100);
            sim::validate_spellbook(&t,b).unwrap();
            for (slot,name) in names.iter().enumerate(){
                let rail=&b.slot(slot as u8).unwrap().0.0;
                // Eight stamp rows encode pixels and are always inactive.
                assert!(rail.iter().zip(sim::rune_activity(&t,rail)).all(|(r,on)|on || t.modules[r.module as usize].id=="stamp_row"),"{i} {slot} {name}");
                println!("cost {i} {slot} {name:?} {} {} {} {}",sim::spell_points(&t,rail),sim::spell_weight(&t,rail),sim::spell_cooldown_turns(&t,rail),sim::spell_cooldown_ticks(&t,rail));
            }
        }
    }
    let split:usize=args.get(6).map_or(1,|n|n.parse().unwrap());
    let mut k=0;
    for n in 0..repeats*15 {
        let (map,level)=&levels[n%15];
        for a in 0..5 {
            for b in a+1..6 {
                if a==1 && b==5{continue;}
                if mode=="probe" && !matches!(a,1|4) && !matches!(b,1|4) {continue;}
                let code=k/14+7*(k%14);
                if code%split==0 && (code/split+k%14)%parts==part{
                    let mut init=MatchInit::duel(seed+n as u64,&t);
                    init.config.gravity=level.meta.gravity().unwrap();
                    init.config.wind=level.meta.wind();
                    init.level=level.to_sim();
                    if matches!(mode.as_str(),"live"|"stock"){init.config.mode=MatchMode::Live;}
                    for ids in [[a,b],[b,a]] {
                        for i in 0..2 {init.seats[i].spellbook=books[ids[i]].0.clone();}
                        play(&t,&init,ids,map,mode);
                    }
                }
                k+=1;
            }
        }
    }
}
