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
    Held,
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
            self.state.rig=Some(Rig{level:key,parts:vec![Part::Held;set.pieces.len()]});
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
                counts[match p {Part::Held=>0,Part::Falling(_)=>1,Part::Spent=>2}]+=1;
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
            if *part==Part::Held && !p.supports.iter().any(|a|a.holds(self,m)) {
                let mut rows=vec![0;usize::from(m.h)];
                for (k,&mat) in m.cells.iter().enumerate() {
                    let (x,y)=m.position(k);
                    if mat!=MatId::AIR && self.state.cells[self.idx(x,y)].mat==mat {
                        rows[usize::from(y-m.y)] |= 1 << (x-m.x);
                    }
                }
                if rows.iter().all(|&r|r==0) {*part=Part::Spent;continue;}
                for support in &p.supports {
                    let (i,_) = support.joints[0];
                    let (x,y)=support.strip.position(usize::from(i));
                    out.push(SimEvent::SupportLost {at:Px{x:x.into(),y:y.into()}, mat:support.strip.cells[usize::from(i)]});
                }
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
            let damage=(mass*u32::from(f.speed)).div_ceil(8*256).min(120) as u16;
            for (a,touch) in self.state.artificers.iter_mut().zip(hit) {
                if touch {
                    status::hurt(&self.tables,a,damage,DamageKind::Impact,DamageCause::Slam,None,out);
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
