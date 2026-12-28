"""An outdated page in a party, each way: making one, a link, a code, being in it when the server changes, being taken along to a room. Then: a seat in a lobby, with and without a party."""
from a47 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready(*ALL); mara.send(op='reload',timeout_ms=60000)
def yes(p):
    """Answers "Join this party?"."""
    p.send(op='wait',ms=800); u=p.nodes(); 'btn.welcome.enter' in u and p.click('btn.welcome.enter'); tell(p.name,'is asked',modals=p.look()[0]['modals'])
def step(f,*a):
    try: return f(*a)
    except Exception as e: tell('story','PROBLEM broke off '+repr(e)[:300]); mara.problems.append('broke off '+repr(e)[:200]); traceback.print_exc()
def badge(p): u=p.nodes(); return {k:(u[k]['label']+' | '+u[k]['value']) for k in u if 'party' in k}
def link(p,code): p.send(op='open',path='/#p='+code); yes(p)
first_visit(nina,'Nina','/',(640,360)); first_visit(theo,'Theo'); first_visit(ada,'Ada','/',(667,375)); nina.H=360; ada.H=375
def making():
    old(theo,'party'); reload(theo); theo.click('station.hub.simulator','btn.party.open'); theo.send(op='wait',ms=500); theo.click('btn.party.create'); expect(theo,'makes-a-party',AGE); cancel(theo)
step(making); mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
def by_link(): old(nina,'party'); link(nina,code); expect(nina,'follows-a-party-link',AGE); nina.send(op='wait',ms=7000); nina.shot('party-link-later'); tell('nina','seven seconds later',party=badge(nina),words=js(nina,WORDS))
step(by_link)
for p in (nina,theo,ada): new(p); link(p,code)
def members(k,tag): mara.until(lambda h,u:f'{k}/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],40) or mara.problem(tag+f': not {k} in the party')
members(4,'after the reloads')
def inside(p):
    js(p,"window.__old='party'"); tell(p.name,'the party connection is cut',n=js(p,"window.__cut('party')")); expect(p,'was-in-a-party',AGE,45); p.send(op='wait',ms=7000); p.shot('was-in-a-party-later'); tell(p.name,'seven seconds later',party=badge(p),words=js(p,WORDS)); new(p); reload(p); p.send(op='wait',ms=4000); tell(p.name,'after the reload',party=badge(p)); p.shot('was-in-a-party-reloaded')
t=[Thread(target=step,args=(inside,p)) for p in (nina,theo)]; [x.start() for x in t]; [x.join() for x in t]; members(4,'after coming back')
def names_in(p): return [d['label'] for k,d in p.nodes().items() if 'lobby.team.' in k]
def along():
    """Mara opens a room; Nina's and Theo's pages are too old for it, Ada's is not. After the reload, who sits there?"""
    cancel(mara); ada.click('station.hub.crafting'); js(nina,"window.__old='room'"); js(theo,"window.__old='room'"); 'btn.party.play' in mara.nodes() or mara.click('station.hub.simulator','btn.party.open'); mara.click('btn.party.play'); mara.until(lambda h,u:'lobby_room' in h['screen'],30)
    r=[Thread(target=expect,args=(p,'taken-along',AGE)) for p in (nina,theo)]; [x.start() for x in r]; [x.join() for x in r]
    for p in (nina,theo): new(p); reload(p); on(p,'lobby_room',40,'taken-along-after-the-reload')
    tell('host','WHO SITS THERE',names=names_in(mara))
step(along)
def ghost(p,how):
    """Comes back to the seat in the lobby with the old page, waits there, and reloads."""
    before=names_in(p); old(p,'room'); reload(p); expect(p,how,AGE,25); p.send(op='wait',ms=7000); tell(p.name,how+': what the page kept',keys=js(p,"Object.keys(localStorage).concat(Object.keys(sessionStorage))")); new(p); reload(p); on(p,'lobby_room',40,how+'-back'); t=time.time(); seen=[]
    while time.time()-t<100:
        n=names_in(mara)
        if not seen or seen[-1][1]!=n: seen.append([round(time.time()-t),n])
        if len(n)==len(before) and time.time()-t>4: break
        time.sleep(1)
    mara.shot(how+'-the-host-sees'); tell('host','SEATS '+how,before=before,seen=seen); any(len(n)>len(before) for _,n in seen) and p.problem(how+': sits there twice')
step(ghost,theo,'in-a-party')
def alone():
    for p in (nina,theo): p.click('btn.lobby.leave'); p.until(lambda h,u:'title' in h['screen'],20)
    room_=mara.nodes()['badge.lobby.room_code']['value']; theo.click('station.hub.simulator','btn.party.open'); theo.send(op='wait',ms=500); theo.click('btn.party.leave'); theo.send(op='wait',ms=1200); cancel(theo); join_window(theo,room_); on(theo,'lobby_room',30,'in-without-a-party'); ghost(theo,'without-a-party')
step(alone); done(*ALL)
