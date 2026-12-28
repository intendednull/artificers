"""An outdated page without a party: at a desk and on a phone. What still works, what doesn't, and does Reload put it right?"""
from a49 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(mara)
mara.send(op='reload',timeout_ms=60000); mara.look(); mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=700); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); code=mara.nodes()['badge.lobby.room_code']['value']
def windows(p,tag):
    """Create Room and Join say why they cannot help, and offer the direct way."""
    for opener,confirm,direct,cancel_,err in (('btn.title.create_room','btn.create.confirm','btn.create.p2p_host','btn.create.cancel','err.create.server_failed'),('btn.title.join_room','btn.join.confirm','btn.join.p2p_join','btn.join.cancel','err.join.not_found')):
        p.click('station.hub.simulator',opener); p.send(op='wait',ms=700); expect(p,f'{tag}-{opener[10:]}',AGE,5); u=p.nodes(); f=lambda k:(u.get(k) or {'flags':'missing'})['flags']; bad=[]
        if 'disabled' not in f(confirm): bad.append(confirm+' can be pressed')
        if 'disabled' in f(direct) or f(direct)=='missing': bad.append(direct+' is '+f(direct))
        if 'btn.page.reload' in u: bad.append('Reload lies over the window')
        tell(p.name,f'{tag}: {opener}',confirm=f(confirm),direct=f(direct),err=(u.get(err) or {}).get('label'),bad=bad); bad and p.problem(f'{tag} {opener}: {bad}'); p.click(cancel_); p.send(op='wait',ms=600); home(p)
def alone(p,name,size):
    first_visit(p,name,'/',size); p.H=size[1] if size else 720; noline(p,'before'); old(p,'room'); reload(p); noline(p,'the-old-page-knows-nothing-yet')
    if p is theo: p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=700); p.click('btn.create.confirm'); expect(p,'refused-in-create-room',AGE)
    else: join_window(p,code); expect(p,'refused-in-join-room',AGE)
    home(p); line(p,'in-the-lab'); time.sleep(12); line(p,'twelve-seconds-later',3); do(windows,p,'outdated')
    if size:
        for w,h,c in ((640,360,59),(667,375,44),(640,360,0)): p.send(op='viewport',w=w,h=h); p.send(op='cutouts',side=c,bottom=21 if c else 0); p.send(op='wait',ms=500); line(p,f'line-{w}-{c}',4)
    line(p,'after-the-windows',5)
    for d in ('KeyD','KeyA'): p.touch or p.send(op='key',key=d,hold_ms=900)
    p.touch or line(p,'after-a-walk',3)
    p.click('station.hub.simulator','btn.title.sandbox'); on(p,'match_hud',40,'practice-alone'); p.send(op='wait',ms=1500); w=js(p,WORDS); tell(p.name,'in Practice',words=w['words']); 'btn.page.reload' in p.nodes() and p.problem('Reload in Practice'); p.click('btn.practice.return_lab') if 'btn.practice.return_lab' in p.nodes() else p.problem('no way back from Practice'); line(p,'back-from-practice')
    p.click('station.hub.simulator','btn.title.quick_duel'); on(p,'lobby_room',30,'quick-duel'); start(p); p.until(lambda h,u:h['whose_turn']=='Your Turn' and h['turn_phase']=='action',60) and p.cast(0,'duel-cast',ms=3000,every=500); p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=600); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm'); p.until(lambda h,u:'post_match' in h['modals'],60); p.shot('duel-summary'); home(p); line(p,'back-from-the-duel')
both((do,alone,theo,'Theo',None),(do,alone,nina,'Nina',(640,360)))
def direct():
    """Two outdated pages play directly, without a server."""
    i=p2p_host(theo); p2p_join(nina); a=answer(nina,i); accept(theo,a); on(nina,'lobby_room',60,'direct-guest'); theo.until(lambda h,u:'lobby_room' in h['screen'],20); 'btn.p2p.close' in theo.nodes() and theo.click('btn.p2p.close'); theo.send(op='wait',ms=1500); theo.shot('direct-host'); tell('theo','THE DIRECT ROOM',names=seats(theo),guest=seats(nina)); start(theo,nina); on(nina,'match_hud',40,'direct-match'); time.sleep(3); theo.shot('direct-match-host'); give_up(nina,'direct-end'); [home(p) for p in (nina,theo)]; [line(p,'back-from-the-direct-match') for p in (theo,nina)]
do(direct); [do(home,p) for p in (theo,nina)]
def last_reload(p):
    new(p); press_reload(p,'in-the-lab'); p.send(op='wait',ms=1500); noline(p,'after-the-reload'); p.click('station.hub.simulator','btn.title.join_room'); p.send(op='wait',ms=700); u=p.nodes(); tell(p.name,'Join Room afterwards',nodes={k:(d['label'],d['value'],d['flags']) for k,d in u.items() if 'join' in k}); p.type('input.join.room_code',code); p.click('btn.join.confirm'); on(p,'lobby_room',30,'is-in')
both((do,last_reload,theo),(do,last_reload,nina)); mara.shot('all-in'); tell('host','WHO IS IN',names=seats(mara))
def still_old():
    """Reload that still brings the old page: a server that is only half replaced."""
    first_visit(ada,'Ada','/',(667,375)); ada.H=375; old(ada,'room'); reload(ada); join_window(ada,code); expect(ada,'refused',AGE); home(ada); line(ada,'ada-in-the-lab'); press_reload(ada,'still-old'); ada.send(op='wait',ms=1500); noline(ada,'reloaded-and-still-old'); join_window(ada,code); expect(ada,'refused-again',AGE); home(ada); line(ada,'line-again'); new(ada); press_reload(ada,'now-new'); join_window(ada,code); on(ada,'lobby_room',30,'ada-is-in')
do(still_old); done(*ALL)
