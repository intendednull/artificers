"""A short match against a bot on Gallows Bridges: Mara aims at a rope for a while in every turn and cuts it in the last. Then the whole replay: does anything light up in it?"""
from a48 import *
mara=Player('host'); ada=Player('ada',touch=True); mara.look(); R48=json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'ropes48.json')))
mara.click('station.hub.simulator','btn.title.quick_duel'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); choose(mara,'select.lobby.map','Gallows Bridges'); start(mara)
for k in range(3):
    if not mara.my_turn(90): break
    m=mine(mara); cell=min((tuple(s['cell']) for q in R48['gallows_bridges'] for s in q['supports'] if s['hemp']),key=lambda c:math.dist(m['pos'],c)); q=at(mara,cell); q=(round(q[0]),round(q[1])); mara.send(op='hover',x=q[0]+30,y=q[1]+30); mara.film(f'live-aims-{k}',3500,60,dict(op='hover',x=q[0],y=q[1])); tell('host','aims at a rope',tick=mara.game().get('tick'),seconds=round((mara.game().get('tick') or 0)/60,1),cell=cell)
    mara.send(op='click',id='btn.hud.spell.0'); mara.send(op='click_at',x=q[0],y=q[1],hold_ms=900); mara.send(op='wait',ms=2500)
'post_match' in mara.look()[0]['modals'] or (mara.my_turn(90),give_up(mara,'gives-up')); mara.until(lambda h,u:'btn.post.watch_replay' in u and 'enabled' in u['btn.post.watch_replay']['flags'],60); mara.click('btn.post.watch_replay'); mara.until(lambda h,u:'readout.replay.status' in u,20)
for k in range(12):
    mara.film(f'replay-{k:02d}',12000,200); s=status(mara)[1] or ''; tell('host','replay',status=s)
    if any(w in s for w in ('Verified','Finished','Incomplete','Different')): break
done(mara,ada)
