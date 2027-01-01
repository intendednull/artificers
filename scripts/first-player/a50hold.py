"""A quiet Live Trial for two: a finger and a pointer rest on spells that cool down, the phone is turned, the windows change, a reload in the middle."""
from a50 import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); ready50(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
party(mara,((nina,'Nina',(667,375)),)); lobby(mara,ALL); choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.map','Gallows Bridges'); choose(mara,'select.lobby.sudden_death','Off'); start(*ALL); time.sleep(3)
def up(p):
    """Shoots up and away, so that nobody is hurt."""
    W,H=size(p)
    if p.touch: p.send(op='drag',**{'from':[W*.5,H*.42],'to':[W*.5+20,H*.42+105],'steps':5,'step_ms':30})
    else: p.send(op='click_at',x=W//2,y=130,hold_ms=60)
def fire(p,slots):
    for s in slots: p.send(op='click',id=f'btn.hud.spell.{s}',force=True); up(p); p.send(op='wait',ms=1500)
def run(p):
    do(truth,p,'begins'); fire(p,(6,5,4,3)); tell(p.name,'cools',slots=cooling(p))
    for s in (4,6,5,3): do(hold,p,s,f'cooling-{s}',4500)
    do(truth,p,'after-holding'); do(hold,p,0,'ready-0',2500); p.send(op='click',id='btn.hud.utility',force=True); up(p); p.send(op='wait',ms=700); do(hold,p,None,'swift',3500)
    fire(p,(2,3)); do(turned,p,*((390,844) if p.touch else (1024,600)),'turned'); do(hold,p,(cooling(p) or [2])[0],'after-turning',3500)
    do(bad,p,'before-the-reload'); p.send(op='reload',timeout_ms=60000); do(on,p,'match_hud',40,'reloaded'); p.until(lambda h,u:'btn.hud.spell.0' in u and 'Catching' not in (u.get('hud.banner.turn') or {'value':''})['value'],60); do(truth,p,'reloaded')
    fire(p,(5,6)); do(turned,p,*((568,320) if p.touch else (1600,900)),'smaller'); do(hold,p,(cooling(p) or [5])[-1],'after-the-reload',4500); do(truth,p,'end'); do(bad,p,'end')
both((do,run,mara),(do,run,nina)); do(all_give_up,mara,(nina,)); do(result,*ALL); done(*ALL)
