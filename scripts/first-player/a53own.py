"""While the first tab is in a match, the second opens a room of its own, or a duel against a bot. Does a reload of the first still lead back into its match?"""
from a53 import *
mara,two,nina=Player('host'),Player('theo'),Player('nina',touch=True); ALL=(mara,two,nina); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(nina,'Nina','/',(800,360))
def match_():
    for p in (mara,nina): p.send(op='front'); lab(p)
    mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=600); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); c=mara.nodes()['badge.lobby.room_code']['value']; join_window(nina,c); nina.until(lambda h,u:'lobby_room' in h['screen'],30); choose(mara,'select.lobby.turn_timer','Unlimited'); choose(mara,'select.lobby.sudden_death','Off'); start(mara,nina); time.sleep(3); return c
def case(tag,what,leave):
    c=match_(); tab(two,'/',tag,4); lab(two); two.click('station.hub.simulator'); two.send(op='wait',ms=600)
    if what=='room': two.click('btn.title.create_room'); two.send(op='wait',ms=600); two.click('btn.create.confirm'); two.until(lambda h,u:'lobby_room' in h['screen'],30)
    else: u=two.nodes(); b=next((k for k,d in u.items() if d['label']=='Live Trial' and k.startswith('btn.')),'btn.title.sandbox'); tell('theo','plays alone with',button=b); two.click(b); two.until(lambda h,u:'match_hud' in h['screen'],30)
    time.sleep(2); two.shot(tag+'-second'); tell('theo','THE SECOND '+tag,**sees(two)); front(mara,tag+'-first'); must(mara,True,tag+': the first goes on')
    if leave: two.send(op='front'); lab(two); tell('theo','has left again',**sees(two)); mara.send(op='front')
    mara.send(op='reload',timeout_ms=60000); t=time.time(); line=[]
    while time.time()-t<8:
        s=sees(mara); k=json.dumps({a:b for a,b in s.items() if a not in('tick','hashes')},ensure_ascii=False)
        if not line or line[-1][1]!=k: line.append((round(time.time()-t,1),k)); len(line)<4 and mara.shot(f'{tag}-reloaded-{len(line)}')
        time.sleep(.15)
    tell('host','THE FIRST RELOADS '+tag,line=line); ok=sits(mara); tell('story','DOES THE FIRST GET BACK? '+tag,back=ok,friend=sees(nina))
    if not ok:
        join_window(mara,c) if 'title' in mara.look()[0]['screen'] else None; time.sleep(5); mara.shot(tag+'-tries-the-code'); tell('host','TRIES THE CODE '+tag,**sees(mara),buttons={k:d['label'] for k,d in mara.nodes().items() if k.startswith('btn.')})
    two.send(op='shut')
do(case,'own-room','room',False); do(case,'own-room-left','room',True); do(case,'alone','alone',False); done(*ALL)
