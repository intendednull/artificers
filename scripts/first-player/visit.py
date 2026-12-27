"""One short visit to the live page on a phone: is it the version that was played here, and does somebody new get to their first turn?
Keeps the guest name and opens no room: the duel runs in the page itself."""
from player import *
p=Player('nina',touch=True); t=time.time()
p.send(op='viewport',w=800,h=360); p.send(op='open',path='/'); p.until(lambda h,u:'modal.welcome' in h['modals'],60); tell('nina','the page asks for a name',seconds=round(time.time()-t,1)); p.shot('welcome')
p.click('btn.welcome.guest'); p.send(op='wait',ms=1500); p.film('lab',2000,300); p.shot('lab')
p.click('station.hub.simulator'); p.send(op='wait',ms=800); p.shot('simulator'); p.click('btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],20); p.shot('lobby')
p.click('btn.lobby.toggle_ready','btn.lobby.start_match'); p.my_turn(60); p.shot('first-turn'); p.cast(2,'first-cast',deg=42,power=1.0,ms=4500,every=250); p.shot('after')
p.send(op='close'); tell('story','end',problems=p.problems); p.send(op='quit'); sys.exit(1 if p.problems else 0)
