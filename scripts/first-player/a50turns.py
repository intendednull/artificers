"""A match in turns of three with a watcher, a reload, a turned phone, another window size, and the match after it."""
from a50 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); SIT=(mara,nina,theo); ready50(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
party(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(640,360)))); ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.turn_timer','20s')
def match(tag,casts,watch):
    start(*SIT); time.sleep(1); [do(truth,p,tag+'-begins') for p in SIT]; watch and do(watches,ada,tag+'-ada-watches'); t=time.time(); n=0; last=None
    while time.time()-t<420 and n<casts and not any(over(p) for p in SIT):
        for p in SIT:
            h=p.look()[0]
            if h['turn_phase']=='action' and h['whose_turn']=='Your Turn' and last!=(p.name,p.game().get('turn')):
                last=(p.name,p.game().get('turn')); c=cooling(p); k=n//3
                # Chooses one after another as somebody does who looks around, then a ready one.
                seen=[]
                for s in (1,3,0): p.send(op='click',id=f'btn.hud.spell.{s}',force=True); p.send(op='wait',ms=150); u=p.nodes(); seen.append((s,[i for i in range(7) if 'selected' in (u.get(f'btn.hud.spell.{i}') or {'flags':''})['flags']],(u.get('hud.selected_spell') or {}).get('value')))
                tell(p.name,f'{tag} turn {n}: chooses',cooling=c,seen=seen); do(truth,p,f'{tag}-chosen-{n}')
                if c and p in (nina,theo) and k in (1,2): do(hold,p,c[0],f'{tag}-{n}',3200)
                s=next((s for s in (6,5,2,4,3,0) if s not in c),0); p.cast(s,f'{tag}-{n}',power=.8,ms=2500,every=250); q=next(x for x in SIT if x is not p); do(truth,p,f'{tag}-after-{n}'); do(truth,q,f'{tag}-other-{n}'); watch and n%2 and do(truth,ada,f'{tag}-watch-{n}'); n+=1
                if n==4: nina.send(op='reload',timeout_ms=60000); on(nina,'match_hud',40,tag+'-nina-reloads'); do(truth,nina,tag+'-reloaded')
                if n==5: do(turned,nina,390,844,tag+'-nina-turned'); do(turned,theo,1024,600,tag+'-theo-smaller'); do(turned,mara,1600,900,tag+'-mara-larger')
        time.sleep(.3)
    [do(bad,p,tag) for p in (ALL if watch else SIT)]; do(all_give_up,mara,(nina,theo)); do(result,*SIT)
do(match,'first',9,True)
def again():
    mara.click('btn.post.rematch'); mara.until(lambda h,u:'lobby_room' in h['screen'],30) or mara.problem('no new room'); time.sleep(3)
    for p in (nina,theo): 'btn.post.rematch' in p.nodes() and p.click('btn.post.rematch'); p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('is not in the new room')
    'btn.post.main_menu' in ada.nodes() and ada.click('btn.post.main_menu'); [p.shot('new-room') for p in ALL]; match('second',6,False)
do(again); done(*ALL)
