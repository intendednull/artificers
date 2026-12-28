"""Create Room on a phone: does "Choose a map" stand in the way? Watched closely from the first moment. Then the hint of the cast log, on two sizes."""
from a45 import *
nina,ada,mara=Player('nina',touch=True),Player('ada',touch=True),Player('host')
def watch_room(p,tag,seconds=12):
    t=time.time(); last=None; seen=[]
    while time.time()-t<seconds:
        h,u,_=p.look(); s=u.get('btn.lobby.start_match') or {}; now_=(h['screen'],h['modals'],(u.get('select.lobby.map') or {}).get('value'),s.get('flags'),tuple(d['label']+' '+d['value'] for k,d in u.items() if k.startswith('err.') or 'toast' in k or 'opening' in k or 'syncing' in k))
        if now_!=last: seen.append((round(time.time()-t,2),*now_)); p.shot(f'{tag}-{len(seen)}'); last=now_
        time.sleep(.05)
    tell(p.name,tag+': THE NEW ROOM',changes=seen); stays=max([(seen[i+1][0] if i+1<len(seen) else seconds)-x[0] for i,x in enumerate(seen) if 'Choose a map' in str(x)] or [0]); tell(p.name,tag+': "Choose a map" stays',seconds=round(stays,2)); stays>1 and p.problem(tag+': "Choose a map" stays longer than a second'); return seen
def one(a):
    p,name,size=a
    if size: first_visit(p,name,'/',size)
    else: p.look()
    for k in range(1):
        p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=500); 'btn.create.confirm' in p.nodes() and p.click('btn.create.confirm'); watch_room(p,f'room {k+1}',7)
        if k==0: p.click('btn.lobby.add_bot'); p.send(op='wait',ms=900); start(p); p.until(lambda h,u:'match_hud' in h['screen'],20) or p.problem('the match does not start'); p.shot('match-has-started'); p.send(op='wait',ms=1500); p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=500); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm'); p.until(lambda h,u:'post_match' in h['modals'],40); p.click('btn.post.main_menu')
        else: p.click('btn.lobby.leave')
        p.until(lambda h,u:'title' in h['screen'],20)
def go(f,A):
    t=[Thread(target=f,args=(a,)) for a in A]; [x.start() for x in t]; [x.join() for x in t]
go(one,((nina,'Nina',(667,375)),(ada,'Ada',(640,360)),(mara,'Mara',None)))
def tip(p): return js(p,'window.__artificers_ui.view().tooltip ?? null')
def hint(a):
    p,_,(W,H)=a; p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],30); start(p)
    for k in range(3):
        if p.my_turn(60): p.cast((5,4,6)[k],f'cast-{k}',power=.7,ms=3500,every=1000)
    p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=700); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm'); p.until(lambda h,u:'post_match' in h['modals'],40); p.send(op='wait',ms=1200); p.shot('summary')
    p.send(op='drag',**{'from':[W*.5,H*.62],'to':[W*.5,H*.25],'steps':8,'step_ms':30,'hold_end_ms':250}); p.send(op='wait',ms=900); p.shot('HINT'); b=box_(p.nodes().get('panel.post.cast_log') or {}); x,y=(b[0]+b[2]/2,b[1]+b[3]/2) if b else (W*.5,H*.7)
    for ms,name in ((900,'a short hold'),(6000,'a long hold')):
        t=time.time(); p.post(op='drag',**{'from':[x,y],'to':[x,y+1],'steps':2,'step_ms':10,'hold_end_ms':ms}); p.answer(30); up=time.time()-t; still=tip(p); p.shot(name.replace(' ','-')+'-as-the-finger-leaves'); gone=None
        while time.time()-t<up+16:
            if not tip(p): gone=time.time()-t-up; break
            p.send(op='wait',ms=150)
        tell(p.name,'HOLD '+name,finger_s=round(up,1),there_when_finger_leaves=bool(still),stays_after_s=round(gone,1) if gone is not None else 'over 16',text=still); still or p.problem(name+': no explanation'); p.send(op='wait',ms=600)
def box_(d): return tuple(map(int,d['bounds'].split(','))) if ',' in (d.get('bounds') or '') else None
go(hint,((nina,'Nina',(667,375)),(ada,'Ada',(640,360))))
mara.click('station.hub.simulator','btn.title.sandbox'); mara.until(lambda h,u:'match_hud' in h['screen'],30); mara.send(op='wait',ms=2000); mara.shot('desktop-practice'); done(nina,ada,mara)
