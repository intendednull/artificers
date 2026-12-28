"""Shared by the stories of the next browser update. An outdated page stays outdated in the Lab until its Reload button is pressed, and every
page writes down by itself what it shows, picture by picture, with the time of day, so that pages can be compared."""
from a47 import *
# `rtcsim`: the guest's page speaks the same protocol and has another simulation. `down`: no server answers at all.
OLD49=OLDPAGE.replace("if (at === 'room' && h.includes('sim')","if (at === 'rtc' && h.includes('rtcsim') && u[1] === 11) u[2] ^= 1; if (at === 'room' && h.includes('sim')")
DOWN="""(() => { const W = window.WebSocket; window.WebSocket = new Proxy(W, {construct(t, a) { return new t(window.__down && String(a[0]).includes('/ws') && !String(a[0]).includes('/ws/party') ? 'ws://127.0.0.1:59999/ws' : a[0], ...a.slice(1)); }}); })()"""
REC="""(() => { const R = window.__rec = [], t0 = Date.now(); window.__t0 = t0; let last = ''; setInterval(() => { let s; try { s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); } catch (e) { return; } if (!s) return; const n = s.nodes;
const e = {screen: s.active_screen, modals: s.open_modals, winner: n['readout.post.winner']?.value ?? null, high: n['badge.post.highlight']?.label ?? null, rows: n['list.post.stats']?.value ?? null, log: n['panel.post.cast_log'] ? (n['panel.post.cast_log'].value ?? '').slice(0, 60) : null,
bar: n['hud.banner.turn']?.value ?? null, spells: Object.keys(n).filter(k => k.startsWith('btn.hud.spell')).length, post: Object.entries(n).filter(([k]) => k.startsWith('btn.post')).map(([k, v]) => (v.label ?? '') + (v.enabled ? '' : ' off'))};
const k = JSON.stringify(e).replace(/[0-9]+s/g, '#'); if (k !== last && R.length < 4000) { last = k; R.push({at: Date.now(), ms: Date.now() - t0, ...e}); } }, 30); })()"""
def ready49(*people):
    for p in people:
        for s in (OLD49,CLIP,DOWN,REC): p.send(op='eval',js=s,onload=True)
def rec(p): return js(p,'window.__rec') or []
NODES="(() => { let s = window.__artificers_ui?.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return Object.fromEntries(Object.entries(s.nodes).filter(([k]) => /^(toast|btn|panel|err|badge|station)/.test(k)).map(([k, n]) => [k, {l: n.label, v: n.value, on: n.enabled, e: n.error_text, b: n.bounds && [n.bounds.x, n.bounds.y, n.bounds.w, n.bounds.h].map(Math.round)}])); })()"
BANNED=('btn.party.watch','panel.party.follow','btn.party.follow_now','btn.party.play','btn.party.follow_cancel','btn.party.join_practice')
def cross(a,b): return a and b and min(a[0]+a[2],b[0]+b[2])-max(a[0],b[0])>1 and min(a[1]+a[3],b[1]+b[3])-max(a[1],b[1])>1
def line(p,tag,limit=30):
    """In the Lab: the line at the top left, Reload beside it, nothing under or over them, and nothing offered that cannot work."""
    r=p.until(lambda h,u:'title' in h['screen'] and 'btn.page.reload' in u,limit); p.shot(tag); n=js(p,NODES) or {}; t=n.get('toast.lobby.outdated'); b=n.get('btn.page.reload'); W,H=js(p,'[innerWidth,innerHeight]'); bad=[]
    if not t or t['l']!=AGE: bad.append(f'the line says {t}')
    if not b: bad.append('no Reload')
    for name,x in (('line',t),('Reload',b)):
        q=(x or {}).get('b')
        if x and not q: bad.append(name+' has no place'); continue
        if q and (q[0]<0 or q[1]<0 or q[0]+q[2]>W or q[1]+q[3]>H): bad.append(name+' is not whole on the screen')
        for k,o in n.items():
            if k not in ('toast.lobby.outdated','btn.page.reload') and cross(q,o['b']): bad.append(f'{name} and {k} lie over each other')
    bad+=[k+' is offered' for k in BANNED if k in n and not (k=='btn.party.join_practice')]
    tell(p.name,'THE LINE '+tag,line=t,reload=b,view=[W,H],modals=p.look()[0]['modals'],offered={k:o['l'] for k,o in n.items() if k.startswith(('btn.','station.','panel.','badge.'))},bad=bad); bad and p.problem(tag+': '+'; '.join(bad)); return bool(r)
