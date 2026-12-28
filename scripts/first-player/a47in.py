"""An outdated page at each way into a room and a party. Nina and Ada on phones, Mara and Theo at desks; Mara's page is always right."""
from a47 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready(*ALL)
def host_room(p):
    p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=700); p.click('btn.create.confirm'); p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('makes no room'); return p.nodes()['badge.lobby.room_code']['value']
mara.send(op='reload',timeout_ms=60000); mara.look(); code=host_room(mara); tell('host','has a room',code=code)
def ways(p,name,size):
    first_visit(p,name,'/',size); p.H=size[1] if size else 720; old(p,'room'); reload(p)
    p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=700); p.click('btn.create.confirm'); expect(p,'makes-a-room',AGE); u=p.nodes(); tell(p.name,'the window offers',buttons={k:d['label']+' '+d['flags'] for k,d in u.items() if k.startswith('btn.create')})
    if 'btn.create.retry' in u: p.click('btn.create.retry'); time.sleep(1.5); expect(p,'tries-again',AGE)
    p.send(op='wait',ms=6000); p.shot('six-seconds-later'); cancel(p); join_window(p,code); expect(p,'joins-by-code',AGE); cancel(p)
    p.send(op='open',path='/?room='+code); p.send(op='wait',ms=1500); p.shot('opens-the-link'); 'btn.join.confirm' in p.nodes() and p.click('btn.join.confirm'); expect(p,'joins-by-link',AGE)
    new(p); reload(p); h=p.look()[0]; tell(p.name,'after the reload with the right version',screen=h['screen'],modals=h['modals']); p.shot('reloaded')
    if 'lobby_room' not in h['screen']:
        if 'btn.join.confirm' in p.nodes(): p.click('btn.join.confirm')
        else: join_window(p,code)
    on(p,'lobby_room',30,'is-in-after-the-reload')
def both(a):
    try: ways(*a)
    except Exception as e: a[0].problem('broke off: '+repr(e)[:300]); traceback.print_exc()
t=[Thread(target=both,args=(a,)) for a in ((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375)))]; [x.start() for x in t]; [x.join() for x in t]; mara.shot('the-room-with-all')
for p in (ada,theo): p.click('btn.lobby.leave'); p.until(lambda h,u:'title' in h['screen'],20)
# Parties.
for p in (mara,nina,ada): 'btn.lobby.leave' in p.nodes() and p.click('btn.lobby.leave')
for p in (mara,nina,ada): p.until(lambda h,u:'title' in h['screen'],20)
new(ada); old(theo,'party'); reload(theo); theo.click('station.hub.simulator','btn.party.open'); theo.send(op='wait',ms=500); theo.click('btn.party.create'); expect(theo,'makes-a-party',AGE); cancel(theo)
reload(mara); mara.click('station.hub.simulator','btn.party.open'); mara.send(op='wait',ms=500); mara.click('btn.party.create'); pc=mara.until(lambda h,u:'readout.party.code' in u,30)[1]['readout.party.code']['value']; tell('host','has a party',code=pc)
old(nina,'party'); nina.send(op='open',path='/#p='+pc); expect(nina,'follows-a-party-link',AGE); nina.send(op='wait',ms=6000); nina.shot('party-link-later')
theo.click('station.hub.simulator','btn.party.open'); theo.send(op='wait',ms=500); theo.type('input.party.code',pc); theo.click('btn.party.join'); expect(theo,'joins-a-party-by-code',AGE); cancel(theo)
def members(k,tag): mara.until(lambda h,u:f'{k}/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],30) or mara.problem(tag+f': not {k} in the party')
for p in (nina,theo): new(p); p.send(op='open',path='/#p='+pc); p.send(op='wait',ms=2500); p.shot('party-link-after-the-reload')
members(3,'after both reload')
for p in (nina,theo):   # the server changes while they are in it
    js(p,"window.__old='party'"); tell(p.name,'party connections cut',n=js(p,"window.__cut('party')")); expect(p,'was-in-a-party',AGE); p.send(op='wait',ms=6000); p.shot('was-in-a-party-later'); new(p); reload(p); p.send(op='wait',ms=3000); tell(p.name,'party after the reload',party=(p.nodes().get('btn.party.open') or p.nodes().get('badge.party.status'))); p.shot('was-in-a-party-reloaded')
members(3,'after coming back')
# The leader opens a room, and one friend's page is too old for it.
cancel(mara); js(nina,"window.__old='room'"); js(theo,"window.__old='room'"); 'btn.party.play' in mara.nodes() or mara.click('station.hub.simulator','btn.party.open'); mara.click('btn.party.play'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); r=[Thread(target=expect,args=(p,'taken-along-by-the-party',AGE)) for p in (nina,theo)]; [x.start() for x in r]; [x.join() for x in r]
for p in (nina,theo): new(p); reload(p); p.send(op='wait',ms=4000); h,u,_=p.look(); tell(p.name,'after the reload in the party',screen=h['screen'],follow=[k for k in u if 'follow' in k or 'party' in k]); p.shot('taken-along-reloaded')
# Only the simulation differs: the server takes the word of whoever makes the room.
for p in (ada,theo): 'btn.party.leave' in p.nodes(); 'btn.lobby.leave' in p.nodes() and p.click('btn.lobby.leave'); p.send(op='wait',ms=1500); p.send(op='open',path='/'); p.send(op='wait',ms=1500)
old(ada,'sim'); reload(ada); second=host_room(ada); tell('ada','an old page, with only another simulation, makes a room',code=second); join_window(theo,second); expect(theo,'right-page-joins-an-old-ones-room','out of date'); theo.send(op='wait',ms=300); new(ada); reload(ada); tell('ada','back with the right version',screen=ada.look()[0]['screen'],words=js(ada,WORDS)); ada.shot('sim-host-reloaded'); cancel(theo)
done(*ALL)
