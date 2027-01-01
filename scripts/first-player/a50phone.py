"""A Live Trial of one person and five bots to its own end: on a phone that is turned, with a reload."""
from a50 import *
nina=Player('nina',touch=True); ALL=SIT=(nina,); ready50(*ALL); do=step(nina); first_visit(nina,'Nina','/',(667,375)); nina.H=375
nina.click('station.hub.simulator','btn.title.create_room'); nina.send(op='wait',ms=700); nina.click('btn.create.confirm'); nina.until(lambda h,u:'lobby_room' in h['screen'],30) or nina.problem('no room')
def bots(p):
    choose(p,'select.lobby.play_style','Live Trial'); choose(p,'select.lobby.map','The Powder Mill')
    for _ in range(5): p.click('btn.lobby.add_bot'); p.send(op='wait',ms=900)
    p.shot('lobby'); start(p)
bots(nina); T=time.time(); time.sleep(1); [do(truth,p,'begins') for p in SIT]; stop=[False]
def play(p):
    n=0; t=0
    while not stop[0] and time.time()-T<560 and not over(p):
        m=mine(p); n+=1
        if m and not m.get('knocked_out'): quick(p,(6,0,5,2,4,1,3)[n%7],n)
        if n==4: c=cooling(p); hold(p,c[0] if c else 0,'cooling')
        if n==7: p.send(op='click',id='btn.hud.utility',force=True); quick(p,0,n); hold(p,None,'swift',3000)
        if n==10: turned(p,*((390,844) if p.touch else (1024,600)),'turned')
        if n==12 and p.touch: bad(p,'before-the-reload'); p.send(op='reload',timeout_ms=60000); on(p,'match_hud',40,'reloaded'); truth(p,'reloaded')
        if n==15: turned(p,*((568,320) if p.touch else (1600,900)),'smaller')
        if n==17: c=cooling(p); hold(p,c[-1] if c else 5,'later')
        if time.time()-t>14: truth(p,f'play-{n}'); t=time.time()
        p.send(op='wait',ms=500)
do(play,nina); tell('story','the trial took',seconds=round(time.time()-T),over={p.name:over(p) for p in ALL}); [do(bad,p,'end') for p in ALL]
all(over(p) for p in SIT) or [p.until(lambda h,u:'post_match' in h['modals'],120) for p in SIT]; do(result,nina); done(*ALL)
