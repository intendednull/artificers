from player import *
p=Player('host',touch=True)
hello(p,'Mara')
p.click('station.hub.simulator','btn.title.quick_duel')
p.until(lambda h,u:'lobby_room' in h['screen'])
p.click('btn.lobby.kick.1','btn.lobby.add_bot')
start(p)
p.until(lambda h,u:h['turn_phase']=='action',50)
p.send(op='wait',ms=1500)
p.shot('still')
for n,key in enumerate(('KeyD','KeyA')):
    p.film(f'step-{n}',2600,55,do=dict(op='key',key=key,hold_ms=800))
    p.shot(f'stopped-{n}')
done(p)
