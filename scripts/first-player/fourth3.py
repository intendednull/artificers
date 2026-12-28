"""The comparison's top row on narrow phones, with a party and a long name for the book."""
from second import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
def seen(p,what):
    h,u,_=p.look(); tell(p.name,what,screen=h['screen'],modals=h['modals'],nodes={k:(d['label']+' | '+d['value']+' | '+d['bounds'])[:420] for k,d in u.items() if 'party' in k or k.startswith(('station.hub.sim','btn.combo.','readout.combo'))}); p.shot(what.replace(' ','-')[:44]); return u
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
for p,name,size in ((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Adalbertina',(640,360))): first_visit(p,name,'/#p='+code,size)
mara.until(lambda h,u:'4/8' in u.get('badge.party.status',{'value':''})['value'],60); seen(mara,'the party window, all free')
mara.send(op='key',key='Escape'); mara.send(op='wait',ms=800); 'modal.party' in mara.look()[0]['modals'] and mara.click('btn.party.close')
b=Builder(ada,'combos'); b.tap('station.hub.crafting','btn.craft.add_book'); ada.type('input.craft.book_name','Marmalade Moonwalk'); b.add('explosive'); b.tap('btn.craft.save_back'); ada.until(lambda h,u:'title' in h['screen'],20) or ada.problem('Save does not lead back'); b.tap('station.hub.crafting'); b.add('size_up')
def compare(size):
    """Opens the comparison as this phone offers it: a button of its own, or an entry under More."""
    ada.send(op='viewport',w=size[0],h=size[1]); ada.send(op='wait',ms=900); u=ada.nodes(); way='btn.craft.combos' if u.get('btn.craft.combos',{}).get('bounds','none')!='none' else 'select.craft.more'
    if way=='btn.craft.combos': ada.click(way)
    else: r=ada.send(op='select',id=way,option='COMBOS'); r.get('ok') or ada.problem('More has no way to the comparison: '+str(r)[:200])
    ada.send(op='wait',ms=1200); seen(ada,f'Try combos on {size[0]} by {way}'); u=ada.nodes()
    if 'btn.combo.mine' in u: ada.click('btn.combo.mine'); ada.send(op='wait',ms=900); seen(ada,f'my spell in Try combos on {size[0]}')
    if 'btn.combo.use' not in ada.nodes(): return ada.problem(f'no comparison on {size[0]}')
    W=size[0]
    for k,d in ada.nodes().items():
        if d['bounds']=='none' or ',' not in d['bounds'] or not k.startswith(('btn.','badge.','select.','input.')): continue
        x,y,w,h=map(int,d['bounds'].split(','))
        if y<50 and (x<0 or x+w>W): ada.problem(f'{k} sticks out on {W}: {d["bounds"]}')
    ada.click('btn.combo.use'); ada.send(op='wait',ms=900)
for size in ((640,360),(568,320),(667,375),(844,390)): compare(size)
done(*ALL)
