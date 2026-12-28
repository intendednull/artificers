"""The great bell, cut for certain with one stroke across its hanger. What do the others see, and how evenly does the picture run?"""
from hang import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))),('brush-Stone.dig'+'.range_up'*12,CUT,FLAMES))
def stroke(p,a,b):
    """Draws from one cell to another with the first spell. The view of the large map follows the pointer, so aim in steps."""
    p.send(op='click',id='btn.hud.spell.0'); q=None
    for k in range(6):
        n=at(p,a); steady=q and math.dist(n,q)<2; q=n; p.send(op='hover',x=round(q[0]),y=round(q[1])); p.send(op='wait',ms=350)
        if steady: break
    g=p.game(); u,v=at(p,a,g),at(p,b,g); tell(p.name,'draws',from_px=u,to_px=v,off=round(math.dist(u,q),1)); return dict(op='drag',**{'from':[round(u[0]),round(u[1])],'to':[round(v[0]),round(v[1])],'steps':10,'step_ms':35,'hold_end_ms':60})
for live in (True,False):
    tag='live' if live else 'turns'; begin(mara,ALL,'The Belltower Foundry',live=live); time.sleep(5); tell('story',tag+': who stands where',**{p.name:(mine(p) or {}).get('pos') for p in ALL}); h0=heard(mara)
    for n in range(4):
        p=mara if live else mara.my_turn(90) and mara
        mara.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',45); before=state_of(mara); do=stroke(mara,(374,128-n),(396,128-n)); clock={q.name:now(q) for q in ALL}
        films=[Thread(target=lambda q=q:q.film(f'{tag}-{n}-bell',7000,90)) for q in (nina,theo)]; [t.start() for t in films]; time.sleep(.5); mara.send(**do); time.sleep(6.6); [t.join() for t in films]
        tell('host',f'{tag}: stroke {n+1}',before=before,after=state_of(mara),how_even={q.name:dict(before=frames(q,clock[q.name]-5000,clock[q.name]),after=frames(q,clock[q.name]+400,clock[q.name]+7000)) for q in (mara,ada)}); [q.shot(f'{tag}-{n}-after') for q in (mara,ada)]
        h1=heard(mara); s=json.dumps(h1); tell('host',f'{tag}: sound',bell='foundry_bell' in s,creak='support_creak' in s,counts={k:v for k,v in (h1.get('plays') or h1.get('counts') or {}).items() if 'bell' in k or 'creak' in k} if isinstance(h1,dict) else str(h1)[:200],keys=list(h1)[:20] if isinstance(h1,dict) else None)
        if not live: break
    if not live:
        for k in range(2): [q.my_turn(1) for q in ALL]
    all_give_up(mara,ALL[1:]); summary(mara,tag+'-bell'); back(ALL)
done(*ALL)
