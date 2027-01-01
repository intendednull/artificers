from player import *
device=sys.argv[2]
p=Player('visitor',device!='desktop')
def wait(ms=350):p.send(op='wait',ms=ms)
def shot(tag):
    wait()
    p.shot(tag)
    u=p.nodes()
    tell(device,tag,nodes={k:v for k,v in u.items() if k.startswith(('btn.combo','select.combo','btn.craft.try','btn.craft.clear','meter.craft','slot.craft.rune','readout.combo'))})
    return u
first_visit(p,'Mica')
if device=='cut':p.send(op='cutouts',side=59,bottom=16)
p.click('station.hub.crafting')
wait(2500)
shot('anvil')
p.click('slot.craft.rune.1')
shot('straight')
p.click('filter.craft.category.modifier')
wait()
p.click('card.craft.rune.bounce')
shot('bounce')
p.click('btn.craft.add_rune')
shot('added')
done(p)
