"""The great bell, with four in a Live Trial, until it comes down. Who sees what, and how evenly does the picture run?"""
from hang import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))),('line.dig.range_up.range_up.range_up.range_up.range_up.range_up.range_up.size_up.size_up','ball.lob.explosive.size_up.size_up','line.dig.element-Fire'+'.range_up'*7))
begin(mara,ALL,'The Belltower Foundry',live=True); time.sleep(5); [tell(p.name,'stands',place=(mine(p) or {}).get('pos')) for p in ALL]; tell('host','sound before',snapshot=str(heard(mara))[:1500])
for n in range(9):
    p=(mara,theo)[n%2]; slot=(0,0,2,2)[n%4]; cell=((384,126),(384,130),(384,124))[n%3]; me=mine(p)
    if not me or me.get('knocked_out'): p.send(op='wait',ms=3000); continue
    p.until(lambda h,u:(u.get(f'btn.hud.spell.{slot}') or {}).get('value')=='ready',35); before=state_of(p); do=shoot(p,slot,cell)
    if not do: tell(p.name,'has no aim at the hanger'); continue
    clock={q.name:now(q) for q in ALL}; t=Thread(target=lambda:nina.film(f'bell-{n}-phone',6000,100)); t.start(); time.sleep(.5); p.send(**do); time.sleep(5.5); t.join()
    tell(p.name,f'shot {n+1} at the hanger',spell=slot,distance=round(math.dist(me['pos'],cell)),before=before,after=state_of(p),how_even={q.name:dict(before=frames(q,clock[q.name]-5000,clock[q.name]),after=frames(q,clock[q.name]+400,clock[q.name]+6000)) for q in ALL if q is not nina}); mara.shot(f'bell-{n}-after'); theo.shot(f'bell-{n}-after')
tell('host','sound after',snapshot=str(heard(mara))[:1500]); all_give_up(mara,ALL[1:]); summary(mara,'bell'); done(*ALL)
