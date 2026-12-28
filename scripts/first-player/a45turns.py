"""Nothing changed for a duel in turns? And a Live Trial with bots to its natural end, with its replay."""
from a45 import *
mara=Player('host'); mara.H=720; mara.send(op='eval',js=CLIP,onload=True); mara.send(op='downloads'); mara.send(op='reload',timeout_ms=60000); mara.look()
mara.shot('the-lab'); mara.click('station.hub.simulator','btn.title.quick_duel'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); start(mara); t=time.time(); n=0
while time.time()-t<150 and n<4:
    r=mara.my_turn(60)
    if not r or 'post_match' in r[0]['modals']: break
    b=[a.get('hp') for a in mara.people()]; mara.cast((2,5,0,6)[n],f'duel-{n}',power=.8,ms=3500,every=700); mara.learn(b[1:]); n+=1
if 'post_match' not in mara.look()[0]['modals']: mara.my_turn(60); mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=500); 'btn.forfeit.confirm' in mara.nodes() and mara.click('btn.forfeit.confirm')
mara.until(lambda h,u:'post_match' in h['modals'],40); tell('host','the duel',post=post(mara)); mara.shot('duel-summary'); path,code=export(mara,'duel'); mara.click('btn.post.watch_replay'); watch_through(mara,'duel at once'); out(mara); path and (reopen_file(mara,path,'duel from the file'),out(mara)); code and (reopen_code(mara,code,'duel from the code'),out(mara))
[os.remove(os.path.join(mara.d,'files',f)) for f in (os.listdir(mara.d+'/files') if os.path.isdir(mara.d+'/files') else [])]
# A Live Trial with bots: nobody gives up.
mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=700); 'btn.create.confirm' in mara.nodes() and mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=800); mara.click('btn.lobby.add_bot'); choose(mara,'select.lobby.play_style','Live Trial'); mara.shot('room-with-bots'); start(mara); t=time.time(); n=0
while time.time()-t<420:
    h,u,_=mara.look()
    if 'post_match' in h['modals']: break
    if (mine(mara) or {}).get('pos') and n%2==0: mara.send(op='click',id=f'btn.hud.spell.{(0,2,5)[n//2%3]}'); at_=mara.aim(.25); at_ and mara.send(op='click_at',x=round(min(max(at_[0][0]+math.cos(at_[2])*220,300),1200)),y=round(min(max(at_[0][1]+math.sin(at_[2])*220,110),600)),hold_ms=60)
    n+=1; mara.send(op='wait',ms=2500); n in (4,20) and mara.shot(f'live-with-bots-{n}')
tell('host','the trial with bots',seconds=round(time.time()-t),state=state(mara),post=post(mara)); mara.shot('bots-summary'); p2=export(mara,'bots'); mara.click('btn.post.watch_replay'); watch_through(mara,'bots at once'); out(mara); p2 and p2[0] and (reopen_file(mara,p2[0],'bots from the file'),out(mara)); done(mara)
