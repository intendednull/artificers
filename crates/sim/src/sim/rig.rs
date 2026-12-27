//! Small authored pieces. A moving bit marks a cell in the real grid.
//! There is no second inventory to pour back into the level on landing.
use super::{Sim, status};
use crate::pieces::{MAX_PIECES, MAX_SUPPORT_CELLS, Mask, Piece, Support};
use crate::{ARTIFICER_H, ARTIFICER_W, BlobHash, DamageCause, DamageKind, InitError, Level, MatId, Phase, Px, SimEvent, Tables};
use serde::{Deserialize, Serialize};

const ACCEL: u16 = 16;
const TERMINAL: u16 = 3 * 256;
const SHORT_DROP: u16 = 10;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Rig {
    level: BlobHash,
    parts: Vec<Part>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
enum Part {
    /// Index of a surviving support, for the cue when the last one goes.
    Held(u8),
    Falling(Fall),
    Spent,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Fall {
    drop: u16,
    speed: u16,
    fraction: u8,
    rows: Vec<u64>,
}

impl Rig {
    pub(super) fn valid(&self, t: &Tables, size: (u16,u16)) -> bool {
        let Some(set) = t.piece_sets.iter().find(|s| s.level == self.level) else {return false};
        if set.size != size || self.parts.len()!=set.pieces.len() || self.parts.len()>MAX_PIECES {return false;}
        self.parts.iter().zip(&set.pieces).all(|(part,p)| {
            if let Part::Held(i)=part {return usize::from(*i)<p.supports.len();}
            let Part::Falling(f)=part else { return true };
            let m=&p.body;
            f.speed<=TERMINAL && f.speed>0 && f.speed.is_multiple_of(ACCEL)
                && f.drop<=size.1-m.y-m.h && f.rows.len()==usize::from(m.h)
                && f.rows.iter().enumerate().all(|(j,&row)| {
                    let allowed = m.cells[j*usize::from(m.w)..][..usize::from(m.w)].iter().enumerate()
                        .fold(0_u64, |bits,(i,&mat)| bits | (u64::from(mat!=MatId::AIR)<<i));
                    row & !allowed == 0
                })
        })
    }
}

impl Support {
    fn holds(&self, sim: &Sim, body: &Mask) -> bool {
        let m=&self.strip;
        let intact=|mask:&Mask, i: usize| {
            let (x,y) = mask.position(i);
            let mat = mask.cells[i];
            mat != MatId::AIR && sim.state.cells[sim.idx(x,y)].mat == mat
        };
        let touches = |(i,j): &(u16,u16)| intact(body,usize::from(*j)) && intact(m,usize::from(*i));
        if !self.joints.iter().any(touches) {return false;}
        // A complete strip was proved connected at load time.
        if m.cells.iter().enumerate().all(|(i,&v)|v==MatId::AIR || intact(m,i)) {return true;}
        // Walk the surviving four-connected strip, once per cell. In
        // particular two diagonal splinters don't hold a bridge.
        let mut seen=[false;MAX_SUPPORT_CELLS];
        let mut stack=[0_u16;MAX_SUPPORT_CELLS];
        let mut n=0;
        for &(i,j) in &self.joints {
            if !seen[usize::from(i)] && touches(&(i,j)) {
                stack[n]=i;
                n+=1;
                seen[usize::from(i)]=true;
            }
        }
        while n>0 {
            n-=1;
            let i=usize::from(stack[n]);
            if m.on_edge(i,self.anchor) {return true;}
            for (x,y) in m.neighbours(i) {
                if let Some(j)=m.at(x,y) && !seen[j] && intact(m,j) {
                    seen[j]=true;
                    stack[n]=j as u16;
                    n+=1;
                }
            }
        }
        false
    }
}

impl Sim {
    pub(super) fn install_pieces(&mut self, level:&Level)->Result<(),InitError> {
        if let Some(key)=level.piece_set {
            let set=self.tables.piece_sets.iter().find(|s|s.level==key).ok_or(InitError::BadPieces)?;
            if set.size!=self.size() || set.pieces.len()>MAX_PIECES {return Err(InitError::BadPieces);}
            self.state.rig=Some(Rig{level:key,parts:vec![Part::Held(0);set.pieces.len()]});
        }
        Ok(())
    }

    /// The snapshot receiver checks this against its verified level blob.
    pub fn piece_set(&self)->Option<BlobHash> {
        self.state.rig.as_ref().map(|r|r.level)
    }

    /// Held, in flight and spent pieces, for headless checks.
    pub fn piece_counts(&self)->[u8;3] {
        let mut counts=[0;3];
        if let Some(rig)=&self.state.rig {
            for p in &rig.parts {
                counts[match p {Part::Held(_)=>0,Part::Falling(_)=>1,Part::Spent=>2}]+=1;
            }
        }
        counts
    }

    /// Horizontal span and leading row of each falling structure, for footwork.
    pub fn falling_pieces(&self) -> impl Iterator<Item=(u16,u16,u16)> + '_ {
        self.state.rig.iter().flat_map(|rig| {
            self.tables.piece_sets.iter().filter(move |s|s.level==rig.level)
            .flat_map(move |s| s.pieces.iter().zip(&rig.parts))
        }).filter_map(|(piece,part)| {
            let Part::Falling(f)=part else {return None};
            let m=&piece.body;
            Some((m.x,m.x+m.w-1,m.y+f.drop+m.h-1))
        })
    }

    // Settlement runs after effects even while someone aims. Each substep
    // sweeps one pixel. Pieces lower down move first, then declaration order.
    pub(super) fn step_pieces(&mut self,out:&mut Vec<SimEvent>) {
        let Some(mut rig)=self.state.rig.take() else {return};
        let tables=self.tables.clone();
        let Some(set)=tables.piece_sets.iter().find(|s|s.level==rig.level) else {return};
        let mut order=[(std::cmp::Reverse(0u16),0usize);MAX_PIECES];
        let mut count=0;
        for (i,(p,part)) in set.pieces.iter().zip(&mut rig.parts).enumerate() {
            let m=&p.body;
            if let Part::Held(previous)=*part {
                if let Some(i)=p.supports.iter().position(|a|a.holds(self,m)) {
                    *part=Part::Held(i as u8);
                    continue;
                }
                let mut rows=vec![0;usize::from(m.h)];
                for (k,&mat) in m.cells.iter().enumerate() {
                    let (x,y)=m.position(k);
                    if mat!=MatId::AIR && self.state.cells[self.idx(x,y)].mat==mat {
                        rows[usize::from(y-m.y)] |= 1 << (x-m.x);
                    }
                }
                if rows.iter().all(|&r|r==0) {*part=Part::Spent;continue;}
                let support=&p.supports[usize::from(previous)];
                let (i,_) = support.joints[0];
                let (x,y)=support.strip.position(usize::from(i));
                out.push(SimEvent::SupportLost {at:Px{x:x.into(),y:y.into()}, mat:support.strip.cells[usize::from(i)]});
                *part=Part::Falling(Fall{drop:0,speed:0,fraction:0,rows});
            }
            if let Part::Falling(f)=part {
                order[count]=(std::cmp::Reverse(m.y+f.drop+m.h),i);
                count+=1;
            }
        }
        order[..count].sort_unstable();
        for &(_,i) in &order[..count] {
            let Part::Falling(f)=&mut rig.parts[i] else {continue};
            f.speed=f.speed.saturating_add(ACCEL).min(TERMINAL);
            let travel=f.speed+u16::from(f.fraction);
            f.fraction=travel as u8;
            for _ in 0..travel/256 {
                if !self.lower_piece(&set.pieces[i],f,out) {
                    rig.parts[i]=Part::Spent;
                    break;
                }
                f.drop+=1;
            }
        }
        self.state.rig=Some(rig);
    }

    fn lower_piece(&mut self,p:&Piece,f:&mut Fall,out:&mut Vec<SimEvent>)->bool {
        let m=&p.body;
        let top=m.y+f.drop;
        let floor=self.state.h-self.state.turn.tide;
        let mut blocked=top+m.h>=floor;
        let mut mass=0u32;
        let mut hit=[false; super::turn::SANDBOX_MAX_ARTIFICERS];
        let mut riding=[false; super::turn::SANDBOX_MAX_ARTIFICERS];
        // A shot, the tide, combustion or a leak can remove cells. Never
        // restore a missing bit, even if the same material later flows in.
        for (k,&expected) in m.cells.iter().enumerate().rev() {
            let (x,y)=m.position(k);
            let row=usize::from(y-m.y);
            let y=y+f.drop;
            let bit=1u64<<(x-m.x);
            if f.rows[row]&bit==0 {continue;}
            let mat=self.state.cells[self.idx(x,y)].mat;
            if mat!=expected {
                f.rows[row]&=!bit;
                continue;
            }
            let Some(props)=self.tables.mat(mat) else {continue};
            mass+=if props.name=="Crystal" {2} else {1};
            if props.phase==Phase::Solid && (row==0 || f.rows[row-1]&bit==0) {
                for (a,rider) in self.state.artificers.iter().zip(&mut riding) {
                    let (px,py)=a.px();
                    *rider |= a.standing() && a.grounded && a.vy==0
                        && i32::from(y)==py+i32::from(ARTIFICER_H)
                        && (px..px+i32::from(ARTIFICER_W)).contains(&i32::from(x));
                }
            }
            if f.rows.get(row+1).is_some_and(|r|r&bit!=0) {continue;}
            if y+1<self.state.h {
                let below=self.state.cells[self.idx(x,y+1)].mat;
                blocked |= self.tables.mat(below).is_some_and(|v|matches!(v.phase,Phase::Solid|Phase::Powder));
            }
            if props.phase==Phase::Solid {
                for (a,touch) in self.state.artificers.iter().zip(&mut hit) {
                    *touch |= a.standing() && a.contains(i32::from(x),i32::from(y+1));
                }
            }
        }
        if mass==0 {return false;}
        let crush=hit.contains(&true);
        if crush {
            // 4096 cells at two units each and 3 px/tick give at most 3072.
            let damage=(mass*u32::from(f.speed)).div_ceil(8*256) as u16;
            for (a,touch) in self.state.artificers.iter_mut().zip(hit) {
                if touch {
                    status::hurt(&self.tables,a,damage,DamageKind::Impact,DamageCause::Crush,None,out);
                }
            }
        }
        let land=blocked||crush;
        let break_up=crush||p.fragile||f.drop>SHORT_DROP||top+m.h>=floor;
        for (k,&mat) in m.cells.iter().enumerate().rev() {
            let (x,y)=m.position(k);
            if f.rows[usize::from(y-m.y)]&(1u64<<(x-m.x))==0 {continue;}
            let y=y+f.drop;
            if !land {
                // Use the CA's swap so liquid sensors travel with their cells.
                self.swap(x,y,x,y+1);
            } else if break_up && let Some(rubble)=self.tables.mat(mat).and_then(|v|v.rubble) {
                self.paint_cell(x,y,rubble);
            }
        }
        if land {return false;}
        for (i,rider) in riding.into_iter().enumerate() {
            if !rider {continue;}
            let (px,py)=self.state.artificers[i].px();
            if self.support_mat(px,py).is_none() && self.free(px,py+1) {
                let a=&mut self.state.artificers[i];
                a.y+=256;
                a.fall_top=py+1;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ArtificerId, MatchInit, MatchMode, TickInput, pieces::{Edge,Set}};
    use std::sync::Arc;
    const WOOD:MatId=MatId(4);
    const KEY:BlobHash=BlobHash(1);

    // An eight-cell plank with a thin string, clear of other terrain.
    fn stage()->Sim{
        let mut t=Tables::phase1_stub();
        t.materials[4].rubble=Some(MatId(8));
        let mut init=MatchInit::duel(4,&t);
        init.config.mode=MatchMode::Live;
        init.level.cells[64*512+240..64*512+248].fill(WOOD);
        init.level.cells[63*512+243]=WOOD;
        let body=Mask{x:240,y:64,w:8,h:1,cells:vec![WOOD;8]};
        let support=Support{
            strip:Mask{x:243,y:63,w:1,h:1,cells:vec![WOOD]},
            anchor:Edge::Top,
            joints:vec![(0,3)],
        };
        t.piece_sets.push(Set{level:KEY,size:(512,288),pieces:vec![Piece{body,fragile:false,supports:vec![support]}]});
        init.level.piece_set=Some(KEY);
        let mut s=Sim::new(Arc::new(t),&init).unwrap();
        s.paint_cell(243,63,MatId::AIR);
        s
    }

    #[test]
    fn the_tide_breaks_a_piece_even_on_a_short_drop(){
        let mut s=stage();
        s.state.turn.tide=288-68;
        for _ in 0..20 {s.step_pieces(&mut vec![]);}
        assert_eq!(s.piece_counts(),[0,0,1]);
        assert!(s.cells()[67*512+240..67*512+248].iter().all(|c|c.mat==MatId(8)));
        assert_eq!(s.cells()[68*512+243].mat,MatId::AIR);
    }

    #[test]
    fn a_short_landing_blocks_a_previously_clear_respawn(){
        let mut s=stage();
        // Stage a platform nine pixels above its landing.
        // First sample the pick with only the supporting rock in place.
        let mut empty=s.clone();
        for x in 240..248 {empty.paint_cell(x,64,MatId::AIR);}
        for sim in [&mut empty,&mut s] {sim.paint_cell(243,74,MatId(2));}
        assert!(empty.respawn_ok(ArtificerId(0),244,71));
        for _ in 0..30 {s.step_pieces(&mut vec![]);}
        assert_eq!(s.piece_counts(),[0,0,1]);
        assert_eq!(s.cells()[73*512+243].mat,WOOD);
        assert!(!s.respawn_ok(ArtificerId(0),244,71));
        let (x,y)=s.respawn_snap(ArtificerId(0),244,71).unwrap();
        assert!(s.respawn_ok(ArtificerId(0),x,y));
    }

    #[test]
    fn falling_state_is_hashed_and_wrong_shapes_or_motion_are_refused(){
        let mut s=stage();
        s.tick(TickInput::default(), &mut vec![]);
        let mut copy=Sim::restore(s.tables.clone(),&s.snapshot()).unwrap();
        assert_eq!(copy.state_hash(),s.state_hash());
        copy.state.rig.as_mut().unwrap().parts[0]=Part::Spent;
        assert_ne!(copy.state_hash(),s.state_hash());
        let invalid:[fn(&mut Fall);4]=[
            |f|f.drop=u16::MAX,
            |f|f.speed=TERMINAL+1,
            |f|f.rows[0] |= 1<<10,
            |f|f.rows.clear(),
        ];
        for mutate in invalid {
            let mut other=s.clone();
            let Part::Falling(f)=&mut other.state.rig.as_mut().unwrap().parts[0] else {panic!()};
            mutate(f);
            assert!(Sim::restore(s.tables.clone(),&other.snapshot()).is_err());
        }
    }
}
