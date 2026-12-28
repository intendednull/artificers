"""The Foundry's lamps that don't fall, once more with a steady aim."""
from hang import *
mara,nina=Player('host'),Player('nina',touch=True); mara.H=720; room(mara,((nina,'Nina',(667,375)),)); begin(mara,(mara,nina),'The Belltower Foundry',live=True); time.sleep(5)
for n,cell in enumerate(((164,158),(164,150),(251,281))):
    mara.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',35); do=shoot(mara,0,cell)
    if not do: mara.problem(f'no aim at {cell}'); continue
    mara.shot(f'lamp-{n}-before'); mara.film(f'lamp-{n}',5000,200,do); mara.shot(f'lamp-{n}-after'); tell('host',f'shot at the chain at {cell}',distance=round(math.dist(mine(mara)['pos'],cell)))
all_give_up(mara,(nina,)); done(mara,nina)
