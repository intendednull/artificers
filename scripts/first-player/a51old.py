"""Two tabs have been open since v0.47.0 when the server becomes v0.48.0. They join a room that plays the Alchemical Storm: what do they read, and do all play the same match?"""
from a51 import *
import signal,subprocess,urllib.request
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); R=os.environ; do=step(theo); STORM='Alchemical Storm'; ready51(*ALL)
def relay(which):
    p=subprocess.Popen([R['OUT45']+f'/{which}/relay'],env={**R,'RELAY_ADDR':'127.0.0.1:18080','RELAY_INTERNAL_ADDR':'127.0.0.1:18090','RELAY_MACHINE_ID':'m-a','RELAY_STATIC_DIR':R['OUT45']+f'/{which}/dist'}); return p
def swap():
    old=int(open(R['OUT45']+'/relay.pid').read()); os.kill(old,signal.SIGTERM); time.sleep(4)
    try: os.kill(old,signal.SIGKILL)
    except ProcessLookupError: pass
    p=relay('new')
    for _ in range(60):
        try: urllib.request.urlopen('http://127.0.0.1:18080/healthz',timeout=2); break
        except OSError: time.sleep(.5)
    tell('story','the server is the new version now'); return p
first_visit(theo,'Theo','/'); first_visit(nina,'Nina','/',(667,375)); nina.H=375; mara.H=720; ver=lambda p: js(p,"[...document.scripts].map(s => s.src).concat([...document.querySelectorAll('link[href]')].map(l => l.href)).filter(x => /wasm|client/.test(x)).slice(0, 2)"); tell('story','old pages are open',theo=ver(theo),nina=ver(nina)); server=swap()
def join_(p,code): 'btn.title.join_room' in p.nodes() or p.click('station.hub.simulator'); p.click('btn.title.join_room'); p.send(op='wait',ms=500); p.type('input.join.room_code',code); p.click('btn.join.confirm'); on(p,'lobby_room',30,'joins-with-the-old-page')
def room_():
    time.sleep(6); first_visit(mara,'Mara','/'); tell('host','a fresh page',mara=ver(mara)); mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=700); mara.click('btn.create.confirm'); code=mara.until(lambda h,u:'badge.lobby.room_code' in u)[1]['badge.lobby.room_code']['value']
    choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.map','Gallows Bridges'); choose(mara,'select.lobby.sudden_death',STORM); [do(join_,p,code) for p in (theo,nina)]; time.sleep(2); [do(rules,p,'storm-room') for p in ALL]
def play():
    start(*ALL); T=time.time(); seen=set()
    while time.time()-T<330 and not any(over(p) for p in ALL):
        a=mara.game().get('storm_ticks')
        if a is not None:
            k=a//600
            if k not in seen: seen.add(k); [p.shot(f'storm-{k}') for p in ALL]
        time.sleep(.5)
    [p.until(lambda h,u:'post_match' in h['modals'],90) for p in ALL]; time.sleep(3); tell('story','took',seconds=round(time.time()-T)); agree('old-tabs',*ALL); result(*ALL)
try: do(room_); do(play)
finally: server.kill()
done(*ALL)
