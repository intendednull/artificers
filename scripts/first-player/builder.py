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
        s.send(op='open',path='/#spell=1.'+spell); h,u,_=s.look()
        if 'modal.welcome' in h['modals']: s.type('input.welcome.name','Ilse'); s.click('btn.welcome.enter')
        got=s.until(lambda h,u:'btn.combo.a' in u or any(k.startswith('err.') for k in u),25)
        if not got or 'btn.combo.a' not in got[1]: s.problem(f'the link for {name} opens nothing'); s.shot('no-'+name); continue
        a=got[1]['btn.combo.a']; tell(s.name,name,card=a['label']+' | '+a['value']); s.film('spell-'+name,5000,250)
        if name in ('lightning-cloud','acid-ball-lightning-cloud','gunpowder'):
            s.click('btn.combo.use'); s.until(lambda h,u:'readout.craft.spell_stats' in u,20); u=s.nodes()
            tell(s.name,'editor '+name,stats=u.get('readout.craft.spell_stats',{}),tips=[v['label']+' '+v['value'] for k,v in u.items() if 'hint' in k or 'mix' in k][:6]); s.shot('editor-'+name)
# In Practice: a lightning cloud on the dummy, then a bolt through it. And the same bolt without the cloud.
p.send(op='open',path='/'); p.click('station.hub.crafting'); u=p.nodes()
volta=next((k for k,v in u.items() if k.startswith('tab.craft.book') and v['label'].startswith('Volta')),None)
if volta: p.click(volta); p.shot('book-volta'); p.click('btn.craft.save_back')
else: p.problem('no book named Volta in the Workshop')
p.click('station.hub.simulator','btn.title.sandbox'); p.until(lambda h,u:'match_hud' in h['screen'],40); time.sleep(3)
for step,slot in (('bolt-alone',2),('cloud',4),('bolt-into-cloud',2),('second-bolt',2)): p.cast(slot,live=False,power=.7); p.film('practice-'+step,3500,120)
p.shot('practice'); done(p,q)