def noline(p,tag):
    u=p.nodes(); p.shot(tag); bad=[k for k in ('toast.lobby.outdated','btn.page.reload') if k in u]; tell(p.name,'NO LINE '+tag,screen=p.look()[0]['screen'],still=bad); bad and p.problem(tag+': still says it is out of date')
def press_reload(p,tag):
    """The button of the game itself. The page after it is a new one: it has a new clock."""
    was=js(p,'window.__t0'); p.click('btn.page.reload'); t=time.time()
    while time.time()-t<60:
        n=js(p,'window.__t0')
        if n and n!=was: break
        time.sleep(.2)
    else: return p.problem(tag+': Reload loads nothing')
    p.until(lambda h,u:h.get('screen') not in (None,'','none'),60); tell(p.name,'RELOADED '+tag,seconds=round(time.time()-t,1))
def step(owner):
    def run(f,*a):
        try: return f(*a)
        except Exception as e: tell('story','PROBLEM broke off '+getattr(f,'__name__','?')+' '+repr(e)[:300]); owner.problems.append('broke off '+getattr(f,'__name__','?')+repr(e)[:200]); traceback.print_exc()
    return run
def both(*jobs): t=[Thread(target=f,args=a) for f,*a in jobs]; [x.start() for x in t]; [x.join() for x in t]
VAL="(() => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return s.nodes['%s']?.value; })()"
def paste(p,button,text): js(p,f'(localStorage.setItem("__clip",{json.dumps(text)}),1)'); p.click(button); p.send(op='wait',ms=900)
def invite(p):
    was=js(p,VAL%'readout.p2p.invite_link'); p.click('btn.p2p.generate_invite'); t=time.time(); v=None
    while time.time()-t<30 and not ('p2p=' in (v or '') and v!=was): v=js(p,VAL%'readout.p2p.invite_link'); time.sleep(.3)
    v or p.problem('no invite'); return v
def p2p_host(p): p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=600); p.click('btn.create.p2p_host'); p.until(lambda h,u:'btn.p2p.generate_invite' in u,20) or p.problem('no host window'); return invite(p)
def p2p_join(p): p.click('station.hub.simulator','btn.title.join_room'); p.send(op='wait',ms=500); p.click('btn.join.p2p_join'); p.until(lambda h,u:'btn.p2p.generate_answer' in u,15) or p.problem('no join window')
def answer(p,inv):
    paste(p,'btn.p2p.paste_invite',inv); p.click('btn.p2p.generate_answer'); t=time.time(); a=None
    while time.time()-t<30 and not a: a=js(p,VAL%'readout.p2p.answer_code'); time.sleep(.3)
    a or p.problem('no answer'); return a
def accept(p,a): paste(p,'btn.p2p.paste_answer',a); p.click('btn.p2p.accept_answer')
def seats(p): return [d['label'] for k,d in p.nodes().items() if 'lobby.team.' in k]
def home(p):
    for _ in range(5):
        u=p.nodes(); h=p.look()[0]
        if 'title' in h['screen'] and h['modals'] in ('none',''): return
        for b in ('btn.post.main_menu','btn.p2p.close','btn.p2p.cancel','btn.lobby.leave','btn.practice.return_lab','btn.party.close','btn.create.cancel','btn.join.cancel','btn.hud.leave'):
            if b in u: p.click(b); break
        else: p.send(op='key',key='Escape')
        p.send(op='wait',ms=1200)
