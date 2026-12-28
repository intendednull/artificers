"""The walking dummy: alone, into a trap, and in a Practice that a friend joins later."""
from hang import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); mara.H=720; WALK='toggle.sandbox.walk_dummies'
def dummies(p): return [a.get('pos') for a in p.people() if not a.get('you')]
def path(p,seconds):
    t=time.time(); out=[]
    while time.time()-t<seconds: out.append(dummies(p)); time.sleep(.4)
    return out
def walked(p,tag,seconds=8):
    a=path(p,seconds); xs=[q[0][0] for q in a if q]; tell(p.name,tag,switch=(p.nodes().get(WALK) or {}).get('flags'),dummy_columns=xs[::3],from_to=[min(xs),max(xs)] if xs else None,dummies=len(a[-1]) if a else 0); return (max(xs)-min(xs)) if xs else 0
room(mara,((nina,'Nina',(667,375)),)); mara.send(op='key',key='Escape'); mara.send(op='wait',ms=600)
mara.click('station.hub.simulator','btn.title.sandbox'); mara.until(lambda h,u:WALK in u,40); mara.send(op='wait',ms=2500); mara.shot('practice-alone')
walked(mara,'the switch is off',4)>3 and mara.problem('the dummy walks although nobody switched it on')
mara.click(WALK); mara.send(op='wait',ms=800); mara.shot('switched-on'); walked(mara,'the switch is on',9)>10 or mara.problem('the dummy does not walk')
g=mara.game(); d=dummies(mara); hp=state_of(mara)
if d:   # a trap on the way of the dummy
    x,y=d[0]; do=shoot(mara,2,(x+40,y)); mara.film('trap-and-dummy',12000,300,do); tell('host','a trap on its way',before=hp,after=state_of(mara))
nina.until(lambda h,u:'title' in h['screen'],10); nina.click('station.hub.simulator','btn.party.open'); nina.send(op='wait',ms=900); nina.click('btn.party.join_practice'); nina.until(lambda h,u:'match_hud' in h['screen'],40) or nina.problem('does not get into Practice'); nina.send(op='wait',ms=2500)
walked(nina,'the friend who came later sees',8)>10 or nina.problem('the friend sees no walking dummy'); nina.shot('friend-sees-it'); nina.film('friend-watches',5000,250); a,b=dummies(mara),dummies(nina); tell('story','the dummy on both pages',host=a,friend=b)
WALK in nina.nodes() and (nina.click(WALK),nina.send(op='wait',ms=1500)); tell('host','after the friend pressed the switch',host=(mara.nodes().get(WALK) or {}).get('flags'),friend=(nina.nodes().get(WALK) or {}).get('flags'))
walked(mara,'after the friend switched it off',5)>6 and mara.problem('it still walks after it was switched off'); mara.click('btn.sandbox.spawn_dummy'); mara.click(WALK); mara.send(op='wait',ms=700); walked(mara,'a second dummy, switched on again',7); mara.shot('two-dummies'); done(*ALL)
