"""The full flight for 0.6 s now and then, in the open yard of Practice."""
from player import *
p=Player('visitor',False)
p.send(op='open',path='/'); hello(p,'Mica'); p.send(op='wait',ms=1500)
p.click('btn.hub.practice'); p.until(lambda h,u:'match_hud' in h['screen'],20); p.send(op='wait',ms=1500)
g=p.game(); me=next(a for a in p.people(g) if a.get('you')); x,y=p.on_screen(g,me['pos'])
p.click('btn.hud.spell.2'); p.send(op='hover',x=round(x+170),y=round(y-170)); p.send(op='wait',ms=300)
p.film('yard',7000,100); p.shot('yard'); done(p)
