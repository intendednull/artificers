"""Somebody who builds spells: one kind of damage against a mix for about the same price, side by side; then a cast into a cloud."""
from player import *
p=Player('host'); q=Player('nina',touch=True)
SPELLS={ # what a builder tries, in the words of a spell link
 'lightning-cloud':'ball.on_impact.gas.element-Electricity.duration_up','acid-cloud':'ball.on_impact.gas.element-Acid.duration_up',
 'acid-ball-lightning-cloud':'ball.element-Acid.on_impact.gas.element-Electricity','fire-cloud-blast':'ball.explosive.on_impact.gas.element-Fire',
 'gunpowder':'ball.element-Gunpowder.explosive.size_up','acid-pool':'ball.on_impact.liquid-Acid.size_up','lava-pool':'ball.on_impact.liquid-Lava',
 'cloud-then-bolt':'ball.on_impact.gas.element-Electricity.on_expire.line.element-Electricity'}
first_visit(q,'Nina','/',(800,360))
for name,spell in SPELLS.items():
    for s in (p,q):
        s.send(op='open',path='/#spell=1.'+spell); hello(s,'Ilse')
        got=s.until(lambda h,u:'btn.combo.a' in u or any(k.startswith('err.') for k in u),25)
        if not got or 'btn.combo.a' not in got[1]: s.problem(f'the link for {name} opens nothing'); s.shot('no-'+name); continue
        a=got[1]['btn.combo.a']; tell(s.name,name,card=a['label']+' | '+a['value']); s.film('spell-'+name,5000,250)
        if name in ('lightning-cloud','acid-ball-lightning-cloud','gunpowder'):
            s.click('btn.combo.use'); s.until(lambda h,u:'readout.craft.spell_stats' in u,20); u=s.nodes()
            tell(s.name,'editor '+name,stats=u.get('readout.craft.spell_stats',{}),tips=[v['label']+' '+v['value'] for k,v in u.items() if 'hint' in k or 'mix' in k][:6]); s.shot('editor-'+name)
# In Practice, with a book of one's own: a bolt alone, a lightning cloud, the same bolt and an electric Ball through it.
CLOUD,BOLT,BALL,ACID='ball.on_impact.gas.element-Electricity','line.element-Electricity.range_up.range_up','ball.element-Electricity','ball.on_impact.gas.element-Acid'
own_book(p,[CLOUD,BOLT,BALL,ACID])
p.click('station.hub.simulator','btn.title.sandbox'); p.until(lambda h,u:'match_hud' in h['screen'],40); time.sleep(3)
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
    # The cloud's own film is short, so that the next cast meets it at its thickest.
    p.cast(slot,'practice-'+name,lift=0 if flat else lift,power=.6,ms=1500 if name in ('cloud','acid-into-lightning') else 4000,every=100)
p.shot('practice'); done(p,q)
