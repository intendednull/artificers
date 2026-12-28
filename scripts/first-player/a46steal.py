"""Stolen lives as they happen: Nina plays on a phone of 667x375 and Ada watches on one of 640x360, both filmed without a break. Bots do the stealing. Mara reloads while somebody wears a crown."""
from a46 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True); MAP=os.environ.get('MAP46','Gallows Bridges'); BOTS=int(os.environ.get('BOTS46','4')); PAGES=(mara,nina,ada)
for p in PAGES: note(p)
mara.send(op='reload',timeout_ms=60000); code=room(mara,((nina,'Nina',(667,375)),),()); first_visit(ada,'Ada','/#p='+code,(640,360)); ada.H=360; ada.click('station.hub.crafting')
mara.click('station.hub.simulator','btn.party.open') if 'btn.party.play' not in mara.nodes() else None; mara.click('btn.party.play'); [p.until(lambda h,u:'lobby_room' in h['screen'],60) for p in (mara,nina)]
choose(mara,'select.lobby.play_style',MODE); choose(mara,'select.lobby.map',MAP)
for _ in range(BOTS): mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=900)
start(mara,nina); T=time.time(); who=names(mara); tell('story','the trial begins',names=who,map=MAP); end=[False]
def roll(p,first=lambda:None):
    first(); k=0
    while not end[0] and time.time()-T<420:
        a=mine(p) if p is nina else None; do=None
        if p is nina and a and not a.get('knocked_out') and k%2: at_=p.aim(.25); do=at_ and dict(op='drag',**{'from':[333,157],'to':[333-math.cos(at_[2])*100,157-math.sin(at_[2])*100],'steps':4,'step_ms':25})
        p.send(op='film',name=f'roll-{k:02d}',ms=12000,every=60,timeout_ms=60000,**({'do':do} if do else {})); k+=1
def watch():
    ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,30) or ada.problem('is not offered to watch'); ada.click('btn.party.watch'); ada.until(lambda h,u:'match_hud' in h['screen'],40) or ada.problem('sees no match')
R=[Thread(target=roll,args=(nina,)),Thread(target=roll,args=(ada,watch))]; [t.start() for t in R]; reloaded=DESK=bool(os.environ.get('DESK46')); K=0   # DESK46: the desktop is filmed too and does not reload
while time.time()-T<400 and not over(mara):
    c=crown(mara)
    if c and not reloaded and 25<time.time()-T<150:
        before=cards(mara); tick_=mara.game().get('tick'); a=mara.send(op='film_loading',reload=True,name='reload',ms=2500,timeout_ms=90000); mara.until(lambda h,u:'match_hud' in h['screen'] and 'atching up' not in (u.get('hud.banner.turn') or {'value':''})['value'],40) or mara.problem('is not back after the reload'); after=cards(mara); t2=mara.game().get('tick'); mara.shot('after-the-reload'); reloaded=True; tell('host','RELOAD WITH A CROWN',tick=tick_,before=before,after_tick=t2,after=after,banner=(mara.nodes().get('hud.banner.turn') or {}).get('value'))
    mara.send(op='film',name=f'roll-{K:02d}',ms=6000,every=100,timeout_ms=60000) if DESK else mara.send(op='wait',ms=700); K+=1
mara.send(op='wait',ms=7000); end[0]=True; [t.join() for t in R]; reloaded or tell('host','no crown to reload with')
H={p.name:[e for e in history(p) if e['cards']] for p in PAGES}; [tell(p.name,'LIVES THAT CHANGED HANDS',taken=taken(p)) for p in PAGES]
def at_tick(h,t): return next((e['cards'] for e in reversed(h) if e['tick'] is not None and e['tick']<=t),None)
bad=[]
for e in H['host']:
    if e['tick'] is None: continue
    for q in ('nina','ada'):   # both pages a little before and after: does one of the states agree?
        near=[x['cards'] for x in H[q] if x['tick'] is not None and abs(x['tick']-e['tick'])<=40]+[at_tick(H[q],e['tick'])]
        if H[q] and H[q][0]['tick']<=e['tick']<=H[q][-1]['tick'] and e['cards'] not in near: bad.append((q,e['tick'],e['cards'],near[-1]))
tell('story','DO ALL PAGES SHOW THE SAME LIVES AND CROWNS',changes=len(H['host']),differences=bad[:5]); bad and mara.problem('pages differ '+str(bad[:2])[:300])
for p in PAGES: over(p) and p.shot('summary')
full(mara,'steal'); done(*PAGES)
