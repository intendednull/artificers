"""Pictures of the second half hour: Add in the explanation, the tip in the match, two players burning on a phone, giving up while others play,
the first Live Trial."""
from player import *
from threading import Thread
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
def pictures(p,name,size):
    first_visit(p,name,'/',size)
    p.click('station.hub.crafting','btn.craft.add_book'); p.send(op='wait',ms=700)
    p.click('card.craft.rune.element'); p.send(op='wait',ms=700); p.shot('add-offered')
    if 'btn.craft.add_rune' in p.nodes(): p.click('btn.craft.add_rune'); p.send(op='wait',ms=700); p.shot('added')
    else: p.problem('no Add button')
    p.send(op='key',key='Escape'); p.click('btn.craft.save_back') if 'btn.craft.save_back' in p.nodes() else None; p.send(op='open',path='/'); p.send(op='wait',ms=1500)
    p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],20); p.send(op='select',id='select.lobby.spellbook.0',option='Ignis · ready-made'); p.shot('lobby')
    p.click('btn.lobby.toggle_ready','btn.lobby.start_match'); p.my_turn(60); p.shot('tip-in-the-match'); p.cast(0,'first-shot',lift=0,power=1.0,ms=4500,every=250); p.my_turn(60); p.shot('second-turn')
    p.send(op='open',path='/'); p.send(op='wait',ms=1500)
t=[Thread(target=pictures,args=a) for a in ((theo,'Theo',None),(ada,'Ada',(800,360)))]
for x in t: x.start()
for x in t: x.join()
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
first_visit(nina,'Nina','/#p='+code,(800,360))
for p in (theo,ada): p.send(op='open',path='/#p='+code); hello(p,p.name)
mara.until(lambda h,u:'4/8' in u.get('badge.party.status',{'value':''})['value'],60); mara.click('btn.party.play')
for p in (nina,theo,ada): p.until(lambda h,u:'lobby_room' in h['screen'],40)
start(*ALL)
def give_up(p): p.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'); p.send(op='wait',ms=1800); p.shot('gave-up')
give_up(nina); give_up(theo); nina.click('btn.post.main_menu'); nina.send(op='wait',ms=2500); give_up(ada); mara.until(lambda h,u:'post_match' in h['modals'],25); mara.shot('summary'); nina.send(op='wait',ms=2500); nina.shot('friends-at-the-summary')
mara.click('btn.post.rematch'); mara.until(lambda h,u:'lobby_room' in h['screen'],20); mara.send(op='select',id='select.lobby.play_style',option='Live Trial')
for p in (nina,theo,ada):
    if 'lobby_room' not in p.look()[0]['screen'] and 'btn.post.rematch' in p.nodes(): p.click('btn.post.rematch')
    p.until(lambda h,u:'lobby_room' in h['screen'],40)
for p in ALL: p.click('btn.lobby.toggle_ready')
mara.until(lambda h,u:'disabled' not in u.get('btn.lobby.start_match',{'flags':'disabled'})['flags'],60)
f=[Thread(target=lambda p=p:p.film('live-begins',6000,250)) for p in (nina,theo)]
mara.click('btn.lobby.start_match'); [x.start() for x in f]; [x.join() for x in f]
nina.shot('live-clock'); theo.until(lambda h,u:u.get('hud.timer.turn',{}).get('value')=='SD',140); nina.shot('lava-rising'); theo.shot('lava-rising'); done(*ALL)
