"""The top bar of a Live Trial on a phone in every state, on two sizes with and without cutouts. Nina plays, Ada watches."""
from a45 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True); mara.H=720
SIZES=[(w,h,c) for w,h in ((667,375),(640,360)) for c in (0,44,59)]; BAR=('hud.banner','hud.timer','hud.round','hud.wind','hud.net','btn.hud.pause','btn.feedback','btn.hud.leave','btn.hud.watchers','btn.hud.follow','hud.toast'); found={}
def box(d): return tuple(map(int,d['bounds'].split(','))) if ',' in d['bounds'] else None
def bar(p,state_,sizes=SIZES,shots=True):
    for w,h,c in sizes:
        p.send(op='viewport',w=w,h=h); p.send(op='cutouts',side=c,bottom=21 if c else 0); p.send(op='wait',ms=250); H,u,_=p.look(); b=(u.get('hud.banner.turn') or {}).get('value') or ''; B={k:box(d) for k,d in u.items() if k.startswith(BAR) and box(d)}; bad=[]
        top={k:v for k,v in B.items() if v[1]<60}; names=list(top)
        for i,k in enumerate(names):
            x,y,ww,hh=top[k]
            if x<c-1 or x+ww>w-c+1: bad.append(f'{k} outside {top[k]}')
            for j in names[:i]:
                X,Y,WW,HH=top[j]
                if x<X+WW-1 and X<x+ww-1 and y<Y+HH-1 and Y<y+hh-1: bad.append(f'{k} over {j}')
        if (B.get('hud.banner.turn') or (0,0,0,0))[3]>40: bad.append('two lines? '+str(B['hud.banner.turn']))
        key=f'{state_} {w}x{h} cut {c}'; tell(p.name,'BAR '+key,screen=H['screen'],banner=b,bar=B,bad=bad); found.setdefault(state_,set()).add(b); shots and p.shot(f'{state_}-{w}-{c}'.replace(' ','-')); bad and p.problem('BAR '+key+': '+'; '.join(bad)[:260])
def full(p): p.send(op='viewport',w=667,h=375); p.send(op='cutouts',side=0)
code=room(mara,((nina,'Nina',(667,375)),),BOOK); first_visit(ada,'Ada','/#p='+code,(667,375)); ada.H=375
mara.until(lambda h,u:'3/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],40); ada.click('station.hub.crafting')   # Ada is busy and doesn't come along
begin(mara,(mara,nina),'Gallows Bridges',live=True); time.sleep(4); bar(nina,'playing'); mara.shot('desktop-live')
ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,30) and (ada.click('btn.party.watch'),ada.until(lambda h,u:'match_hud' in h['screen'],40),time.sleep(4),bar(ada,'watching'))
for k,part in enumerate((SIZES[:3],SIZES[3:],SIZES)):   # down, and idle until the game drops one in
    full(nina); a=nina.send(op='knock_out',ms=120000,timeout_ms=140000)
    if not a.get('ok'): nina.problem('is not knocked out: '+str(a.get('error'))[:150]); break
    t=time.time()
    while time.time()-t<11:
        n=nina.nodes(); b=(n.get('hud.banner.turn') or {}).get('value') or ''
        if 'espawn' in b or 'ropping' in b: bar(nina,'choosing' if 'espawn' in b else 'dropping',part if k<2 else SIZES[1:2]+SIZES[4:6],True)
        elif 'nocked' not in b and k and time.time()-t>4: break
        else: nina.send(op='wait',ms=120)
full(nina); time.sleep(1); nina.post(op='reload',timeout_ms=60000); time.sleep(.5); nina.answer(90); t=time.time(); seen=set()
while time.time()-t<25:
    b=(nina.nodes().get('hud.banner.turn') or {}).get('value') or ''
    if 'atching' in b: bar(nina,'catching up',[SIZES[len(seen)%6]]); seen.add(len(seen))
    elif seen: break
    nina.send(op='wait',ms=60)
seen or nina.problem('saw no catching up'); tell('story','WORDS SEEN',**{k.replace(' ','_'):sorted(v) for k,v in found.items()}); bar(nina,'after the reload',SIZES[2:3]+SIZES[5:]); all_give_up(mara,(nina,)); done(mara,nina,ada)
