"""What must not have changed: today's Live Trial as the default, a duel, the Lab, old replays, and a lobby that asks for no map."""
from a46 import *
mara,nina=Player('host'),Player('nina',touch=True); mara.H=720; OLD=os.path.join(os.path.dirname(os.path.abspath(__file__)),'old')
for p in (mara,nina): note(p)
mara.send(op='reload',timeout_ms=60000); mara.look(); mara.shot('the-lab')
for f in sorted(os.listdir(OLD)):
    tag='old '+f.split('.')[0]; mara.click('station.hub.simulator','btn.title.replay_import'); mara.send(op='wait',ms=700); a=mara.send(op='file',id='btn.import.replay_file',path=os.path.join(OLD,f),accept='.artreplay'); mara.send(op='wait',ms=2500); h,u,_=mara.look()
    tell('host',tag+': opened',answer=a.get('error'),screen=h['screen'],modals=h['modals'],title=status(mara),nodes={k:(d['label']+' | '+d['value']+' | '+d['flags'])[:500] for k,d in u.items() if 'replay' in k or k.startswith('err.')}); mara.shot(tag)
    if 'replay' in h['screen'] :
        'btn.replay.builds' in u and mara.click('btn.replay.builds'); mara.send(op='wait',ms=600); mara.shot(tag+' builds'); out(mara)
    elif 'btn.import.cancel' in u: mara.click('btn.import.cancel')
for k in range(4):   # does the lobby ask for a map?
    mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=500)
    if k==0: tell('host','Create Room at first',mode=mara.nodes().get('select.create.mode'),line=mara.nodes().get('readout.create.mode')); mara.shot('create-room')
    if k==2: mara.send(op='select',id='select.create.mode',option='Live Trial')
    mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); mara.send(op='wait',ms=2500); lobby_words(mara,f'room {k+1}'); mara.click('btn.lobby.leave'); mara.until(lambda h,u:'title' in h['screen'],20)
mara.click('station.hub.simulator','btn.title.quick_duel'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); lobby_words(mara,'quick duel'); tell('host','Quick Duel plays',style=(mara.nodes().get('select.lobby.play_style') or {}).get('value')); start(mara)
for n in (2,5,6):
    r=mara.my_turn(60)
    if not r or 'post_match' in r[0]['modals']: break
    b=[a.get('hp') for a in mara.people()]; mara.cast(n,f'duel-{n}',power=.8,ms=3500,every=500); mara.learn(b[1:])
if not over(mara): mara.my_turn(60); mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=500); 'btn.forfeit.confirm' in mara.nodes() and mara.click('btn.forfeit.confirm')
mara.until(lambda h,u:'post_match' in h['modals'],40); mara.shot('duel-summary'); full(mara,'duel'); replays(mara,'duel',('at once','file'))
mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=700); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=800); mara.click('btn.lobby.add_bot'); choose(mara,'select.lobby.play_style','Live Trial'); tell('host','the Live Trial of today',rules=mara.nodes().get('btn.lobby.toggle_rules')); mara.shot('room-live'); start(mara); t=time.time(); n=0; tell('host','begins',cards=cards(mara),banner=mara.nodes().get('hud.banner.turn'))
while time.time()-t<420 and not over(mara):
    a=mara.aim(.25)
    if (mine(mara) or {}).get('hp') and a: mara.send(op='click',id=f'btn.hud.spell.{(0,2,5)[n%3]}'); mara.send(op='click_at',x=round(min(max(a[0][0]+math.cos(a[2])*220,300),1200)),y=round(min(max(a[0][1]+math.sin(a[2])*220,110),600)),hold_ms=60)
    n+=1; mara.send(op='wait',ms=2500); n in (4,14) and mara.shot(f'live-{n}')
h=history(mara); any(c[1] for e in h for c in e['cards']) and mara.problem('a crown in the ordinary Live Trial'); taken(mara) and mara.problem('a life changed hands in the ordinary Live Trial'); tell('host','the Live Trial is over',seconds=round(time.time()-t),most_lives=max((c[0] for e in h for c in e['cards']),default=None)); mara.shot('live-summary'); full(mara,'live'); replays(mara,'live',('at once',)); done(mara)
