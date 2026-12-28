"""Pieces that fall with a rope one can cut: a lamp and the bell of the Foundry, an upper shelf of the Apothecary. Seen from a desktop and a phone; somebody stands below."""
from a46 import *
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); P=json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'pieces46.json')))
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None)),('line.dig.range_up.range_up.range_up.range_up.range_up.range_up.range_up','ball.lob.explosive.size_up.size_up'))
def bring(title,name,cells,slots,tries=8):
    x=next(q for m in P.values() for q in m if q['name']==name); X,Y,W,H=x['box']; tag=name.replace(' ','-'); people=[p for p in ALL if mine(p) and not mine(p).get('knocked_out')]
    if len(people)<2: return mara.problem(tag+': too few are standing')
    cutter=min((p for p in people if not p.touch),key=lambda p:math.dist(mine(p)['pos'],cells[0])); victim=min((p for p in people if p is not cutter),key=lambda p:abs(mine(p)['pos'][0]-(X+W/2))); ok=walk(victim,X+W/2,14,10); tell(victim.name,tag+': stands below',arrived=ok,place=(mine(victim) or {}).get('pos'),box=x['box'],cutter=cutter.name)
    for p in ALL: p.shot(tag+'-hangs')
    s0=json.dumps(heard(mara)); seen=None
    for n in range(tries):
        cell,slot=cells[n%len(cells)],slots[n%len(slots)]
        for _ in range(3):
            me=mine(cutter)
            if not me or me.get('knocked_out'): cutter.send(op='wait',ms=3000); continue
            if math.dist(me['pos'],cell)>225: walk(cutter,cell[0]+(90 if me['pos'][0]>cell[0] else -90),10,25)
            cutter.until(lambda h,u:(u.get(f'btn.hud.spell.{slot}') or {}).get('value')=='ready',35); do=shoot(cutter,slot,cell)
            if do: break
        else: cutter.problem(tag+': no aim'); return
        if n: walk(victim,X+W/2,6,10)
        before=state_of(mara); T=[Thread(target=lambda p=p:p.film(f'{tag}-{n}',5500,90)) for p in {nina,victim}]; [t.start() for t in T]; time.sleep(.5); cutter.send(**do); [t.join() for t in T]; after=state_of(mara); s1=heard(mara); ev=js(mara,'(() => { const s = window.__artificers_game.state(); return s.pieces ?? s.rig ?? null })()'); hurt=[(b['hp'],a['hp']) for b,a in zip(before,after)]
        tell(cutter.name,f'{tag}: shot {n+1}',cell=cell,slot=slot,distance=round(math.dist(me['pos'],cell)),hp=hurt,pieces=ev); [p.shot(f'{tag}-{n}-after') for p in (mara,nina)]
        seen=max([seen or 0]+[b-a for b,a in hurt if b and a is not None]); 
        if json.dumps(s1).lower().count('creak')>s0.lower().count('creak') or seen>=30: pass
    tell('host',tag+': sound before and after',before=s0[:1200],after=json.dumps(heard(mara))[:1200]); tell('story',tag+': most damage at once',damage=seen)
begin(mara,ALL,'The Belltower Foundry',live=True); time.sleep(5); [tell(p.name,'stands',place=(mine(p) or {}).get('pos')) for p in ALL]
at0=(mine(mara) or {'pos':[384,0]})['pos'][0]; west=at0<384
bring('Foundry','West oil pendant' if west else 'East oil pendant',((252,280),(252,285)) if west else ((515,280),(515,285)),(0,),3)
bring('Foundry','West powder pendant' if west else 'East powder pendant',((324,115),(324,108)) if west else ((443,115),(443,108)),(0,),2)
bring('Foundry','Foundry bell',((384,124),(384,128),(380,124)),(0,1),5)
[p.shot('foundry-end') for p in ALL]; all_give_up(mara,ALL[1:]); full(mara,'foundry'); back(ALL)
begin(mara,ALL,'The Drowned Apothecary',live=True); time.sleep(5); [tell(p.name,'stands',place=(mine(p) or {}).get('pos')) for p in ALL]
bring('Apothecary','West upper shelf',((51,35),(51,45)),(0,),2); bring('Apothecary','East upper shelf',((461,35),(461,45)),(0,),2)
all_give_up(mara,ALL[1:]); full(mara,'apothecary'); done(*ALL)
