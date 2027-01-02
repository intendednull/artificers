"""Turns while another page is late: pages stop for seconds, at any moment, and nobody else should wait for the turn clock. First the explanation cards of a desk, line by line."""
from a52 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(640,360)))); B='btn.hud.spell.'
def cards():
    for w,h in ((1280,720),(1024,600),(1600,900)):
        mara.send(op='viewport',w=w,h=h); mara.send(op='wait',ms=800)
        for s in (5,6,4) if w!=1280 else range(7): mara.send(op='hover',id=f'{B}{s}'); mara.send(op='wait',ms=700); mara.shot(f'card-{w}-{s+1}')
        mara.send(op='hover',x=w//2,y=150); mara.send(op='wait',ms=300)
    mara.send(op='viewport',w=1280,h=720); mara.send(op='wait',ms=600)
def stop(p,ms): js(p,f'(setTimeout(() => {{ const t = Date.now(); while (Date.now() - t < {ms}); }}, 0),1)')
def turns_(p): return js(p,'window.__turns') or []
def late():
    lobby(mara,ALL); choose(mara,'select.lobby.turn_timer','Unlimited'); choose(mara,'select.lobby.sudden_death','Off'); start(*ALL); time.sleep(2); do(cards); do(all_give_up,mara,(nina,theo,ada)); [lab(p) for p in ALL]
    lobby(mara,ALL); choose(mara,'select.lobby.turn_timer','30s') if False else None; choose(mara,'select.lobby.map','The Powder Mill'); choose(mara,'select.lobby.sudden_death','Off'); start(*ALL); [js(p,'(window.__turns.splice(0),1)') for p in ALL]; [auto(p,'pass') for p in ALL]; T=time.time(); n=0; stops=[]
    while time.time()-T<330 and not any(over(p) for p in ALL):
        p=ALL[(n*3+n//4)%4]; ms=(1500,3500,6000,2500,5000,8500)[n%6]; at=int(time.time()*1000); stop(p,ms); stops.append([at,p.name,ms]); n+=1; time.sleep(ms/1000+2.2)
    L={p.name:turns_(p) for p in ALL}; json.dump(dict(turns=L,stops=stops),open(f'{OUT}/late.json','w')); A=L['host']; acts=[t for t in A if t[3]=='Action']; out=[t for t in acts if t[5] is not None and t[5]<60]; gaps=sorted(((b[0]-a[0],a[2],a[4]) for a,b in zip(acts,acts[1:])),reverse=True)[:8]
    tell('story','LATE PAGES',stops=len(stops),turns=len(acts),ran_out=[(t[2],t[4],t[5]) for t in out],longest=gaps,outcomes={p.name:over(p) for p in ALL},reconnects={p.name:p.game().get('reconnects') for p in ALL}); out and mara.problem(f'{len(out)} turns waited for the clock'); agree('late',*ALL); [p.shot('late') for p in ALL]
def reloads():
    """A page that reloads in somebody else's turn, and in its own."""
    for p in (nina,theo): js(mara,'(window.__turns.splice(0),1)'); t=time.time(); p.send(op='reload',timeout_ms=60000); p.until(lambda h,u:'match_hud' in h['screen'],30); auto(p,'pass'); time.sleep(20); acts=[x for x in turns_(mara) if x[3]=='Action']; out=[x for x in acts if x[5] is not None and x[5]<60]; tell('story','A PAGE RELOADS '+p.name,turns=len(acts),ran_out=[(x[2],x[4]) for x in out]); out and p.problem('after a reload a turn waited for the clock')
do(late); do(reloads); done(*ALL)
