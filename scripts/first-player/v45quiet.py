"""What hangs in the picture but doesn't fall: somebody shoots at the ropes of the large shelves and the outer lamps."""
from hang import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); mara.H=720
room(mara,((nina,'Nina',(667,375)),))
for title,short,spots in (('The Drowned Apothecary','apothecary',((95,80),(51,20),(210,16))),('The Belltower Foundry','foundry',((164,160),(603,160),(676,265)))):
    begin(mara,ALL,title,live=True); time.sleep(5)
    for n,cell in enumerate(spots):
        for p in ALL[:1]:
            for tries in range(4):
                me=mine(p)
                if not me or me.get('knocked_out'): p.send(op='wait',ms=2500); continue
                if math.dist(me['pos'],cell)>225: walk(p,cell[0]+(90 if me['pos'][0]>cell[0] else -90),12,25)
                p.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',30); do=shoot(p,0,cell)
                if do and math.dist(mine(p)['pos'],cell)<235: break
            else: p.problem(f'{short} {cell}: out of reach'); continue
            p.shot(f'{short}-{n}-before'); p.film(f'{short}-{n}',6000,250,do); p.shot(f'{short}-{n}-after'); tell(p.name,f'{short}: shot at the rope at {cell}',distance=round(math.dist(mine(p)['pos'],cell)))
    all_give_up(mara,ALL[1:]); back(ALL)
done(*ALL)
