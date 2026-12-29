"""Shared by the stories of the browser update after v0.46.0. A page that is out of date: the page itself is the new one, and
its first message on a connection names an older version, so the real server refuses it as it would refuse an old page."""
from a45 import *
from a46 import MODE
def reload(p,name=None,ms=3000):
    if name: p.send(op='film_loading',reload=True,name=name,ms=ms,timeout_ms=90000)
    else: p.send(op='reload',timeout_ms=60000)
def party(host,friends):
    """A party without books of their own."""
    host.look(); host.click('station.hub.simulator','btn.party.open'); host.type('input.party.name','WWWWWWWWWWWWWWWW'); host.click('btn.party.create'); code=host.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
    t=[Thread(target=first_visit,args=(p,name,'/#p='+code,size)) for p,name,size in friends]; [x.start() for x in t]; [x.join() for x in t]
    for p,_,size in friends: p.H=size[1] if size else 720
    host.H=720; n=len(friends)+1; host.until(lambda h,u:f'{n}/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],60) or host.problem('the party is not complete'); return code
def lobby(host,everybody):
    if 'btn.party.play' not in host.nodes(): host.click('station.hub.simulator','btn.party.open'); host.send(op='wait',ms=700)
    host.click('btn.party.play')
    for p in everybody: p.until(lambda h,u:'lobby_room' in h['screen'],60) or p.problem('is not in the lobby')
def on(p,screen,limit,tag):
    t=time.time(); r=p.until(lambda h,u:screen in h['screen'],limit); p.shot(tag); tell(p.name,tag,seconds=round(time.time()-t,1),screen=p.look()[0]['screen'],modals=p.look()[0]['modals'],banner=(p.nodes().get('hud.banner.turn') or {}).get('value')); r or p.problem(tag+': not on '+screen); return r
