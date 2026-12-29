from journey import *
p=Player('host')
init(p)
p.click('station.hub.simulator','btn.title.quick_duel')
on(p,'lobby_room',30,'local')
choose(p,'select.lobby.map','The Powder Mill')
choose(p,'select.lobby.play_style',MODE)
for _ in range(4):
    p.click('btn.lobby.add_bot');p.send(op='wait',ms=600)
p.shot('six-seats')
start(p)
p.shot('begins')
if not waitpost(p,540):
    p.shot('timeout');p.problem('no summary')
else:
    save(p,'summary')
    for w,h in [(1280,720),(1366,768),(1280,640),(1024,600),(1024,576),(1440,900),(1280,720)]:
        p.send(op='viewport',w=w,h=h)
        p.send(op='wait',ms=800)
        record(p,'end-'+str(w)+'x'+str(h))
    p.click('btn.post.watch_replay')
    replay(p,'finish',True)
done(p)
