from player import *
p = Player('host', touch=True)
hello(p,'Mara')
own_book(p,['line.element-Electricity.range_up.range_up','ball.element-Acid.on_impact.gas.element-Electricity','ball.split.explosive.size_up.power_up.cooldown_up'])
p.click('station.hub.simulator','btn.title.sandbox')
p.until(lambda h,u:'match_hud' in h['screen'],40)
for w,h in [(667,375),(844,390),(579,375)]:
    p.send(op='viewport',w=w,h=h)
    p.send(op='wait',ms=900)
    for slot in [0,1,2]:
        p.click('btn.hud.spell.'+str(slot))
        p.send(op='wait',ms=500)
        p.shot(f'cast-{w}-{slot}')
done(p)
