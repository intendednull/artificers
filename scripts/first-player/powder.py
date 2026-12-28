"""Gunpowder as v0.44.0 has it: a trail of powder that is lit, a pile under the dummy, steam and fire in clouds of acid and lightning (Practice);
then two friends on the Powder Mill who shoot at whatever explodes. Does a chain read, hurt and throw?"""
from player import *
mara,nina=Player('host'),Player('nina',touch=True)
SPELLS=['ball.element-Gunpowder.trail','ball.element-Fire','ball.on_impact.liquid-Gunpowder','ball.explosive.size_up','ball.on_impact.gas.element-Acid']
own_book(mara,SPELLS)
mara.click('station.hub.simulator','btn.title.sandbox'); mara.until(lambda h,u:'match_hud' in h['screen'],40); time.sleep(3)
for _ in range(3):   # down from the ledge to the dummy's sand
    me=next((a for a in mara.people() if a.get('you')),None)
    if me and me['pos'][1]>200: break
    mara.send(op='key',key='KeyD',hold_ms=800); mara.send(op='wait',ms=1200)
mara.shot('practice')
for name,slot,lift,ms in (('trail-laid',0,.2,2500),('trail-lit',1,.1,6000),('pile',2,.25,2500),('pile-lit',1,.25,6000),('pile-again',2,.25,2500),('pile-blown',3,.25,6000),('acid-cloud',4,.25,1500),('fire-into-acid',1,.2,5000)):
    mara.cast(slot,'practice-'+name,lift=lift,power=.6,ms=ms,every=150)
mara.shot('practice-end'); mara.send(op='open',path='/')
def setup(h): h.send(op='select',id='select.lobby.map',option='The Powder Mill')
together(mara,nina,'Mara','Nina',(800,360),setup=setup); mara.shot('lobby'); nina.shot('lobby'); start(mara,nina); mara.shot('mill')
DEG=[27,39,20,50,10,33,60,45]
for n in range(8):
    p=next((q for q in (mara,nina,mara,nina,mara,nina) if q.until(lambda h,u:'post_match' in h['modals'] or (h['turn_phase']=='action' and h['whose_turn']=='Your Turn'),8)),None)
    if p is None or 'post_match' in p.look()[0]['modals']: break
    q=nina if p is mara else mara; p.shot(f'turn-{n}')
    p.cast([3,1,2,1][n//2%4] if p is mara else [2,5,2,3][n//2%4],f'mill-{n}',deg=DEG[n],power=1.0,ms=7000,every=200); q.shot(f'seen-{n}')
for p in (mara,nina): p.shot('end')
done(mara,nina)
