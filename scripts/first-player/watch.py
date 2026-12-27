"""Four friends: two play a turn match, one watches on a desktop and one on a phone. What do the players notice, what does somebody
who watches understand?"""
from player import *
from threading import Thread
mara,nina=Player('host'),Player('nina',touch=True); theo,ada=Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
def said(p):
    h,u,_=p.look(); tell(p.name,'sees',screen=h['screen'],turn=h['whose_turn'],nodes={k:(v['label']+' | '+v['value'])[:90] for k,v in u.items() if any(w in k for w in ('watch','follow','leave','banner','party.play','highlight','rematch'))})
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create')
code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
for p,name,turned in ((nina,'Nina',(800,360)),(theo,'Theo',None),(ada,'Ada',(844,390))): first_visit(p,name,'/#p='+code,turned)
mara.until(lambda h,u:'4/8' in u.get('badge.party.status',{'value':''})['value'],30) or mara.problem('the party never shows four'); mara.shot('party')
# The two who watch say no at the same moment, before the party takes them along.
def stays(p):
    p.send(op='wait',until={'node':'btn.party.follow_cancel'},timeout_ms=30000); a=p.send(op='click',id='btn.party.follow_cancel'); p.send(op='wait',ms=5000)
    if 'lobby_room' in p.look()[0]['screen']: tell(p.name,'was taken along, leaves the room again',click=a.get('ok')); p.click('btn.lobby.leave'); p.until(lambda h,u:'title' in h['screen'],15)
    else: tell(p.name,'stays in the Lab',click=a.get('ok'))
no=[Thread(target=stays,args=(p,)) for p in (theo,ada)]
for t in no: t.start()
time.sleep(1); mara.click('btn.party.play')
for t in no: t.join()
nina.until(lambda h,u:'lobby_room' in h['screen']); start(mara,nina); time.sleep(3)
if 'match_hud' not in mara.look()[0]['screen']: mara.problem('the match never started'); done(*ALL)
for p in (theo,ada): said(p); p.shot('lab-while-they-play')
theo.click('btn.party.watch',wait=40000); theo.film('watching-begins',4000,250); said(theo); mara.film('somebody-watches',3000,300); said(mara); nina.shot('somebody-watches')
ada.click('btn.party.watch',wait=40000); ada.film('watching-begins',4000,250); said(ada); mara.shot('two-watch'); nina.shot('two-watch')
for p in (mara,nina): p.click('btn.hud.watchers') if 'btn.hud.watchers' in p.nodes() else None; p.shot('who-watches')
for n in range(6):
    p=next((q for q in (mara,nina) if (lambda h:h['turn_phase']=='action' and h['whose_turn']=='Your Turn')(q.look()[0])),None)
    if p is None: time.sleep(1); continue
    for w in (theo,ada): w.shot(f'turn-{n}-aiming')
    if n==2: theo.film('hands-of-the-watcher',3000,300,do=dict(op='key',key='KeyD',hold_ms=600)); ada.film('hands-of-the-watcher',3000,300,do=dict(op='drag',**{'from':[430,180],'to':[330,220],'steps':6,'step_ms':50}))
    if n==3 and 'btn.hud.follow' in theo.nodes(): theo.click('btn.hud.follow'); theo.shot('follow-pressed')
    p.cast([0,2,4,2,5,0][n],f'cast-{n}',ms=2500,every=300); theo.film(f'seen-{n}',3500,250); ada.film(f'seen-{n}',2500,300)
for w in (theo,ada): said(w)
ada.click('btn.hud.leave'); ada.send(op='wait',ms=1500); ada.shot('left'); said(ada); said(mara)
b='btn.hud.pause'; nina.click(b,'btn.pause.forfeit','btn.forfeit.confirm'); theo.film('the-end',4000,300); said(theo); theo.shot('result'); mara.shot('result')
mara.click('btn.post.rematch'); theo.send(op='wait',ms=2500); said(theo); theo.shot('next-room'); theo.click('btn.post.rematch'); theo.until(lambda h,u:'lobby_room' in h['screen'],30); theo.shot('in-the-next-room'); ada.until(lambda h,u:'lobby_room' in h['screen'],20); said(ada); done(*ALL)
