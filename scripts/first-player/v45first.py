"""Which effect stops the picture when it is drawn for the first time? One player in Practice, one effect after another, then all once more."""
from hang import *
mara=Player('host'); mara.H=720; mara.look()
SPELLS=(('a ball that explodes','ball.explosive'),('a plain mist','ball.on_impact.gas'),('a mist of Arcane Flux','ball.on_impact.gas.element-ArcaneFlux'),('a mist of Brimstone','ball.on_impact.gas.element-Brimstone'),('a burning mist','ball.on_impact.gas.element-Fire'),('a charged mist','ball.on_impact.gas.element-Electricity'),('lava','liquid-Lava'))
own_book(mara,[s for _,s in SPELLS]); mara.click('station.hub.simulator','btn.title.sandbox'); mara.until(lambda h,u:'match_hud' in h['screen'],40); mara.send(op='wait',ms=4000); js(mara,FRAMES); time.sleep(6)
def once(what,do):
    a=now(mara); mara.send(**do); time.sleep(7); f=js(mara,f'window.__frames.filter(t => t >= {a}-200 && t <= {a}+6800)') or []; d=[(round(y-x),round(x-a)) for x,y in zip(f,f[1:])]
    tell('host',what,worst_ms=max((x[0] for x in d),default=None),stalls_ms_at=[x for x in d if x[0]>200],middle_ms=sorted(x[0] for x in d)[len(d)//2] if d else None)
once('nothing at all',dict(op='wait',ms=50))
for turn in ('first','second'):
    for k,(name,_) in enumerate(SPELLS):
        me=(mine(mara) or {}).get('pos'); do=shoot(mara,k,(me[0]+130,me[1]+45)) if me else None
        once(f'{turn} time: {name}',do) if do else tell('host',f'{turn} time: {name}: no aim'); turn=='first' and mara.shot('first-'+name.replace(' ','-'))
done(mara)
