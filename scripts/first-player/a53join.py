"""The second tab accepts the invitations: Join on the link of one's own room, Join party on the link of one's own party, and then watches from there. What becomes of the first tab, where the match runs?"""
from a53 import *
mara,two,nina=Player('host'),Player('theo'),Player('nina',touch=True); ALL=(mara,two,nina); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); code=party(mara,((nina,'Nina',(800,360)),)); lobby(mara,(mara,nina)); choose(mara,'select.lobby.turn_timer','Unlimited'); choose(mara,'select.lobby.sudden_death','Off'); mara.click('btn.lobby.copy_link'); mara.send(op='wait',ms=500); room='/'+(js(mara,'window.__copied') or '').split('/',3)[-1]
MEM="window.__artificers_ui.snapshot().nodes['list.party.members']?.value ?? window.__artificers_ui.snapshot().nodes['list.party.members']?.label"
def says(p,seconds,tag):
    t=time.time(); line=[]
    while time.time()-t<seconds:
        s=sees(p); k=json.dumps({a:b for a,b in s.items() if a not in('tick','hashes')},ensure_ascii=False)
        if not line or line[-1][1]!=k: line.append((round(time.time()-t,1),k)); len(line)<5 and p.shot(f'{tag}-{len(line)}')
        time.sleep(.15)
    tell(p.name,'SAYS '+tag,line=line[:9]); return sees(p)
def party_of(p,tag):
    u=p.nodes(); tell(p.name,'PARTY '+tag,all={k:(d['label'],d['value']) for k,d in u.items() if 'party' in k})
def alive(tag): front(mara,tag); must(mara,True,'the first tab, '+tag); party_of(mara,tag); tell('nina','THE FRIEND '+tag,**sees(nina)); nina.shot('friend-'+tag)
def lobby_first():
    """Still in the lobby: the host opens a second tab."""
    tab(two,'/','beside-a-lobby',5); tab(two,room,'own-room-from-the-lobby',4); two.click('btn.join.confirm') if 'btn.join.confirm' in two.nodes() else None; says(two,6,'joined-own-room-in-the-lobby'); front(mara,'lobby-after'); tell('host','WHO SITS THERE',seats=[d['label'] for k,d in mara.nodes().items() if 'lobby.team.' in k]); two.send(op='shut'); time.sleep(2); tell('host','WHO SITS THERE after the second tab is closed',seats=[d['label'] for k,d in mara.nodes().items() if 'lobby.team.' in k]); 'lobby_room' in mara.look()[0]['screen'] or mara.problem('the first tab is not in its lobby any more')
def join_room():
    start(mara,nina); time.sleep(3); tab(two,room,'own-room',4); two.click('btn.join.confirm'); says(two,9,'joined-own-room'); alive('after-Join'); front(two,'second-after-Join'); two.send(op='reload',timeout_ms=60000); says(two,5,'second-reloaded'); alive('after-that-reload'); two.send(op='shut'); time.sleep(1); mara.send(op='reload',timeout_ms=60000); must(mara,True,'the first after its own reload')
def join_party():
    tab(two,'/#p='+code,'own-party',3); u=two.nodes(); 'btn.welcome.enter' in u and two.click('btn.welcome.enter'); says(two,9,'joined-own-party'); party_of(two,'second'); w='btn.party.watch' in two.nodes()
    if not w and 'station.hub.simulator' in two.nodes(): two.click('station.hub.simulator'); two.send(op='wait',ms=700); w='btn.party.watch' in two.nodes(); two.shot('portal-in-the-party')
    tell('theo','CAN WATCH?',offered=w); alive('after-Join-party'); front(two,'second-in-the-party')
    if w: two.click('btn.party.watch'); says(two,8,'watches-own-match'); alive('while-watched'); front(two,'still-watches'); two.send(op='reload',timeout_ms=60000); says(two,6,'watcher-reloaded'); must(two,False,'the watcher after a reload')
    mara.send(op='front'); mara.send(op='reload',timeout_ms=60000); must(mara,True,'the player after a reload beside that tab'); mara.shot('reloaded-beside'); mara.send(op='shut'); time.sleep(1); front(two,'the-player-is-closed'); two.send(op='reload',timeout_ms=60000); says(two,7,'watcher-reloads-after-the-player-closed'); tell('theo','SITS NOW?',it=sits(two)); two.send(op='shut'); tab(two,'/','a-fresh-tab',5); must(two,True,'a fresh tab when nobody else is open')
do(lobby_first); do(join_room); do(join_party); done(*ALL)
