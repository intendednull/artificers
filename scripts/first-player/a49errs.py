"""Every error of Create Room and Join Room, on phones with and without cutouts, one and two at once. Do they stand whole above the buttons?"""
from a49 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
SIZES=((640,360,0),(640,360,44),(640,360,59),(667,375,0),(667,375,44),(844,390,47))
def stand(p,tag,*wanted):
    """Each size anew. Whole, readable, above the buttons, not over each other or over a field."""
    for w,h,c in SIZES if p.touch else ((1280,720,0),(1024,600,0)):
        p.send(op='viewport',w=w,h=h); p.touch and p.send(op='cutouts',side=c,bottom=21 if c else 0); p.send(op='wait',ms=500); p.shot(f'{tag}-{w}-{c}'); s=js(p,"(() => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return Object.fromEntries(Object.entries(s.nodes).filter(([k]) => /^(err|btn\\.(create|join)|input|select)/.test(k)).map(([k, n]) => [k, {t: n.error_text ?? n.label, b: n.bounds && [n.bounds.x, n.bounds.y, n.bounds.w, n.bounds.h].map(Math.round), on: n.enabled}])); })()") or {}
        E={k:v for k,v in s.items() if k.startswith('err.')}; bad=[]; low=min([v['b'][1] for k,v in s.items() if k in ('btn.create.confirm','btn.join.confirm','btn.create.cancel','btn.join.cancel') and v['b']] or [h])
        for t in wanted:
            if not any(t in v['t'] for v in E.values()): bad.append('does not say '+t)
        for k,v in E.items():
            b=v['b']
            if not b: bad.append(k+' has no place'); continue
            if b[0]<c or b[0]+b[2]>w-c or b[1]<0 or b[1]+b[3]>h: bad.append(k+' not whole on the screen')
            if b[1]+b[3]>low+1: bad.append(k+' reaches the buttons')
            if b[3]<12: bad.append(k+f' is a strip of {b[3]} px')
            bad+=[f'{k} and {o} lie over each other' for o,x in s.items() if o!=k and cross(b,x['b'])]
        tell(p.name,f'ERRORS {tag} {w}x{h} cut {c}',errors={k:[v['t'],v['b']] for k,v in E.items()},buttons_from=low,rest={k:v['b'] for k,v in s.items() if k not in E},bad=bad); bad and p.problem(f'{tag} {w}-{c}: '+'; '.join(bad))
    if p.touch: p.send(op='viewport',w=640,h=360); p.send(op='cutouts',side=0)
    p.send(op='wait',ms=400)
mara.look(); mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=700); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); code=mara.nodes()['badge.lobby.room_code']['value']
def all_of(p,name,size):
    first_visit(p,name,'/',size); p.H=size[1] if size else 720
    p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=700); p.shot('create-room-clean'); p.type('input.create.player_name',''); p.click('btn.create.confirm'); p.send(op='wait',ms=500); stand(p,'create-no-name','Enter a display name')
    js(p,'(window.__down=true,1)'); p.type('input.create.player_name',name); p.click('btn.create.confirm'); p.until(lambda h,u:'btn.create.retry' in u,60) or p.problem('no Retry without a server'); stand(p,'create-no-server','Could not reach the relay'); p.type('input.create.player_name',''); p.click('btn.create.confirm'); p.send(op='wait',ms=500); stand(p,'create-two','Enter a display name'); js(p,'(window.__down=false,1)'); p.click('btn.create.cancel'); home(p)
    p.click('station.hub.simulator','btn.title.join_room'); p.send(op='wait',ms=700); p.shot('join-room-clean'); p.type('input.join.player_name',''); p.type('input.join.room_code','AB'); p.click('btn.join.confirm'); p.send(op='wait',ms=500); stand(p,'join-two','Enter a display name','Room codes are 6'); p.type('input.join.player_name',name); p.send(op='wait',ms=300); stand(p,'join-bad-code','Room codes are 6'); p.type('input.join.room_code','QQQQQ2'); p.click('btn.join.confirm'); p.until(lambda h,u:'err.join.not_found' in u,30); stand(p,'join-nobody','No room with that code')
    p.type('input.join.player_name',''); p.click('btn.join.confirm'); p.send(op='wait',ms=500); stand(p,'join-no-name','Enter a display name'); p.type('input.join.player_name',name); js(p,"window.__old='room'"); p.type('input.join.room_code',code); p.click('btn.join.confirm'); expect(p,'join-outdated',AGE); stand(p,'join-outdated',AGE); p.type('input.join.player_name',''); p.send(op='wait',ms=300); stand(p,'join-outdated-no-name',AGE); p.click('btn.join.cancel'); home(p); p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=700); stand(p,'create-outdated',AGE); p.click('btn.create.cancel'); home(p); js(p,"window.__old=''"); reload(p); join_window(p,code); on(p,'lobby_room',30,'still-gets-in')
both((do,all_of,nina,'Nina',(640,360)),(do,all_of,theo,'Theo',None))
def full():
    """A room that is taken and one that plays."""
    [mara.click('btn.lobby.add_bot') or mara.send(op='wait',ms=700) for _ in range(5) if 'disabled' not in (mara.nodes().get('btn.lobby.add_bot') or {'flags':'disabled'})['flags']]; mara.shot('the-room-is-full'); first_visit(ada,'Ada','/',(640,360)); ada.H=360; join_window(ada,code); ada.until(lambda h,u:any(k.startswith('err.join') for k in u) or 'lobby_room' in h['screen'],30); tell('ada','a full room answers',screen=ada.look()[0]['screen'],words=js(ada,WORDS)); 'title' in ada.look()[0]['screen'] and stand(ada,'join-full')
do(full); done(*ALL)
