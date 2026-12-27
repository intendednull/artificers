from player import *
p=Player('host',touch=sys.argv[2]=='phone')
p.send(op='open',path='/#spell=1.ball.element-Acid.on_impact.gas.element-Electricity')
hello(p,'Mara')
p.until(lambda h,u:'btn.combo.a' in u)
p.shot('mix-ab')
p.click('btn.combo.use')
p.shot('mix-summary')
# In Practice, with a book of one's own: a bolt alone, a lightning cloud, the same bolt and an electric Ball through it.
CLOUD,BOLT,BALL,ACID='ball.on_impact.gas.element-Electricity','line.element-Electricity.range_up.range_up','ball.element-Electricity','ball.on_impact.gas.element-Acid'
own_book(p,[CLOUD,BOLT,BALL,ACID])
p.click('station.hub.simulator','btn.title.sandbox'); p.until(lambda h,u:'match_hud' in h['screen'],40); time.sleep(3)
if p.touch:
    p.send(op='viewport',w=667,h=375)
    p.send(op='wait',ms=1200)
if sys.argv[2]=='quiet':
    p.click('btn.hud.pause','btn.pause.settings','tab.settings.a11y')
    if 'selected' not in p.nodes()['toggle.settings.reduced_flash']['flags']:
        p.click('toggle.settings.reduced_flash')
    tell('host','reduced flash setting',status=p.nodes()['toggle.settings.reduced_flash'])
    p.shot('quiet')
    p.click('btn.settings.close','btn.pause.resume')
for _ in range(3):   # down from the ledge to the dummy's sand
    me=next((a for a in p.people() if a.get('you')),None)
    if me and me['pos'][1]>200: break
    p.send(op='key',key='KeyD',hold_ms=800); p.send(op='wait',ms=1200)
else: p.problem('still on the ledge')
p.shot('practice-start')
def dummy(): return [a.get('hp') for a in p.people() if not a.get('you')]
for lift in (.1,.2,.3,.05,.45,.6):   # until the Ball lands on the dummy, as one does with the aim dots
    before=dummy(); p.cast(2,'try',lift=lift,power=.6,ms=3000,every=250)
    if dummy()!=before: break
else: p.problem('the Ball never reached the dummy')
for name,slot,flat in (('bolt-alone',1,True),('cloud',0,False),('bolt-into-cloud',1,True),('ball-into-cloud',2,False),('acid-into-lightning',3,False),('bolt-into-both',1,True)):
    p.cast(slot,'practice-'+name,lift=0 if flat else lift,power=.6,ms=3200,every=58)
p.shot('practice'); done(p)
