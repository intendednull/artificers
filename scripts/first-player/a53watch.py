"""A closed tab in the lobby; then the second tab accepts the invitations: Join on the link of one's own room, Join party on the link of one's own party, and then watches from there. What becomes of the first tab, where the match runs?"""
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
def ghost():
    """The second tab sits in the lobby too, and is closed. How long does its seat stay?"""
    two.send(op='open',path=room,timeout_ms=90000); two.click('btn.join.confirm'); two.until(lambda h,u:'lobby_room' in h['screen'],20); time.sleep(1); two.shot('two-of-me'); two.send(op='shut'); t=time.time(); seen=[]
    while time.time()-t<100:
        a=js(nina,"Object.entries(window.__artificers_ui.snapshot().nodes).filter(([k]) => k.startsWith('btn.lobby.team.')).map(([, b]) => b.label)") or []
        if not seen or seen[-1][1]!=a: seen.append([round(time.time()-t,1),a])
        if len(a)<3 and time.time()-t>1: break
        time.sleep(.5)
    tell('nina','THE SEAT OF THE CLOSED TAB',seen=seen); mara.send(op='front'); mara.send(op='wait',ms=500); tell('host','STILL THE HOST?',start='btn.lobby.start_match' in mara.nodes()); mara.shot('host-after-that')
def begin():
    for p in (mara,nina): p.click('btn.lobby.toggle_ready') if (p.nodes().get('btn.lobby.toggle_ready') or {}).get('value')!='Ready' else None
    time.sleep(1.5); b=next((p for p in (mara,nina) if 'btn.lobby.start_match' in p.nodes()),mara); b.click('btn.lobby.start_match'); [p.until(lambda h,u:'match_hud' in h['screen'],30) for p in (mara,nina)]; time.sleep(3)
def join_party():
    tab(two,'/#p='+code,'own-party',3); u=two.nodes(); 'btn.welcome.enter' in u and two.click('btn.welcome.enter'); says(two,9,'joined-own-party'); party_of(two,'second'); w='btn.party.watch' in two.nodes()
    if not w and 'station.hub.simulator' in two.nodes(): two.click('station.hub.simulator'); two.send(op='wait',ms=700); w='btn.party.watch' in two.nodes(); two.shot('portal-in-the-party')
    tell('theo','CAN WATCH?',offered=w); alive('after-Join-party'); front(two,'second-in-the-party')
    if w: two.click('btn.party.watch'); says(two,8,'watches-own-match'); alive('while-watched'); front(two,'still-watches'); two.send(op='reload',timeout_ms=60000); says(two,6,'watcher-reloaded'); must(two,False,'the watcher after a reload')
    mara.send(op='front'); mara.send(op='reload',timeout_ms=60000); must(mara,True,'the player after a reload beside that tab'); mara.shot('reloaded-beside'); mara.send(op='shut'); time.sleep(1); front(two,'the-player-is-closed'); two.send(op='reload',timeout_ms=60000); says(two,7,'watcher-reloads-after-the-player-closed'); tell('theo','SITS NOW?',it=sits(two)); two.send(op='shut'); tab(two,'/','a-fresh-tab',5); must(two,True,'a fresh tab when nobody else is open')
do(begin); 'match_hud' in mara.look()[0]['screen'] and do(join_party); done(*ALL)
