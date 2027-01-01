"""Crown Hunt with knockouts and respawns, a reload while down or just after, a watcher."""
from a50 import *
from a46 import cards,crown,names
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); SIT=(mara,nina,theo); ready50(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
party(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(640,360)))); ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.play_style','Crown Hunt'); choose(mara,'select.lobby.sudden_death','Off'); start(*SIT); time.sleep(1); do(truth,nina,'begins')
def down(p,tag):
    a=p.send(op='knock_out',ms=60000,timeout_ms=80000); a.get('ok') or over(p) or p.problem('is not knocked out '+str(a.get('error'))[:200]); line=[]; t=time.time(); p.shot(tag+'-down')
    while time.time()-t<14:
        u=p.nodes(); b=(u.get('hud.banner.turn') or {}).get('value'); line.append((round(time.time()-t,1),b,len([k for k in u if 'btn.hud.spell' in k]))) if not line or line[-1][1]!=b else None
        if (mine(p) or {}).get('hp',0)>0 and b in ('Shielded','Crown Hunt'): break
        time.sleep(.15)
    p.shot(tag+'-back'); do(truth,p,tag+'-respawned'); tell(p.name,'DOWN AND BACK '+tag,line=line)
def same(tag):
    c={p.name:cards(p) for p in SIT}; tell('story',tag+': lives and crown',names=names(mara),**c); len({str(x) for x in c.values()})==1 or mara.problem(tag+': the pages differ'); both(*[(do,truth,p,tag) for p in ALL])
both((do,watches,ada,'ada-watches'),(do,down,theo,'theo-1'),(do,down,nina,'nina-1')); do(same,'two-down'); [p.shot('crown') for p in ALL]
both((do,down,mara,'mara-1'),(do,down,nina,'nina-2')); do(same,'leader-down'); do(hold,nina,(cooling(nina) or [0])[0],'after-respawn'); nina.send(op='reload',timeout_ms=60000); do(on,nina,'match_hud',40,'reloaded'); do(same,'reloaded')
def fight():
    for k in range(8):
        for p in SIT: (mine(p) or {}).get('hp',0)>0 and quick(p,(5,0,2,6)[k%4],k)
        k%3==2 and same(f'fight-{k}')
do(fight); both((do,down,theo,'theo-2'),(do,down,mara,'mara-2')); do(same,'late'); [do(bad,p,'end') for p in ALL]; do(all_give_up,mara,(nina,theo)); do(result,*SIT); ada.shot('end'); done(*ALL)
