"""How long does the same replay take at four times the speed? run.sh plays it with the old page and the new one in turns. The first time a Live Trial with bots is recorded."""
from a49 import *
import shutil
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); F=os.environ['FILE49']; V=os.environ['VER49']
mara.send(op='downloads'); mara.send(op='reload',timeout_ms=60000); mara.look()
if not os.path.exists(F):
    mara.click('station.hub.simulator','btn.title.quick_duel'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); choose(mara,'select.lobby.play_style','Live Trial')
    for _ in range(2): 'btn.lobby.add_bot' in mara.nodes() and mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=800)
    start(mara); time.sleep(75); 'post_match' in mara.look()[0]['modals'] or (mara.click('btn.hud.pause','btn.pause.forfeit'),mara.send(op='wait',ms=500),mara.click('btn.forfeit.confirm')); mara.until(lambda h,u:'post_match' in h['modals'],90) or mara.problem('no end'); path,_=export(mara,'record'); shutil.copy(path,F); mara.click('btn.post.main_menu'); mara.until(lambda h,u:'title' in h['screen'],20)
mara.click('station.hub.simulator','btn.title.replay_import'); mara.send(op='wait',ms=700); mara.send(op='file',id='btn.import.replay_file',path=F,accept='.artreplay'); mara.until(lambda h,u:'readout.replay.status' in u,30) or mara.problem('no viewer')
for _ in range(4):
    if '4' in ((mara.nodes().get('btn.replay.speed') or {}).get('value') or ''): break
    mara.click('btn.replay.speed')
js(mara,"""(() => { window.__clock = []; const at = () => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return s.nodes['readout.replay.status']?.value ?? ''; }; let last = ''; window.__clockId = setInterval(() => { const v = at(); if (v !== last) { last = v; window.__clock.push([Math.round(performance.now()), v]); } }, 100); return 1; })()"""); js(mara,FRAMES); a=now(mara); t=time.time()
while time.time()-t<240 and not any(w in str(js(mara,'window.__clock[window.__clock.length-1]')) for w in ('Finished','Verified','Incomplete','Different')): time.sleep(2)
c=js(mara,'window.__clock'); tell('host','SPEED '+V,seconds=round((c[-1][0]-c[0][0])/1000,1),first=c[0],last=c[-1],pictures=frames(mara,c[0][0],c[-1][0])); done(mara)
