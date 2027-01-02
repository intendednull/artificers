"""The storm in real time until the sky picks the highest player, with a watcher and the replay. STYLE51 says which of the two Live modes."""
from a51 import *
STYLE=os.environ.get('STYLE51') or ('Usurp' if 'usurp' in sys.argv[0] else 'Live Trial'); MAP='Gallows Bridges' if STYLE=='Usurp' else 'The Acid Catacombs'
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); SIT=(mara,nina,theo); ready51(*ALL); do=step(mara); STORM='Alchemical Storm'
for p in ALL: p.send(op='downloads')
mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(640,360)))); ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.play_style',STYLE); choose(mara,'select.lobby.map',MAP); choose(mara,'select.lobby.sudden_death',STORM); finale(mara,'chosen',STORM); [finale(p,'guest-reads-it',STORM) for p in (nina,theo)]
start(*SIT); T=time.time(); time.sleep(1); do(watches,ada,'ada-watches'); seen={}; FULL="(() => { let o = window.__artificers_game.observe('full'); return typeof o === 'string' ? JSON.parse(o) : o; })()"
while time.time()-T<420 and not any(over(p) for p in SIT):
    a=mara.game().get('storm_ticks')
    if a is not None:
        k='warning' if a<180 else ('acid','oil','embers','acid-2','oil-2','embers-2','highest')[min(6,(a-180)//420)]
        if k not in seen:
            seen[k]=round(time.time()-T)
            if k=='highest': json.dump(js(mara,FULL),open(OUT+'/highest-full.json','w')); both((mara.film,'highest',9000,300),(nina.film,'highest',9000,300),(ada.film,'highest',14000,400))
            else: [p.shot('storm-'+k) for p in ALL]
    time.sleep(.3)
tell('story','the trial took',seconds=round(time.time()-T),phases=seen); [p.until(lambda h,u:'post_match' in h['modals'],90) for p in SIT]; time.sleep(7); do(agree,'live',mara,nina,theo,ada); [do(bad,p,'storm') for p in ALL]; do(result,*SIT); [p.shot('end') for p in ALL]; tell('ada','what the watcher reads at the end',winner=(ada.nodes().get('readout.post.winner') or {}).get('value'))
def again(): theo.click('btn.post.rematch'); theo.until(lambda h,u:'lobby_room' in h['screen'],30) or theo.problem('no new room'); time.sleep(3); r=finale(theo,'room-after-the-match',STORM); r['style']==STYLE or theo.problem('the new room plays '+str(r['style']))
def replay(): mara.click('btn.post.watch_replay'); end=watch_through(mara,'storm '+STYLE,200); 'Verified' in str(end[0]) or 'Finished' in str(end[0]) or mara.problem('the replay ends '+str(end[0]))
do(again); do(replay); done(*ALL)
