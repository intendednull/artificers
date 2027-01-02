"""With the lava. What the summary, the cast log and the replay say of a match in turns that the finale ends: nobody casts; then bots cast and one person never does; then one person casts every turn. `FINALE52` chooses the weather."""
import os; os.environ["FINALE52"]="Rising Lava Tide"; os.environ["PARTS52"]="bots,nobody,one"
from a52 import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); W=os.environ.get('FINALE52','Alchemical Storm'); S=W.split()[-1].lower(); party(mara,((nina,'Nina',(568,320)),))
def begin(bots,map_='Gallows Bridges'):
    lab(nina); lab(mara); lobby(mara,ALL); choose(mara,'select.lobby.map',map_); choose(mara,'select.lobby.sudden_death',W); choose(mara,'select.lobby.sd_round','Round 6')
    for _ in range(bots): mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=900)
    mara.shot(f'lobby-{bots}'); start(*ALL)
    if 'match_hud' not in mara.look()[0]['screen']: raise RuntimeError('no match')
def end(limit):
    t=time.time(); early=None
    while time.time()-t<limit and not all(over(p) for p in ALL):
        time.sleep(1.5)
        g=mara.game()
        if g.get('storm_ticks') is not None and not early: early=1; mara.film('finale',2500,400)
    [p.until(lambda h,u:'post_match' in h['modals'],30) or p.problem('no summary') for p in ALL]; time.sleep(2); tell('story','the match took',seconds=round(time.time()-t))
def nobody():
    begin(0); [auto(p,'pass') for p in ALL]; end(420); [weigh(p,S+'-nobody-casts',('Mara','Nina')) for p in ALL]; nina.send(op='hold',id='panel.post.cast_log',force=True,ms=1500); nina.film('log-held',2600,300,dict(op='hold',id='panel.post.cast_log',force=True,ms=2200)); _,t=weigh(mara,S+'-nobody-casts-again',('Mara','Nina')); replayed(mara,S+'-nobody',t); js(nina,'window.__artificers_ui.snapshot().nodes["badge.post.highlight"]?.label')
def bots():
    begin(2); auto(mara,None); auto(nina,'pass'); auto(mara,'cast'); end(900); got=[weigh(p,S+'-nina-never-casts',('Nina',)) for p in ALL]; got[0][0]==got[1][0] or mara.problem('the two pages count differently '+json.dumps([got[0][0],got[1][0]])); agree(S+'-bots',*ALL); (nina.send(op='scroll',at={'x':284,'y':200},dy=130),nina.send(op='scroll',at={'x':284,'y':200},dy=130),nina.shot('phone-scrolled'),nina.film('log-held-bots',2600,300,dict(op='hold',id='panel.post.cast_log',force=True,ms=2200))); both((do,replayed,mara,S+'-bots',got[0][1]),(do,replayed,nina,S+'-bots',got[1][1]))
def one():
    begin(0); auto(mara,'cast'); auto(nina,'pass'); end(600); got=[weigh(p,S+'-only-mara-casts',('Nina',)) for p in ALL]; replayed(mara,S+'-only-mara',got[0][1])
P=os.environ.get('PARTS52','bots,bots').split(',')
for x in P: do(globals()[x])
done(*ALL)
