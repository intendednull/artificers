//! Find a pool that the actual dart can charge from either starting place.
use sim::{Act,CellFlags,MatId,MatchInit,Sim,TickInput,Needs};
fn main(){
 let args:Vec<String>=std::env::args().collect();
 let part=args[1].parse::<usize>().unwrap();
 let parts=args[2].parse::<usize>().unwrap();
 let (t,_)=harness::play::content().unwrap();
 let book=content::starter::books(&t).unwrap()[4].0.clone();
 let water=MatId(t.materials.iter().position(|m|m.name=="Water").unwrap()as u8);
 for (i,(name,level)) in content::builtin::levels().unwrap().into_iter().enumerate(){
  if i%parts!=part{continue;}
  let n=level.cells.iter().filter(|m|**m==water).count();
  if n==0 {println!("{name} dry");continue;}
  for seed in [7,42,500,501]{
   let mut init=MatchInit::duel(seed,&t);
   init.level=level.to_sim();
   init.config.gravity=level.meta.gravity().unwrap();
   init.config.wind=level.meta.wind();
   for seat in &mut init.seats {seat.spellbook=book.clone();}
   let mut base=Sim::new(t.clone(),&init).unwrap();
   while !matches!(base.needs(),Needs::Input(_)){base.tick(TickInput::default(),&mut vec![]);}
   let mut found=None;
   let a=base.turn().active_artificer.unwrap();
   let mut preview=sim::ShotPreview::default();
   let w=usize::from(level.w);
   let mut count=0;
   'scan:for power in [100,85,70,55,40,25]{
    for angle in (0..3600).step_by(20) {
     let aim=agent::angle_from_decideg(angle);
     if base.preview_shot(a,3,aim,power,180,&mut preview).is_err() {continue;}
     if !preview.path.iter().any(|p|p.x>=0 && p.y>=0 && (p.x as usize)<w && base.cells().get((p.y as usize)*w+p.x as usize).is_some_and(|c|c.mat==water)){continue;}
     count+=1;
     if count>20{break 'scan;}
     let mut s=base.clone();
     let mut events=vec![];
     for tick in 0..180 {
       s.tick(TickInput{aim,act:(tick==0).then_some(Act::Cast{slot:3,power}),..TickInput::default()},&mut events);
       if tick%5==4 && s.cells().iter().any(|c|c.mat==water && c.flags.contains(CellFlags::CHARGED)){
          found=Some((power,angle));break 'scan;
       }
     }
    }
   }
   println!("{name} {seed} {} {found:?}",a.0);
  }
 }
}
