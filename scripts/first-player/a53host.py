"""A lobby. The host opens other tabs, step by step. Who is the host after each step, and how long does the seat of a closed tab stay?"""
from a53 import *
mara,two,nina=Player('host'),Player('theo'),Player('nina',touch=True); ALL=(mara,two,nina); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(nina,'Nina','/',(800,360)); T=time.time()
NET="""(() => { const W = window.WebSocket, L = window.__net = [], t0 = performance.now(), say = (x) => L.push([Math.round(performance.now() - t0), ...x]); window.WebSocket = new Proxy(W, {construct(t, a) { const s = new t(...a), at = String(a[0]).includes('/ws/party') ? 'party' : 'room'; say([at, 'opens']); s.addEventListener('close', (e) => say([at, 'closes', e.code, e.reason])); return s; }}); document.addEventListener('visibilitychange', () => say(['page', document.visibilityState])); })()"""
for p in (mara,two): p.send(op='eval',js=NET,onload=True)
mara.send(op='reload',timeout_ms=60000)
def hosts():
    f=lambda p:js(p,"(() => { const n = window.__artificers_ui.snapshot().nodes; return [!!n['btn.lobby.start_match'], Object.entries(n).filter(([k]) => k.startsWith('btn.lobby.team.')).map(([, b]) => b.label)]; })()") or [None,[]]
    return f
def state(tag):
    h=nina.look(); a=js(nina,"(() => { const n = window.__artificers_ui.snapshot().nodes; return {nina_is_host: !!n['btn.lobby.start_match'], seats: Object.entries(n).filter(([k]) => k.startsWith('btn.lobby.team.')).map(([, b]) => b.label)}; })()") or {}; tell('nina',f'HOST? {tag}',at_second=round(time.time()-T),**a,mara_net=(js(mara,'window.__net') or [])[-4:] if mara_open[0] else None); return a
mara_open=[True]
def room():
    mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=600); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); c=mara.nodes()['badge.lobby.room_code']['value']; join_window(nina,c); nina.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); return c
def steps():
    c=room(); state('before')
    two.send(op='front') if False else None
    two.send(op='open',path='/manifest-none.txt#x',timeout_ms=4000) if False else None
    tab(two,'/','tab-opened',3); state('a second tab has loaded'); time.sleep(12); state('twelve seconds later, the first still hidden'); front(mara,'first-again'); state('the first in front again')
    tab(two,'/?room='+c,'room-link',3); state('the link of the room is open'); 'btn.join.confirm' in two.nodes() and two.click('btn.join.confirm'); time.sleep(4); state('the second tab has joined'); front(mara,'first-after-join'); state('the first in front after that'); tell('host','MARA SEES',start='btn.lobby.start_match' in mara.nodes(),seats=[d['label'] for k,d in mara.nodes().items() if 'lobby.team.' in k])
    two.send(op='shut'); t=time.time(); seen=[]
    while time.time()-t<150:
        a=js(nina,"Object.entries(window.__artificers_ui.snapshot().nodes).filter(([k]) => k.startsWith('btn.lobby.team.')).map(([, b]) => b.label)") or []
        if not seen or seen[-1][1]!=a: seen.append([round(time.time()-t),a])
        if len(a)<3: break
        time.sleep(1)
    tell('nina','THE SEAT OF THE CLOSED TAB',seen=seen); state('at the end')
def only_hidden():
    """The same without the game in the other tab."""
    lab(mara); lab(nina); room(); state('new room'); two.send(op='open',path='/',timeout_ms=60000); two.send(op='eval',js="(location.href='about:blank',1)"); time.sleep(20); state('hidden for 20 s behind an empty tab'); mara.send(op='front'); time.sleep(1); state('in front again')
do(steps); do(only_hidden); done(*ALL)
