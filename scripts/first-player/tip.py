"""The lobby says "Try 42° · 100%" for the first shot. Does it hit, and how exactly must one aim? One fresh duel per angle."""
from player import *
from threading import Thread
def tries(p,degs):
    p.send(op='open',path='/'); hello(p,'Theo')
    for d in degs:
        p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],20); u=p.nodes(); says=u.get('readout.lobby.opening',{}).get('label')
        p.click('btn.lobby.toggle_ready','btn.lobby.start_match'); p.my_turn(60); g=p.people(); start=[a.get('pos') for a in g]; p.cast(2,f'at-{d}',deg=d,power=1.0,ms=4500,every=200)
        tell(p.name,f'at {d} degrees',tip=says,start=start,rival=[a.get('hp') for a in p.people() if not a.get('you')],me=[a.get('hp') for a in p.people() if a.get('you')]); p.send(op='open',path='/'); p.send(op='wait',ms=1500)
a,b=Player('host'),Player('nina',touch=True); b.send(op='viewport',w=844,h=390)
t=[Thread(target=tries,args=x) for x in ((a,[42,42,43,41,44,40]),(b,[42,42,43,41,44,40]))]
for x in t: x.start()
for x in t: x.join()
done(a,b)
