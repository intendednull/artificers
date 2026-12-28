"""The same big first explosion in the old and the new version: the bell is slit open where powder and lava lie. Then once more on the same pages."""
from hang import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))),('brush-Stone.dig'+'.range_up'*12,'line.element-Fire.dig'+'.range_up'*6,'ball.explosive.size_up.size_up'))
def stroke(p,pts):
    p.send(op='click',id='btn.hud.spell.0'); q=None
    for k in range(6):
        n=at(p,pts[0]); steady=q and math.dist(n,q)<2; q=n; p.send(op='hover',x=round(q[0]),y=round(q[1])); p.send(op='wait',ms=350)
        if steady: break
    g=p.game(); return dict(op='drag',path=[[round(v) for v in at(p,c,g)] for c in pts],step_ms=60,hold_end_ms=60)
def measure(what,p,do):
    clock={q.name:now(q) for q in ALL}; p.send(**do); time.sleep(12); rates={}
    for q in ALL:
        a=clock[q.name]; f=js(q,f'window.__frames.filter(t => t >= {a} && t <= {a}+11500)') or []; d=[(round(y-x),round(x-a)) for x,y in zip(f,f[1:])]; rates[q.name]=dict(worst_ms=max((x[0] for x in d),default=None),stalls_ms_at=[x for x in d if x[0]>300],before=(frames(q,a-5000,a) or {}).get('worst_ms'))
    s=heard(mara); tell(p.name,what,how_even=rates,sounds={k:v for k,v in ((s or {}).get('counts') or {}).items() if k in ('foundry_bell','support_creak','gunpowder','explosion')} if isinstance(s,dict) else None); [q.shot(what.replace(' ','-').replace(':','')) for q in (mara,theo)]
for turn in (1,2):
    begin(mara,ALL,'The Belltower Foundry',live=True); time.sleep(6)
    for k,(what,pts) in enumerate((('the bell is slit open',((362,212),(406,212))),('its belly once more',((384,214),(384,180))))):
        mara.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',45); measure(f'match {turn}: {what}',mara,stroke(mara,pts))
    h=summary; all_give_up(mara,ALL[1:]); summary(mara,f'match-{turn}'); back(ALL)
done(*ALL)
