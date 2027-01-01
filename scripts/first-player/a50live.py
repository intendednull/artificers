"""A Live Trial of two people and five bots to its own end, on a desk and a phone, with a watcher, a reload, a turned phone and another window size."""
from a50 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True); ALL=(mara,nina,ada); SIT=(mara,nina); ready50(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
party(mara,((nina,'Nina',(667,375)),(ada,'Ada',(844,390)))); ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.play_style','Live Trial')
for _ in range(5): mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=900)
mara.shot('lobby'); start(*SIT); T=time.time(); time.sleep(1); [do(truth,p,'begins') for p in SIT]; W=Thread(target=lambda:do(watches,ada,'ada-watches')); W.start(); stop=[False]
def play(p):
    n=0; t=0
    while not stop[0] and time.time()-T<560 and not over(p):
        m=mine(p); n+=1
        if m and not m.get('knocked_out'): quick(p,(6,0,5,2,4,1,3)[n%7],n)
        if n==4: c=cooling(p); hold(p,c[0] if c else 0,'cooling')
        if n==7: p.send(op='click',id='btn.hud.utility',force=True); quick(p,0,n); hold(p,None,'swift',3000)
        if n==10: turned(p,*((390,844) if p.touch else (1024,600)),'turned')
        if n==12 and p is nina: bad(p,'before-the-reload'); p.send(op='reload',timeout_ms=60000); on(p,'match_hud',40,'reloaded'); truth(p,'reloaded')
        if n==15: turned(p,*((568,320) if p.touch else (1600,900)),'smaller')
        if n==17: c=cooling(p); hold(p,c[-1] if c else 5,'later')
        if time.time()-t>14: truth(p,f'play-{n}'); t=time.time()
        p.send(op='wait',ms=500)
def see():
    W.join(); k=0
    while not stop[0] and not over(ada) and time.time()-T<600: do(truth,ada,f'watch-{k}'); k+=1; k==3 and do(turned,ada,667,375,'watch-turned'); time.sleep(12)
both((do,play,mara),(do,play,nina),(do,see)); tell('story','the trial took',seconds=round(time.time()-T),over={p.name:over(p) for p in ALL}); [do(bad,p,'end') for p in ALL]
all(over(p) for p in SIT) or [p.until(lambda h,u:'post_match' in h['modals'],120) for p in SIT]; do(result,mara,nina); ada.shot('end'); done(*ALL)
