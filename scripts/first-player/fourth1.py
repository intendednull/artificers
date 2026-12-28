"""What is new, in the Lab and after a match: who does what, the way into a friend's Practice, the comparison's top row, and what the summary counts."""
from second import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
def seen(p,what):
    h,u,_=p.look(); tell(p.name,what,screen=h['screen'],modals=h['modals'],nodes={k:(d['label']+' | '+d['value']+' | '+d['bounds'])[:420] for k,d in u.items() if 'party' in k or k.startswith(('station.hub.sim','btn.combo.','readout.combo'))}); p.shot(what.replace(' ','-')[:44]); return u
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
for p,name,size in ((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Adalbertina',(640,360))): first_visit(p,name,'/#p='+code,size)
mara.until(lambda h,u:'4/8' in u.get('badge.party.status',{'value':''})['value'],60); seen(mara,'the party window, all free')
mara.send(op='key',key='Escape'); mara.send(op='wait',ms=800); 'modal.party' in mara.look()[0]['modals'] and mara.click('btn.party.close')
# Everybody goes somewhere else. Ada stands in the Lab and looks around.
theo.click('station.hub.simulator'); theo.send(op='wait',ms=800); seen(theo,'what the Simulator offers')
theo.click('btn.title.sandbox'); theo.until(lambda h,u:'match_hud' in h['screen'],30) or theo.problem('is not in Practice')
mara.click('station.hub.crafting'); nina.click('station.hub.customize'); ada.send(op='wait',ms=2500); seen(ada,'the Lab while friends are busy'); ada.film('the-lab',2000,500)
ada.click('station.hub.simulator'); ada.send(op='wait',ms=900); u=seen(ada,'the Simulator while Theo practises')
if 'btn.party.join_practice' not in u and 'btn.party.open' in u: ada.click('btn.party.open'); ada.send(op='wait',ms=900); u=seen(ada,'the party window while Theo practises')
if 'btn.party.join_practice' in u:
    ada.click('btn.party.join_practice'); ok=ada.until(lambda h,u:'match_hud' in h['screen'],30); ada.send(op='wait',ms=2500); seen(ada,'joined Theo'); seen(theo,'Theo has company')
    tell('ada','who is in this Practice',people=len(ada.people()),of_theo=len(theo.people())); ok or ada.problem('pressing join leads nowhere')
else: ada.problem('no button to join Theo')
seen(mara,'the Workshop while they practise')
# The comparison's top row on the narrowest phone, with a long name for the book.
def leave(p):
    if 'btn.practice.return_lab' in p.nodes(): p.click('btn.practice.return_lab')
    else: p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=700); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm')
    p.until(lambda h,u:'title' in h['screen'],20) or p.problem('does not get back to the Lab')
leave(ada); leave(theo)
b=Builder(ada,'combos'); b.tap('station.hub.crafting','btn.craft.add_book'); ada.type('input.craft.book_name','Marmalade Moonwalk'); b.add('explosive'); ada.send(op='wait',ms=500)
k='btn.craft.combos' if ada.nodes().get('btn.craft.combos',{}).get('bounds','none')!='none' else None
if k is None: ada.problem('the way to Try combos is not on the first page'); ada.click(next((x for x in ada.nodes() if 'tools' in x or 'more' in x),'btn.craft.combos'))
ada.click('btn.craft.combos'); ada.send(op='wait',ms=900); seen(ada,'Try combos on 640'); 'btn.combo.mine' in ada.nodes() and ada.click('btn.combo.mine'); ada.send(op='wait',ms=900); seen(ada,'my spell in Try combos on 640')
for size in ((568,320),(667,375),(844,390)): ada.send(op='viewport',w=size[0],h=size[1]); ada.send(op='wait',ms=900); seen(ada,f'my spell in Try combos on {size[0]}')
ada.send(op='viewport',w=640,h=360); ada.click('btn.combo.use'); ada.click('btn.craft.save_back'); mara.click('btn.craft.cancel'); nina.click('btn.wardrobe.cancel')
for p in ALL: p.send(op='wait',ms=900); 'title' in p.look()[0]['screen'] or p.problem('is not in the Lab before the match: '+p.look()[0]['screen'])
# A short match in turns. Then everybody else gives up, and all read the summary.
mara.click('station.hub.simulator','btn.party.open'); mara.send(op='wait',ms=700); mara.click('btn.party.play')
for p in ALL: p.until(lambda h,u:'lobby_room' in h['screen'],40)
start(*ALL); t=time.time(); n=0
while time.time()-t<420 and n<14:
    who=None
    for p in ALL:
        h,u,_=p.look()
        if 'post_match' in h['modals']: n=99
        if h['turn_phase']=='action' and h['whose_turn']=='Your Turn': who=(p,u); break
    if n==99: break
    if not who: time.sleep(.4); continue
    p,u=who; n+=1; before=[a.get('hp') for a in p.people()]; s=next((i for i in (6,5,4,2,0) if (u.get(f'btn.hud.spell.{i}') or {}).get('value')=='ready'),0)
    p.cast(s,f'turn-{n}',power=.8,ms=4500,every=500); after=[a.get('hp') for a in p.people()]; tell(p.name,f'turn {n}',spell=(u.get(f'btn.hud.spell.{s}') or {}).get('label'),lost=[(x or 0)-(y or 0) for x,y in zip(before,after)]); p.learn(before[1:])
for p in ALL[1:]:
    if 'post_match' not in p.look()[0]['modals'] and 'btn.hud.pause' in p.nodes(): p.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'); p.send(op='wait',ms=1200)
mara.until(lambda h,u:'post_match' in h['modals'],60) or mara.problem('the match does not end')
for p in ALL:
    p.until(lambda h,u:'post_match' in h['modals'],20); h,u,_=p.look(); tell(p.name,'what the summary says',nodes={k:(d['label']+' | '+d['value'])[:2600] for k,d in u.items() if 'post' in k and not k.startswith('btn')}); p.shot('summary')
    W,H=(640,360) if p is ada else (667,375) if p is nina else (1280,720)
    if p.touch: p.send(op='drag',**{'from':[W*.5,H*.62],'to':[W*.5,H*.2],'steps':8,'step_ms':30,'hold_end_ms':250})
    else: p.send(op='hover',id='panel.post.cast_log')
    p.send(op='wait',ms=900); p.shot('summary-the-log')
    if p.touch: p.send(op='drag',**{'from':[W*.5,H*.62],'to':[W*.5,H*.2],'steps':8,'step_ms':30,'hold_end_ms':250}); p.send(op='wait',ms=700); p.shot('summary-the-log-further')
done(*ALL)
