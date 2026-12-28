"""A Live Trial of four friends. After a minute one of them reloads the page on a phone, in the middle of it. After more than three minutes another
one comes back. What do they see, and can they go on?"""
from player import *
from threading import Thread
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
stop=[False]; began=[0.]; since=lambda: round(time.time()-began[0],1)
def me(p): return next(((a.get('hp'),a.get('lives'),a.get('pos')) for a in p.people() if a.get('you')),None)
def cast(p,s=0):
    at=p.aim(.25)
    if not at: return False
    a,b,angle,far=at; W,H=p.game()['view']['size']; p.send(op='click',id=f'btn.hud.spell.{s}')
    if p.touch: x,y=W*.5,H*.42; p.send(op='drag',**{'from':[x,y],'to':[x-math.cos(angle)*80,y-math.sin(angle)*80],'steps':4,'step_ms':30})
    else: p.send(op='click_at',x=round(min(max(a[0]+math.cos(angle)*230,60),W-60)),y=round(min(max(a[1]+math.sin(angle)*230,90),H-120)),hold_ms=50)
    return True
def fight(p):
    while not stop[0]:
        try:
            if 'post_match' in p.look()[0]['modals']: tell(p.name,'the match is over',match_s=since()); return
            cast(p); p.send(op='wait',ms=16000)
        except Exception as e: tell(p.name,'fight: '+repr(e)); time.sleep(2)
def screen(p,what):
    h,u,_=p.look(); tell(p.name,what,match_s=since(),screen=h['screen'],modals=h['modals'],nodes={k:(d['label']+' | '+d['value'])[:140] for k,d in u.items() if any(w in k for w in ('toast','banner','timer','round.counter','party.follow','party.watch','party.play','transport'))}); p.shot(what.replace(' ','-')[:40]); return h,u
def comes_back(p,tag,limit=60):
    """Reloads the page as somebody does whose page hangs, and writes down every other screen until a match or the Lab stands still."""
    before=me(p); p.shot(tag+'-before'); t=time.time(); p.send(op='reload',timeout_ms=60000); last=None
    while time.time()-t<limit:
        h,u,_=p.look(); now=(h['screen'],h['modals'],(u.get('hud.banner.turn') or {}).get('value'),tuple(sorted(d['label'] for k,d in u.items() if 'toast' in k)))
        if now!=last: tell(p.name,f'{tag}: sees',after_s=round(time.time()-t,1),match_s=since(),screen=now[0],modals=now[1],heading=now[2],toasts=now[3]); p.shot(f'{tag}-{round(time.time()-t)}s'); last=now
        if 'match_hud' in now[0] and now[2] and 'atching' not in now[2] and 'ync' not in now[2] and (u.get('btn.hud.spell.0') or {}).get('value')=='ready': tell(p.name,f'{tag}: can play again',after_s=round(time.time()-t,1),before=before,after=me(p)); return True
        if 'title' in now[0] and time.time()-t>12: return False
        p.send(op='wait',ms=250)
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
for p,name,size in ((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))): first_visit(p,name,'/#p='+code,size)
mara.until(lambda h,u:'4/8' in u.get('badge.party.status',{'value':''})['value'],60); mara.click('btn.party.play')
for p in ALL: p.until(lambda h,u:'lobby_room' in h['screen'],40)
def choose(k,v):
    r=mara.send(op='select',id=k,option=v); mara.send(op='wait',ms=1500); got=(mara.nodes().get(k) or {}).get('value')
    if got!=v: mara.problem(f'cannot choose {v}: {k} says {got}, {str(r)[:200]}')
choose('select.lobby.play_style','Live Trial'); mara.click('btn.lobby.toggle_rules'); choose('select.lobby.sudden_death','Off'); mara.shot('the-rules'); mara.click('btn.lobby.toggle_rules')
start(*ALL); began[0]=time.time(); tell('story','the trial begins'); f=[Thread(target=fight,args=(p,)) for p in (mara,theo)]; [x.start() for x in f]
time.sleep(max(0,began[0]+60-time.time())); screen(nina,'a minute in')
if comes_back(nina,'reload'): cast(nina); nina.film('casts-after-the-reload',4000,300); screen(nina,'after the reload'); mara.look()
else: nina.problem('is not back in the trial')
time.sleep(max(0,began[0]+200-time.time())); screen(ada,'more than three minutes in')
if comes_back(ada,'late',30): tell('ada','is back even after more than three minutes')
h,u=screen(ada,'after coming back late'); notice=[d['label'] for k,d in u.items() if 'late_return' in k]; tell('ada','THE NOTICE',nodes=notice)
ada.send(op='wait',ms=6000); screen(ada,'some seconds later'); screen(nina,'how the others see it')
if 'btn.party.watch' in ada.nodes(): ada.click('btn.party.watch'); ada.send(op='wait',ms=5000); screen(ada,'watches instead')
stop[0]=True; [x.join() for x in f]
for p in (nina,theo): 'btn.hud.pause' in p.nodes() and (p.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'),p.send(op='wait',ms=1000))
mara.until(lambda h,u:'post_match' in h['modals'],130) or mara.problem('the trial never ends'); screen(mara,'the end'); done(*ALL)
