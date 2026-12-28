"""Saves a duel's replay on the version before SIM 46."""
from a45 import *
mara=Player('host'); mara.H=720; mara.send(op='eval',js=CLIP,onload=True); mara.send(op='downloads'); mara.send(op='reload',timeout_ms=60000); mara.look()
mara.click('station.hub.simulator','btn.title.quick_duel'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); start(mara)
for n in (5,4,6):
    r=mara.my_turn(60)
    if not r or 'post_match' in r[0]['modals']: break
    mara.cast(n,f'cast-{n}',power=.8,ms=3000,every=1000)
mara.my_turn(60); mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=500); 'btn.forfeit.confirm' in mara.nodes() and mara.click('btn.forfeit.confirm')
mara.until(lambda h,u:'post_match' in h['modals'],40); mara.shot('summary'); tell('host','the duel',post=post(mara)); export(mara,'duel'); mara.click('btn.post.watch_replay'); watch_through(mara,'duel as it was'); done(mara)
