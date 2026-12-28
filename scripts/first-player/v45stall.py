"""Does the picture stall when the bell comes down, or at any first big explosion? Powder lamps with fire, then the bell, then a second match."""
from hang import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))),('brush-Stone.dig'+'.range_up'*12,'line.element-Fire.dig'+'.range_up'*6,'ball.explosive.size_up.size_up'))
def stroke(p,a,b):
    p.send(op='click',id='btn.hud.spell.0'); q=None
    for k in range(6):
        n=at(p,a); steady=q and math.dist(n,q)<2; q=n; p.send(op='hover',x=round(q[0]),y=round(q[1])); p.send(op='wait',ms=350)
        if steady: break
    g=p.game(); u,v=at(p,a,g),at(p,b,g); return dict(op='drag',**{'from':[round(u[0]),round(u[1])],'to':[round(v[0]),round(v[1])],'steps':10,'step_ms':35,'hold_end_ms':60})
def measure(what,p,do):
    if not do: return tell(p.name,what+': no aim')
    clock={q.name:now(q) for q in ALL}; p.send(**do); time.sleep(8); rates={}
    for q in ALL:
        a=clock[q.name]; r=frames(q,a,a+7500) or {}; f=js(q,f'window.__frames.filter(t => t >= {a} && t <= {a}+7500)') or []; big=[(round(y-x),round(x-a)) for x,y in zip(f,f[1:]) if y-x>300]; rates[q.name]=dict(r,stalls_ms_at=big,before=(frames(q,a-5000,a) or {}).get('worst_ms'))
    s=heard(mara); tell(p.name,what,how_even=rates,sounds={k:v for k,v in ((s or {}).get('counts') or {}).items() if k in ('foundry_bell','support_creak','gunpowder')} if isinstance(s,dict) else None)
for turn in (1,2):
    begin(mara,ALL,'The Belltower Foundry',live=True); time.sleep(6)
    for what,p,slot,cell in ((f'match {turn}: a ball that explodes',theo,2,None),(f'match {turn}: fire at the west powder lamp',mara,1,(324,139)),(f'match {turn}: the bell',mara,0,None),(f'match {turn}: nothing happens',mara,None,None)):
        if slot is None: measure(what,mara,dict(op='wait',ms=50)); continue
        p.until(lambda h,u:(u.get(f'btn.hud.spell.{slot}') or {}).get('value')=='ready',45)
        me=(mine(p) or {}).get('pos')
        if not me: p.problem(what+': is out'); continue
        measure(what,p,stroke(p,(374,128),(396,128)) if slot==0 else shoot(p,slot,cell or (me[0]+(60 if me[0]<384 else -60),me[1]-30)))
    mara.shot(f'match-{turn}-after'); all_give_up(mara,ALL[1:]); back(ALL)
done(*ALL)
