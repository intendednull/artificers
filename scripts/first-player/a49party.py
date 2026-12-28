"""An outdated page in a party, in a lobby, in a match and while watching. Nobody presses anything but the game's own Reload."""
from a49 import *
LIVE=os.environ.get('LIVE49')=='1'; mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
code=party(mara,((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375))))
def seat(p): g=p.game(); return dict(me=mine(p,g),tick=g.get('tick'),turn=g.get('turn'))
def cut(p,at='room'): js(p,f"window.__old='{at}'"); tell(p.name,'the server changes',cut=js(p,f"window.__cut('{at}')"))
def panel(p,tag):
    """The party's own window on an outdated page."""
    if 'btn.party.open' not in p.nodes(): p.click('station.hub.simulator')
    p.click('btn.party.open'); p.send(op='wait',ms=800); u=p.nodes(); p.shot(tag+'-party-window'); tell(p.name,tag+': THE PARTY WINDOW',buttons={k:d['label']+' '+d['flags'] for k,d in u.items() if 'party' in k}); bad=[k for k in BANNED if k in u]; bad and p.problem(f'{tag}: the party window offers {bad}'); home(p)
def fresh(p,tag): press_reload(p,tag); p.send(op='wait',ms=2500)
def names_settle(before,tag,p,limit=100):
    t=time.time(); seen=[]
    while time.time()-t<limit:
        n=seats(mara)
        if not seen or seen[-1][1]!=n: seen.append([round(time.time()-t),n])
        if len(n)==len(before) and time.time()-t>5: break
        time.sleep(1)
    mara.shot(tag+'-host-sees'); tell('host','SEATS '+tag,before=before,seen=seen); any(len(n)>len(before) for _,n in seen) and p.problem(tag+': sits there twice')
def lobby_refused(p):
    before=seats(mara); cut(p); line(p,'thrown-out-of-the-lobby',60); time.sleep(12); line(p,'lobby-later',3); panel(p,'lobby'); line(p,'lobby-after-the-window',4); fresh(p,'to-the-lobby'); on(p,'lobby_room',40,'lobby-seat-again'); names_settle(before,'lobby-'+p.name,p)
ada.click('station.hub.crafting'); lobby(mara,(mara,nina,theo)); LIVE and choose(mara,'select.lobby.play_style','Live Trial'); LIVE or choose(mara,'select.lobby.turn_timer','15s'); choose(mara,'select.lobby.sudden_death','Off')
do(lobby_refused,nina); do(lobby_refused,theo); start(mara,nina,theo); time.sleep(3)
def match_refused(p):
    b=seat(p); cut(p); line(p,'thrown-out-of-the-match',60); time.sleep(6); line(p,'match-later',3); panel(p,'match'); fresh(p,'to-the-match'); on(p,'match_hud',40,'match-seat-again'); p.send(op='wait',ms=1500); a=seat(p); tell(p.name,'THE SAME SEAT',before=b,after=a,seats=len(p.people())); a['me'] or p.problem('back without a body')
def watcher():
    js(ada,"window.__old='room'"); 'btn.craft.cancel' in ada.nodes() and ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,40) or ada.problem('is not offered to watch'); ada.shot('may-watch'); ada.click('btn.party.watch'); line(ada,'wants-to-watch',30); time.sleep(8); line(ada,'watch-later',3); panel(ada,'watcher'); fresh(ada,'to-watch'); ada.until(lambda h,u:'btn.party.watch' in u,40) or ada.problem('Watch does not come back'); ada.shot('watch-is-back'); ada.click('btn.party.watch'); on(ada,'match_hud',40,'watches'); time.sleep(2); cut(ada); line(ada,'was-watching',60); fresh(ada,'to-watch-again'); ada.until(lambda h,u:'btn.party.watch' in u,40) and ada.click('btn.party.watch'); on(ada,'match_hud',40,'watches-again')
both((do,match_refused,nina),(do,watcher)); do(match_refused,theo)
all_give_up(mara,(nina,theo)); [p.until(lambda h,u:'post_match' in h['modals'],60) for p in (nina,theo)]; [p.shot('the-end') for p in ALL]
back(ALL)
def countdown():
    """Mara opens the next room. Theo's page and Nina's were refused before; the banner "Joining in 3" must not come, and nobody is taken along."""
    for p in (nina,theo): js(p,"window.__old='room'"); join_window(p,'QQQQQ2'); expect(p,'refused-before-the-room',AGE); home(p); line(p,'waits-in-the-lab')
    both((theo.film,'the-next-room',12000,200),(nina.film,'the-next-room',12000,250),(open_room,)); [line(p,'the-party-has-a-room',4) for p in (nina,theo)]; [tell(p.name,'during the countdown',seen=sorted({k for e in rec(p) for k in [e['screen']]})) for p in (nina,theo)]; tell('host','WHO SITS THERE',names=seats(mara)); do(panel,theo,'room-open'); do(panel,nina,'room-open')
    for p in (nina,theo): fresh(p,'to-the-room'); on(p,'lobby_room',40,'taken-along-after-the-reload')
    tell('host','WHO SITS THERE NOW',names=seats(mara)); mara.shot('all-in-the-next-room')
def open_room():
    'btn.party.play' in mara.nodes() or mara.click('station.hub.simulator','btn.party.open'); mara.send(op='wait',ms=600); mara.click('btn.party.play'); mara.until(lambda h,u:'lobby_room' in h['screen'],30)
do(countdown)
def practice_friend():
    """A friend is in Practice; an outdated page must not offer to join there. And the leader's own page is outdated."""
    for p in ALL: home(p)
    theo.click('station.hub.simulator','btn.title.sandbox'); on(theo,'match_hud',40,'theo-in-practice'); js(nina,"window.__old='room'"); time.sleep(2); u=nina.nodes(); nina.click('station.hub.simulator'); nina.send(op='wait',ms=600); nina.shot('practice-before'); tell('nina','the simulator window before',buttons={k:d['label'] for k,d in nina.nodes().items() if k.startswith('btn.title')}); home(nina); join_window(nina,'QQQQQ2'); expect(nina,'refused-while-theo-practises',AGE); home(nina); line(nina,'theo-practises'); nina.click('station.hub.simulator'); nina.send(op='wait',ms=600); nina.shot('practice-outdated'); t={k:d['label'] for k,d in nina.nodes().items() if k.startswith('btn.title')}; tell('nina','THE SIMULATOR WINDOW, OUTDATED',buttons=t); any('Join' in v and 'Practice' in v for v in t.values()) and nina.problem('offers to join a friend in Practice'); nina.click('btn.title.sandbox'); on(nina,'match_hud',40,'nina-practises'); time.sleep(3); tell('nina','is alone there',people=len(nina.people()),reconnects=js(nina,'window.__hellos')); home(nina); line(nina,'back-from-practice')
    js(mara,"window.__old='room'"); join_window(mara,'QQQQQ2'); expect(mara,'the-leader-is-refused',AGE); home(mara); line(mara,'the-leader'); panel(mara,'leader'); mara.click('station.hub.simulator','btn.title.quick_duel'); on(mara,'lobby_room',30,'leader-quick-duel'); tell('host','a Quick Duel of an outdated leader',names=seats(mara)); home(mara); line(mara,'leader-again'); fresh(mara,'leader'); noline(mara,'leader-after-the-reload'); mara.until(lambda h,u:'4/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],40) or mara.problem('the party is not whole after the reload')
do(practice_friend); done(*ALL)
