"""The Alchemical Storm in turns between two pages and a watcher, until it ends; the replay, the room after it, and what every other new room plays."""
from a51 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True); ALL=(mara,nina,ada); SIT=(mara,nina); ready51(*ALL); do=step(mara); STORM,TIDE='Alchemical Storm','Rising Lava Tide'
for p in ALL: p.send(op='downloads')
mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(667,375)),(ada,'Ada',(640,360)))); ada.click('station.hub.crafting'); lobby(mara,SIT); finale(mara,'at-first',TIDE); finale(nina,'guest-at-first',TIDE)
choose(mara,'select.lobby.map','Gallows Bridges'); choose(mara,'select.lobby.sudden_death',STORM); choose(mara,'select.lobby.sd_round','Round 6'); mara.send(op='hover',id='select.lobby.sudden_death'); mara.send(op='wait',ms=600); mara.shot('the-storm-explained'); finale(mara,'chosen',STORM); g=finale(nina,'guest-reads-it',STORM); g['can_change'] and nina.problem('the guest can change the finale'); nina.send(op='hold',id='select.lobby.sudden_death',force=True,ms=1500) if 'select.lobby.sudden_death' in nina.nodes() else None
start(*SIT); T=time.time(); time.sleep(1); do(watches,ada,'ada-watches'); n=0; last=None; seen=set()
while time.time()-T<1100 and not any(over(p) for p in SIT):
    for p in SIT:
        r=done_turn(p)
        if r: n+=1; r[1]!=last and tell('story','round',turn=r[0],round=r[1],storm=r[2],answer=r[3]); last=r[1]
    a=mara.game().get('storm_ticks')
    if a is not None:
        k='warning' if a<180 else ('acid','oil','embers','acid-2','oil-2','embers-2','highest')[min(6,(a-180)//420)]
        if k not in seen: seen.add(k); [p.shot('storm-'+k) for p in ALL]; (mara if len(seen)%2 else nina).film('storm-'+k,3500,350)
    time.sleep(.25)
tell('story','the match took',seconds=round(time.time()-T),turns=n,phases=sorted(seen)); [p.until(lambda h,u:'post_match' in h['modals'],60) for p in SIT]; time.sleep(6); do(agree,'turns',mara,nina,ada); [do(bad,p,'storm') for p in ALL]; do(result,*SIT); ada.shot('end'); tell('ada','what the watcher reads at the end',winner=(ada.nodes().get('readout.post.winner') or {}).get('value'))
def replay(): mara.click('btn.post.watch_replay'); end=watch_through(mara,'storm in turns',260); mara.shot('replay-end'); 'Verified' in str(end[0]) or 'Finished' in str(end[0]) or mara.problem('the replay ends '+str(end[0])); out(mara)
def again():
    nina.click('btn.post.rematch'); nina.until(lambda h,u:'lobby_room' in h['screen'],30) or nina.problem('no new room'); time.sleep(3); finale(nina,'room-after-the-match',STORM)
def others():
    lab(nina); lab(ada); lab(mara); time.sleep(1); mara.click('station.hub.simulator','btn.title.quick_duel'); [p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('the party duel takes nobody along') for p in SIT]; time.sleep(2); finale(mara,'party-duel',TIDE); finale(nina,'party-duel-guest',TIDE); lab(mara); lab(nina)
    mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=700); mara.shot('create-room'); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1.5); finale(mara,'new-room',TIDE); lab(mara); lab(nina)
    nina.click('station.hub.simulator','btn.party.open'); nina.send(op='wait',ms=500); 'btn.party.leave' in nina.nodes() and nina.click('btn.party.leave'); nina.send(op='wait',ms=1200); lab(nina); nina.click('station.hub.simulator','btn.title.quick_duel'); nina.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); finale(nina,'one-tap-duel',TIDE); lab(nina)
    nina.click('station.hub.crafting'); nina.send(op='wait',ms=1200)
    if 'btn.craft.duel' in nina.nodes(): nina.click('btn.craft.duel'); nina.send(op='wait',ms=2500); tell('nina','Save + Duel opens',screen=nina.look()[0]['screen']); 'lobby_room' in nina.look()[0]['screen'] and finale(nina,'save-and-duel',TIDE)
do(again); do(replay); do(others); [tell(p.name,'the old name is left here',where=trail(p).get('old')) for p in ALL]; done(*ALL)
