"""Knocked out in a Live Trial. Once the player does nothing, once they move the pointer (or touch) a single time. Does the line
explain itself, how long does it take, and what waits at the place they are dropped in?"""
from player import *
from threading import Thread
mara,nina=Player('host'),Player('nina',touch=True); W={'host':(1280,720),'nina':(844,390)}; LAST=time.time()+900
def setup(h):
    h.send(op='select',id='select.lobby.play_style',option='Live Trial')
    for _ in range(2): h.click('btn.lobby.add_bot'); h.send(op='wait',ms=500)
together(mara,nina,'Mara','Nina',(844,390),setup=setup); mara.shot('lobby'); start(mara,nina)
if 'match_hud' not in mara.look()[0]['screen']: mara.problem('the trial never started'); done(mara,nina)
def line(p): h,u,_=p.look(); return u.get('hud.banner.turn',{}).get('value','') or u.get('hud.banner.turn',{}).get('label',''),h
def out(t): return any(w in t for w in ('Knocked out','Dropping','Choose respawn'))
def me(g): return next((a for a in ((g or {}).get('observed') or {}).get('artificers',[]) if a.get('you')),None)
def fall(p):
    """Casts at the own feet until it is over."""
    n=0
    while time.time()<LAST:
        t,h=line(p)
        if 'post_match' in h['modals'] or 'Eliminated' in t: return None
        if out(t): return t
        p.send(op='click',id=f'btn.hud.spell.{[6,2,5,0,4][n%5]}'); n+=1; w,b=W[p.name]; g=p.game(); m=me(g)
        if not m or not g.get('view'): continue
        if p.touch: p.send(op='drag',**{'from':[w*.5,b*.4],'to':[w*.5,b*.4-40],'steps':4,'step_ms':30})
        else: x,y=p.on_screen(g,m['pos']); p.send(op='click_at',x=round(x),y=round(min(y+60,b-110)),hold_ms=60)
def play(p):
    w,b=W[p.name]
    for n,case in enumerate(('nothing','once','nothing')):
        t=fall(p)
        if t is None: return tell(p.name,'no more knockouts',after=n)
        t0=time.time(); tell(p.name,f'knocked out, then {case}',line=t)
        if case=='once':
            for _ in range(20):
                t,_h=line(p)
                if not 'Knocked out' in t: break
            tell(p.name,'the line before the one move',line=t,seconds=round(time.time()-t0,1))
            do=dict(op='drag',**{'from':[w*.5,b*.35],'to':[w*.55,b*.35],'steps':3,'step_ms':30}) if p.touch else dict(op='hover',x=w*.5,y=b*.35)
            p.film(f'{n}-moved-once',9000,300,do)
        else: p.film(f'{n}-nothing',8000,250)
        t,_h=line(p); tell(p.name,'line afterwards',line=t,seconds=round(time.time()-t0,1)); p.shot(f'{n}-after')
both=[Thread(target=play,args=(p,)) for p in (mara,nina)]
for t in both: t.start()
for t in both: t.join()
done(mara,nina)
