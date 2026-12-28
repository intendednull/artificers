"""A Live Trial: the host gives up early and reloads at once, then again; the friend on a phone gives up and stays at the summary. Do both hear how it ends?"""
from a47 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready(*ALL); mara.send(op='reload',timeout_ms=60000)
party(mara,((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375)))); lobby(mara,ALL); choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.sudden_death','Off'); start(*ALL); T=time.time(); time.sleep(2)
mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=300); mara.click('btn.forfeit.confirm'); time.sleep(.3); tell('host','gave up',seconds=round(time.time()-T)); reload_after(mara,'host-reloads-at-once',True); keep_watching(mara,'host-after-the-reload',True)
goes_on(nina,'gives-up',give_up(nina,'gives-up')); reload_after(mara,'host-reloads-while-watching',True); tell('host','that was',seconds=round(time.time()-T)); tell('story','who drives and who is there',**{p.name:state(p) for p in (nina,theo,ada)})
theo.send(op='key',key='KeyD',hold_ms=500); a=mine(theo); time.sleep(1); tell('theo','can still walk',before=a,after=mine(theo))
ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400); ada.click('btn.forfeit.confirm'); ends={}
for p in ALL: p.until(lambda h,u:'post_match' in h['modals'] and 'Last Artificer' in (u.get('readout.post.winner') or {'value':''})['value'],70) or p.problem('never hears how it ended'); ends[p.name]=summary_of(p,'the-real-end',5)
tell('story','THE END ON ALL PAGES',**{k:list(v) for k,v in ends.items()}); done(*ALL)
