"""Fire at one's own feet: standing in it while thinking, walking through it, and passing. Each seat plays the Easy Bot."""
from player import *
import threading
desk,phone=Player('host'),Player('nina',touch=True)
FLAMES='ball.on_impact.gas.element-Fire.duration_up.duration_up'; MIX='ball.on_impact.gas.element-Electricity.duration_up'
def me(p): return next((a.get('hp') for a in p.people() if a.get('you')),None)
def walk(p,right,ms):
    if p.touch: return dict(op='hold',id='hold.hud.touch.'+('right' if right else 'left'),ms=ms) if 'hold.hud.touch.right' in p.nodes() else dict(op='drag',**{'from':[85,300],'to':[85+(55 if right else -55),300],'steps':4,'step_ms':30,'hold_end_ms':ms})
    return dict(op='key',key='KeyD' if right else 'KeyA',hold_ms=ms)
def passing(p,name):
    b='btn.hud.touch.pass' if p.touch else 'btn.hud.pass'; t=time.time(); p.send(op='click',id=b); p.film(name,9000,300,do=dict(op='click',id=b))
    got=p.my_turn(60); tell(p.name,'from pass to the next own turn',seconds=round(time.time()-t,1),health=me(p)); return got
def play(p,turned):
    first_visit(p,'Ilse','/',turned) if turned else hello(p,'Ilse')
    own_book(p,[FLAMES,MIX]); p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],30); start(p)
    for n,(slot,power) in enumerate(((0,.3),(None,0),(1,.3),(None,0))):
        got=p.my_turn(90)
        if not got or 'post_match' in got[0]['modals']: break
        a=me(p); p.film(f'standing-{n}',4000,250); b=me(p); tell(p.name,'stood still while thinking',before=a,after=b)
        for right in ((True,False) if n else ()): p.film(f"walking-{n}-{'right' if right else 'left'}",2200,150,do=walk(p,right,350))
        tell(p.name,'walked',before=b,after=me(p))
        if slot is None:
            if not passing(p,f'pass-{n}'): break
        # Down at the ground right in front of the feet.
        else: p.cast(slot,f'at-my-feet-{n}',lift=-.9,power=power,ms=8000,every=250); tell(p.name,'after the cast',health=me(p))
    p.shot('end')
t=[threading.Thread(target=play,args=a) for a in ((desk,None),(phone,(844,390)))]; [x.start() for x in t]; [x.join() for x in t]; done(desk,phone)
