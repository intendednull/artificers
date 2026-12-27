from player import *
p=Player('host',touch=True)
for w,h in [(667,375),(844,390)]:
    p.send(op='viewport',w=w,h=h)
    p.send(op='open',path='/#spell=1.ball.element-Acid.on_impact.gas.element-Electricity')
    hello(p,'Mara')
    p.until(lambda h,u:'btn.combo.a' in u)
    p.shot(f'AB-{w}')
    p.click('btn.combo.use')
    p.until(lambda h,u:'readout.craft.spell_stats' in u)
    p.shot(f'rates-{w}')
done(p)
