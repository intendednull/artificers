"""Keep watching is pressed a few seconds before the match ends, and the summary that opens then has New Room in the same place. Three people gave up and have the summary open when the match ends. A finger lies on Keep watching, or taps while it changes. Then a friend's New Room makes theirs Join Room. Where does the footer stand on a desk?"""
from a52 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); OUT3=(nina,ada,theo); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(800,360)),(theo,'Theo',None),(ada,'Ada',(568,320)))); B='btn.post.rematch'
def begin():
    for _ in range(4):   # a friend's page follows the party into a room that is still open
        both(*[(do,lab,p) for p in ALL]); time.sleep(4)
        if all('title' in p.look()[0]['screen'] and p.look()[0]['modals'] in ('none','') for p in ALL): break
    lobby(mara,ALL); choose(mara,'select.lobby.map','The Powder Mill'); choose(mara,'select.lobby.turn_timer','30s'); choose(mara,'select.lobby.sudden_death','Off'); mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=900); start(*ALL); time.sleep(2)
    if 'match_hud' not in mara.look()[0]['screen']: raise RuntimeError('no match')
def three_give_up():
    for p in OUT3: goes_on(p,p.name+'-gave-up',give_up(p,p.name+'-gave-up'))
    [dead(p,'before the end') for p in ALL]; [foot(p,'so far') for p in OUT3[2:]]
def ends(after=2.5): time.sleep(after); mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=400); mara.click('btn.forfeit.confirm')
def still(tag,people=OUT3):
    time.sleep(1); 
    for p in people:
        h,u,_=p.look(); tell(p.name,'IS NOW '+tag,screen=h['screen'],modals=h['modals'],button=(u.get(B) or {}).get('label'),flags=(u.get(B) or {}).get('flags'))
        if 'match_hud' not in h['screen']: p.problem(f'{tag}: a new room by mistake? {h["screen"]}')
def friend(tag):
    """Nina opens the next room. The others' buttons turn while they are pressed."""
    both((press,ada,B,tag+'-join-tapped',),(press,theo,B,tag+'-join-held')) if False else None
    def nina_goes(): time.sleep(2.5); nina.click(B)
    both((nina_goes,),(do,lambda:press(ada,B,tag+'-join-tapped',taps=[0],look=1500)),(do,lambda:press(theo,B,tag+'-join-held',held=True,after=200))); nina.until(lambda h,u:'lobby_room' in h['screen'],25) or nina.problem('New Room opens none'); still(tag+' after the early taps',(ada,theo)); [dead(p,tag+' join') for p in (ada,theo)]
    for p in (ada,theo): p.click(B); p.until(lambda h,u:'lobby_room' in h['screen'],25) or p.problem('Join Room does nothing after the pause'); p.shot(tag+'-joined')
    c={p.name:(p.nodes().get('badge.lobby.room_code') or {}).get('value') for p in (nina,ada,theo)}; tell('story','THE SAME ROOM?',codes=c); len(set(c.values()))==1 or mara.problem('not the same room '+str(c))
def again():
    """A second press at the moment the summary comes back."""
    begin(); three_give_up(); both((ends,6),*[(do,lambda p=p,t=t:press(p,B,'comes-back',comes_back=t)) for p,t in zip(OUT3,(1,150,300))]); time.sleep(1)
    for p in OUT3: h,u,_=p.look(); tell(p.name,'IS NOW comes-back',screen=h['screen'],modals=h['modals']); 'match_hud' in h['screen'] or p.problem('a press just as the summary opens leaves for '+h['screen'])
def cross(a,b): return a and b and min(a[0]+a[2],b[0]+b[2])-max(a[0],b[0])>1 and min(a[1]+a[3],b[1]+b[3])-max(a[1],b[1])>1
def later():
    """The pause is over: the button works. And a notice over the open summary: where does it lie?"""
    for p in (theo,nina):
        if 'post_match' not in p.look()[0]['modals']: p.problem('no open summary for the notice'); continue
        p.shot('summary'); p.click('btn.post.export_replay'); p.send(op='wait',ms=900); u=p.nodes(); tell(p.name,'AFTER EXPORT',modals=p.look()[0]['modals'],nodes={k:(d['label'],d['value'][:60],d['bounds']) for k,d in u.items() if 'share' in k or 'toast' in k}); p.shot('export')
        for b in ('btn.share.copy_link','btn.share.copy'):
            if b in p.nodes(): p.click(b); break
        for n in range(8):
            j=js(p,"""(() => { const s = window.__artificers_ui.snapshot(), q = (b) => b && [b.x, b.y, b.w, b.h].map(Math.round); return {modals: s.open_modals, toasts: Object.entries(s.nodes).filter(([k]) => k.startsWith('toast')).map(([k, n]) => [k, n.label, q(n.bounds)]), foot: Object.entries(s.nodes).filter(([k]) => k.startsWith('btn.post')).map(([k, n]) => [k, n.enabled, q(n.bounds)])}; })()""") or {}
            hit=[(t[1],f[0]) for t in j.get('toasts',[]) for f in j.get('foot',[]) if cross(t[2],f[2])]; tell(p.name,'NOTICE',**j,over=hit); p.shot(f'notice-{n}'); hit and p.problem('a notice lies on the foot: '+str(hit[:2]))
            if j.get('toasts') and any('post_match' in m for m in j.get('modals',[])) and n>2: break
            'btn.share.close' in p.nodes() and p.click('btn.share.close'); p.send(op='wait',ms=300)
    ada.click(B); ada.until(lambda h,u:'lobby_room' in h['screen'],25) or ada.problem('New Room does nothing after the pause'); ada.shot('new-room-after-the-pause')
do(again); do(later); done(*ALL)
