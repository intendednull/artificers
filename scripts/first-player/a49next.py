"""An outdated page in a party that goes on without it: the next room with its countdown, a friend in Practice, and a leader whose own page is outdated."""
from a49 import *
LIVE=os.environ.get('LIVE49')=='1'; mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
code=party(mara,((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375))))
def seat(p): g=p.game(); return dict(me=mine(p,g),tick=g.get('tick'),turn=g.get('turn'))
def panel(p,tag):
    """The party's own window on an outdated page."""
    if 'btn.party.open' not in p.nodes(): p.click('station.hub.simulator')
    p.click('btn.party.open'); p.send(op='wait',ms=800); u=p.nodes(); p.shot(tag+'-party-window'); tell(p.name,tag+': THE PARTY WINDOW',buttons={k:d['label']+' '+d['flags'] for k,d in u.items() if 'party' in k}); bad=[k for k in BANNED if k in u]; bad and p.problem(f'{tag}: the party window offers {bad}'); home(p)
def fresh(p,tag): press_reload(p,tag); p.send(op='wait',ms=2500)
def refuse(p,tag):
    """The server only says it to a page that asks for a room: she tries to make one."""
    js(p,"window.__old='room'"); p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=700); p.click('btn.create.confirm'); expect(p,tag,AGE); home(p)
def whole(p,k,tag): t=[p.nodes().get('badge.party.code'),p.look()[1].get('btn.party.open')]; p.shot(tag+'-party'); tell(p.name,tag+': the party',badge=t); panel_(p,k,tag)
def panel_(p,k,tag): p.click('btn.party.open') if 'btn.party.open' in p.nodes() else p.click('station.hub.simulator','btn.party.open'); p.until(lambda h,u:f'{k}/8' in (u.get('badge.party.status') or {'value':''})['value'],40) or p.problem(f'{tag}: not {k} in the party'); p.shot(tag+'-party-window'); home(p)
def countdown():
    """Mara opens the next room. Theo's page and Nina's were refused before; the banner "Joining in 3" must not come, and nobody is taken along."""
    for p in (nina,theo): refuse(p,'refused-before-the-room'); line(p,'waits-in-the-lab')
    both((theo.film,'the-next-room',12000,200),(nina.film,'the-next-room',12000,250),(open_room,)); [line(p,'the-party-has-a-room',4) for p in (nina,theo)]; [tell(p.name,'during the countdown',seen=sorted({k for e in rec(p) for k in [e['screen']]})) for p in (nina,theo)]; tell('host','WHO SITS THERE',names=seats(mara)); do(panel,theo,'room-open'); do(panel,nina,'room-open')
    for p in (nina,theo): fresh(p,'to-the-room'); on(p,'lobby_room',40,'taken-along-after-the-reload')
    tell('host','WHO SITS THERE NOW',names=seats(mara)); mara.shot('all-in-the-next-room')
def open_room():
    'btn.party.play' in mara.nodes() or mara.click('station.hub.simulator','btn.party.open'); mara.send(op='wait',ms=600); mara.click('btn.party.play'); mara.until(lambda h,u:'lobby_room' in h['screen'],30)
do(countdown)
def practice_friend():
    """A friend is in Practice; an outdated page must not offer to join there. And the leader's own page is outdated."""
    for p in ALL: home(p)
    theo.click('station.hub.simulator','btn.title.sandbox'); on(theo,'match_hud',40,'theo-in-practice'); time.sleep(4); u=nina.nodes(); nina.click('station.hub.simulator'); nina.send(op='wait',ms=600); nina.shot('practice-before'); tell('nina','the simulator window before',buttons={k:d['label'] for k,d in nina.nodes().items() if k.startswith('btn.title')}); home(nina); refuse(nina,'refused-while-theo-practises'); line(nina,'theo-practises'); nina.click('station.hub.simulator'); nina.send(op='wait',ms=600); nina.shot('practice-outdated'); t={k:d['label'] for k,d in nina.nodes().items() if k.startswith('btn.title')}; tell('nina','THE SIMULATOR WINDOW, OUTDATED',buttons=t); any('Join' in v and 'Practice' in v for v in t.values()) and nina.problem('offers to join a friend in Practice'); nina.click('btn.title.sandbox'); on(nina,'match_hud',40,'nina-practises'); time.sleep(3); tell('nina','is alone there',people=len(nina.people()),reconnects=js(nina,'window.__hellos')); home(nina); line(nina,'back-from-practice')
    refuse(mara,'the-leader-is-refused'); line(mara,'the-leader'); panel(mara,'leader'); mara.click('station.hub.simulator','btn.title.quick_duel'); on(mara,'lobby_room',30,'leader-quick-duel'); mara.shot('leader-duel-lobby'); tell('host','a Quick Duel of an outdated leader',names=seats(mara)); home(mara); line(mara,'leader-again'); fresh(mara,'leader'); noline(mara,'leader-after-the-reload'); whole(mara,4,'leader-after-the-reload')
do(practice_friend); done(*ALL)
