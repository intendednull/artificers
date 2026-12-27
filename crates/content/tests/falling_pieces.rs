//! Actual authored maps through the same resolver and snapshot path as the game.
use sim::{Act, MatId, MatchConfig, MatchInit, MatchMode, SandboxOp, Sim, SimEvent, Tables, TeamId, TickInput, buttons};
use std::sync::{Arc,OnceLock};

fn tables()-> Arc<Tables>{
    static T:OnceLock<Arc<Tables>>=OnceLock::new();
    T.get_or_init(||Arc::new(content::compile(&content::load(&content::builtin::files()).unwrap()).unwrap())).clone()
}
fn level(id:&str)->content::LevelData {
    content::builtin::levels().unwrap().into_iter().find(|(name,_)| *name==id).unwrap().1
}
fn init(data:&content::LevelData)->MatchInit{
    let t=tables();
    let seats=[0,1].map(|i|content::LocalSeat {team:TeamId(i),spellbook:t.default_spellbook.clone(),skin:None});
    let (start,blobs)=content::local_start(4,MatchConfig::duel(),data,&seats).unwrap();
    content::resolve(&start,&blobs,&t).unwrap()
}
fn world(id:&str)->Sim{
    let mut init=init(&level(id));
    init.config.mode=MatchMode::Sandbox;
    init.seats.truncate(1);
    Sim::new(tables(),&init).unwrap()
}
fn tick(s:&mut Sim) ->Vec<SimEvent>{
    let mut events=Vec::new();
    s.tick(TickInput::default(),&mut events);
    events
}
fn cut(s:&mut Sim,x:u16,y:u16,w:u16,h:u16){
    for j in y..y+h {for i in x..x+w {s.paint_cell(i,j,MatId::AIR);}}
}
const GALLOWS:&str="gallows_bridges";
const SHELF:&str="drowned_apothecary";
const FIRE:&str="frozen_reliquary";

#[test]
fn only_the_exact_shipped_level_selects_the_pieces(){
    for (id,mut map) in content::builtin::levels().unwrap(){
        let count=match id {GALLOWS=>7,SHELF|FIRE=>2,_=>0};
        let setup=init(&map);
        let mut s=Sim::new(tables(),&setup).unwrap();
        assert_eq!(s.piece_counts(),[count,0,0],"{id}");
        if count==0 {continue;}
        for _ in 0..100 {tick(&mut s);}
        assert_eq!(s.piece_counts(),[count,0,0],"spontaneous fall on {id}");
        assert_eq!(s.piece_set(),Some(map.blob_hash().unwrap()));
        // Change a single unrelated sky cell, keeping the title and all the props.
        let i=map.cells.iter().position(|&m|m==MatId::AIR).unwrap();
        map.cells[i]=MatId(2);
        assert!(init(&map).level.piece_set.is_none());
    }
}

#[test]
fn two_chain_brazier_waits_for_both_cuts(){
    let mut s=world(FIRE);
    cut(&mut s,68,88,2,1);
    for _ in 0..15 {tick(&mut s);}
    assert_eq!(s.piece_counts(),[2,0,0]);
    cut(&mut s,92,86,2,1);
    tick(&mut s);
    assert_eq!(s.piece_counts(),[1,1,0]);
    for _ in 0..66 {tick(&mut s);}
    assert_eq!(s.piece_counts(),[1,0,1]);
}

#[test]
fn two_shelves_drop_together_and_a_late_join_sees_the_same_fall(){
    let map=level(SHELF);
    let hash=map.blob_hash().unwrap();
    let mut setup=init(&map);
    setup.config.mode=MatchMode::Sandbox;
    let mut s=Sim::new_open_sandbox(tables(),&setup).unwrap();
    for x in [209,301] {cut(&mut s,x,26,2,1);}
    for _ in 0..12 {tick(&mut s);}
    assert_eq!(s.piece_counts(),[0,2,0]);
    let bytes=content::snapshot::encode_open(&s,hash).unwrap();
    assert!(bytes.len()<=1<<20);
    let mut copy=content::snapshot::restore_open(tables(),&bytes,hash,s.size()).unwrap();
    for _ in 0..130 {
        assert_eq!(tick(&mut s),tick(&mut copy));
        assert_eq!(s.state_hash(),copy.state_hash());
    }
    assert_eq!(s.piece_counts(),[0,0,2]);
}

#[test]
fn a_cut_during_the_fall_never_recreates_a_plank(){
    let mut s=world(GALLOWS);
    let wood=|s:&Sim|s.cells().iter().filter(|c|c.mat==MatId(4)).count();
    cut(&mut s,177,126,1,12);
    for _ in 0..6 {tick(&mut s);}
    assert_eq!(s.piece_counts(),[7,0,0]);
    cut(&mut s,230,118,1,10);
    for _ in 0..12 {tick(&mut s);}
    assert_eq!(s.piece_counts(),[6,1,0]);
    let before=wood(&s);
    cut(&mut s,196,130,3,16);
    let left=wood(&s);
    assert!(left<before);
    for _ in 0..12 {tick(&mut s);assert_eq!(wood(&s),left);}
}

#[test]
fn rider_can_jump_clear_of_the_falling_span(){
    let mut setup=init(&level(GALLOWS));
    setup.config.mode=MatchMode::Sandbox;
    setup.seats.truncate(1);
    setup.level.spawns[0]=(200,130);
    let mut s=Sim::new(tables(),&setup).unwrap();
    for _ in 0..8 {tick(&mut s);}
    let y=s.artificers()[0].pos.y;
    cut(&mut s,177,126,1,12);
    cut(&mut s,230,118,1,10);
    for _ in 0..24 {tick(&mut s);}
    let a=s.artificers()[0];
    assert!(a.pos.y>=y+16 && a.grounded,"{a:?}");
    s.tick(TickInput{buttons:buttons::HOVER,..Default::default()},&mut Vec::new());
    assert!(s.artificers()[0].vy<0);
    assert!(!s.artificers()[0].grounded);
}

#[test]
fn a_crowd_takes_one_direct_impact_each(){
    let mut s=world(GALLOWS);
    for x in [250,261] {
        s.tick(TickInput{act:Some(Act::Sandbox(SandboxOp::SpawnDummy{x,y:117})),..Default::default()},&mut vec![]);
    }
    cut(&mut s,238,95,2,1);
    let mut hits=vec![];
    for _ in 0..50 {
        for e in tick(&mut s) {
            if let SimEvent::Damage{artificer,kind:sim::DamageKind::Impact,cause:sim::DamageCause::Crush,ticked:false,by:None,..}=e {hits.push(artificer.0);}
        }
    }
    assert_eq!(hits,[1,2]);
}

#[test]
fn a_heavy_brazier_is_not_capped_at_one_health_bar(){
    let mut s=world(FIRE);
    for x in 70..94 {s.paint_cell(x,173,MatId(2));}
    s.tick(TickInput{act:Some(Act::Sandbox(SandboxOp::SpawnDummy{x:82,y:172})),..Default::default()},&mut vec![]);
    cut(&mut s,68,88,2,1);
    cut(&mut s,92,86,2,1);
    for _ in 0..60 {
        for e in tick(&mut s) {
            if let SimEvent::Damage{cause:sim::DamageCause::Crush,amount,..}=e {
                assert!(amount>120,"{amount}");
                return;
            }
        }
    }
    panic!("the brazier missed the staged target");
}
