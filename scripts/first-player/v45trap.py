"""The dummy walks into a trap that somebody has thrown on its way."""
from hang import *
mara,nina=Player('host'),Player('nina',touch=True); mara.H=720; room(mara,((nina,'Nina',(667,375)),),(TRAP,'ball.when_near.explosive.line','ball.explosive')); mara.send(op='key',key='Escape'); mara.send(op='wait',ms=600)
for p in (mara,nina): p.click('station.hub.simulator','btn.title.sandbox'); p.until(lambda h,u:'toggle.sandbox.walk_dummies' in u,40); p.send(op='wait',ms=1500)
def dummy(p): return next(((a.get('hp'),a.get('pos')) for a in p.people() if a.get('pos') and 100<a['pos'][0]<340 and a['pos'][1]>200),None)
mara.click('toggle.sandbox.walk_dummies'); mara.send(op='wait',ms=700)
for n,(p,power,deg) in enumerate(((mara,.45,20),(mara,.6,10),(nina,.5,20),(mara,.35,30))):
    a=dummy(p); p.cast(0,f'trap-{n}',deg=deg,power=power,ms=14000,every=250); b=dummy(p); tell(p.name,f'trap {n+1}',dummy_before=a,dummy_after=b,seen_by_the_other=dummy(nina if p is mara else mara)); p.shot(f'trap-{n}-after')
done(mara,nina)
