"""What a long wait means, in the Workshop on a phone and a desktop; burning with one rival on a phone; friends at the summary, seen from the Lab."""
from player import *
from threading import Thread
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
def wait_note(p,name,size):
    first_visit(p,name,'/',size)
    p.click('station.hub.crafting','btn.craft.add_book'); p.send(op='wait',ms=700)
    for k,card in enumerate(('liquid','gas','liquid')):
        p.click('card.craft.rune.'+card,'btn.craft.add_rune'); p.send(op='wait',ms=800); u=p.nodes()
        tell(p.name,'added '+card,wait=u['readout.craft.spell_stats']['value'],note=u.get('readout.craft.wait_note',{}).get('label')); p.shot(f'wait-{k}')
    p.send(op='open',path='/'); p.send(op='wait',ms=1500)
def burning(p,name,size):
    wait_note(p,name,size); p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],20); p.send(op='select',id='select.lobby.spellbook.0',option='Ignis · ready-made')
    p.click('btn.lobby.toggle_ready','btn.lobby.start_match'); p.my_turn(60); p.shot('before'); p.cast(4,'burns-itself',deg=-88,power=.5,ms=6000,every=200); p.shot('burning'); p.send(op='open',path='/'); p.send(op='wait',ms=1500)
t=[Thread(target=f,args=a) for f,a in ((wait_note,(theo,'Theo',None)),(burning,(ada,'Ada',(800,360))),(wait_note,(nina,'Nina',(667,375))))]
for x in t: x.start()
for x in t: x.join()
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
for p,n in ((nina,'Nina'),(theo,'Theo'),(ada,'Ada')): p.send(op='open',path='/#p='+code); hello(p,n)
mara.until(lambda h,u:'4/8' in u.get('badge.party.status',{'value':''})['value'],60); mara.click('btn.party.play')
for p in (nina,theo,ada): p.until(lambda h,u:'lobby_room' in h['screen'],40)
start(*ALL)
def give_up(p): p.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'); p.send(op='wait',ms=1500)
give_up(nina); give_up(theo); nina.click('btn.post.main_menu'); nina.send(op='wait',ms=2500)
x=Thread(target=lambda:give_up(ada)); x.start(); log=nina.film('friends',24000,500) or []; x.join(); mara.until(lambda h,u:'post_match' in h['modals'],25)
log+=nina.film('friends-later',8000,500) or []; seen=None
for l in log:
    now=[(f.get('note'),round(f['w'])) for f in ((l.get('game') or {}).get('hub_friends') or [])]
    if now!=seen: tell('nina','friends',at_ms=l['at'],shown=now,picture=l['n']); seen=now
nina.shot('friends-end'); done(*ALL)
