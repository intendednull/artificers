from journey import *
host,nina=Player("host"),Player("nina",True)
elements=['Gunpowder','Brimstone','HexOoze','Fire']
book=['gas.element-'+e+'.duration_up' for e in elements]
host.look()
own_book(host,book)
first_visit(nina,'Nina','/',(667,375))
own_book(nina,book)
host.click('station.hub.simulator','btn.party.open')
host.type('input.party.name','Mara')
host.click('btn.party.create')
code=host.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
first_visit(nina,'Nina','/#p='+code,(667,375))
host.until(lambda h,u:'2/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],60)
lobby(host,(host,nina))
choose(host,'select.lobby.map','The Powder Mill')
choose(host,'select.lobby.play_style','Live Trial')
start(host,nina)
host.send(op='wait',ms=2500)
record(host,'spellbooks')
record(nina,'phone')
for i in range(8):
    if over(host):break
    def cast(p,j):
        index=j%4
        node='btn.hud.spell.'+str(index)
        tell(p.name,'selected',slot=index,element=elements[index],spell=p.nodes().get(node))
        p.cast(index,elements[index],power=.45,live=True,ms=2600,every=160,deg=18)
        g=p.game()
        tell(p.name,'fired',tick=g.get('tick'),casts=g.get('recent_casts'),people=state_of(p,g))
    run_parallel(lambda:cast(host,i),lambda:cast(nina,i+1))
if not over(host):all_give_up(host,[nina])
if over(host):record(host,'result')
done(host,nina)
