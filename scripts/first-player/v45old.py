"""Release day: Theo and Nina have had the old page open since before. Then the server changes. Mara comes with a fresh page."""
from hang import *
import signal,subprocess,urllib.request
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); mara.H=720; R=os.environ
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
def version(p): return next((d['value'] for k,d in p.nodes().items() if k=='badge.title.profile_preview'),None)
def reads(p,tag,limit=12):
    t=time.time(); last=None
    while time.time()-t<limit:
        h,u,_=p.look(); v=(h['screen'],h['modals'],tuple(f"{k}: {d['label']} {d['value']}"[:220] for k,d in u.items() if 'toast' in k or k.startswith('err.') or k in ('panel.party.follow','badge.party.status','hud.banner.turn','btn.party.follow_now','btn.party.watch')))
        if v!=last: tell(p.name,tag+': reads',after_s=round(time.time()-t,1),screen=v[0],modals=v[1],texts=v[2]); p.shot(f'{tag}-{round(time.time()-t)}s'); last=v
        p.send(op='wait',ms=250)
def lab(p):
    for k in ('btn.join.cancel','btn.party.close'):
        if k in p.nodes(): p.click(k)
    if 'title' not in p.look()[0]['screen']: p.problem('is not in the Lab: '+p.look()[0]['screen'])
def by_room_code(p,code,tag):
    lab(p); p.click('station.hub.simulator','btn.title.join_room'); p.type('input.join.room_code',code); p.click('btn.join.confirm'); reads(p,tag); lab(p)
def by_party_code(p,code,tag):
    lab(p); p.click('station.hub.simulator','btn.party.open'); p.send(op='wait',ms=900); 'btn.party.leave' in p.nodes() and (p.click('btn.party.leave'),p.send(op='wait',ms=1200)); 'modal.party' in p.look()[0]['modals'] or p.click('station.hub.simulator','btn.party.open'); 'input.party.name' in p.nodes() and p.type('input.party.name',p.name.title()); p.type('input.party.code',code); p.click('btn.party.join'); reads(p,tag)
first_visit(theo,'Theo','/'); first_visit(nina,'Nina','/',(667,375)); tell('story','old pages are open',theo=version(theo),nina=version(nina)); theo.shot('old-page-before')
# Theo and Nina are in a party of the old server when it goes.
theo.click('station.hub.simulator','btn.party.open'); theo.click('btn.party.create'); old=theo.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']; by_party_code(nina,old,'old party'); server=swap()
try:
    for p in (theo,nina): reads(p,'just after the change',14)
    first_visit(mara,'Mara','/'); tell('story','a fresh page',mara=version(mara)); mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=700); 'btn.create.confirm' in mara.nodes() and mara.click('btn.create.confirm'); code=mara.until(lambda h,u:'badge.lobby.room_code' in u)[1]['badge.lobby.room_code']['value']; mara.shot('new-room'); tell('host','has a room',code=code)
    by_room_code(theo,code,'old page, room code'); by_room_code(nina,code,'old phone page, room code'); mara.click('btn.lobby.leave'); mara.until(lambda h,u:'title' in h['screen'],20)
    mara.click('station.hub.simulator','btn.party.open'); 'input.party.name' in mara.nodes() and mara.type('input.party.name','Mara'); mara.click('btn.party.create'); party=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
    for p in (theo,nina):
        by_party_code(p,party,'old page, party code'); lab(p)
    mara.send(op='wait',ms=1500); mara.shot('who-is-in-the-party'); tell('host','the party',members=(mara.nodes().get('list.party.members') or {}).get('value')); 'btn.party.play' in mara.nodes() or mara.click('station.hub.simulator','btn.party.open'); mara.click('btn.party.play'); mara.until(lambda h,u:'lobby_room' in h['screen'],30)
    t=[Thread(target=reads,args=(p,'the party plays',16)) for p in (theo,nina)]; [x.start() for x in t]; [x.join() for x in t]; mara.shot('mara-in-the-room')
    # What the words ask for: a reload.
    for p in (theo,nina): p.send(op='reload',timeout_ms=60000); reads(p,'after the reload',20); tell(p.name,'after the reload',version=version(p))
    mara.shot('mara-at-the-end')
finally: server.kill()
done(mara,nina,theo)
