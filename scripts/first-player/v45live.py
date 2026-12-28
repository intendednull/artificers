"""Things that hang, in a Live Trial of four. One stands below, another cuts. How evenly does the picture run when it comes down?"""
from hang import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))))
def drop(m,i,victim,cutter,short):
    x=m.pieces[i]; X,Y,W,H=x['box']; mid=X+W/2; got=walk(victim,mid,16); tell(victim.name,f'{short}: stands below {x["name"]}',arrived=got,place=(mine(victim) or {}).get('pos'),box=x['box'])
    for j,s in enumerate(x['supports']):
        for tries in range(4):
            me=mine(cutter)
            if not me or me.get('knocked_out'): cutter.send(op='wait',ms=2500); continue
            if math.dist(me['pos'],s[:2])>225: walk(cutter,s[0]+(110 if me['pos'][0]>s[0] else -110),10,25)
            cutter.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',30); do=shoot(cutter,0,s[:2])
            if do: break
        else: cutter.problem(f'{short}: cannot reach {x["name"]}'); return
        last=j==len(x['supports'])-1; before=state_of(cutter); clock={p.name:now(p) for p in ALL}; T=time.time(); victim.shot(f'{short}-{i}-{j}-just-before')
        film=Thread(target=lambda:victim.film(f'{short}-{x["name"][:14]}-{j}',7000,150)) if last else None; film and film.start(); time.sleep(.4); cutter.send(**do); time.sleep(6); film and film.join()
        rates={}
        for p in ALL:
            if p is victim and last: continue
            a=clock[p.name]; rates[p.name]=dict(before=frames(p,a-5000,a),after=frames(p,a+400,a+6400))
        tell(cutter.name,f'{short}: cuts {x["name"]} {j+1}/{len(x["supports"])}',last_support=last,before=before,after=state_of(cutter),how_even=rates); cutter.shot(f'{short}-{i}-{j}-after'); victim.shot(f'{short}-{i}-{j}-victim-after')
ONLY=os.environ.get('MAP45','')
for key,title,plan in (('belltower_foundry','The Belltower Foundry',((0,theo,mara),(2,nina,mara))),('acid_catacombs','The Acid Catacombs',((4,ada,theo),(3,nina,mara))),('gallows_bridges','Gallows Bridges',((0,theo,mara),(1,nina,theo),(5,ada,mara)))):
    if ONLY not in key: continue
    try:
        m=Map(key); short=key.split('_')[0]; begin(mara,ALL,title,live=True); time.sleep(6)
        for i,v,c in plan: drop(m,i,v,c,short)
        if short=='gallows':   # a fire that nobody meant for the rope
            s=m.pieces[2]['supports'][0]; do=shoot(mara,1,s[:2]); before=state_of(mara); do and mara.film('gallows-fire-near-a-rope',14000,350,do); tell('host','gallows: fire near a rope',before=before,after=state_of(mara),shot=bool(do))
        all_give_up(mara,ALL[1:]); summary(mara,short+'-live'); back(ALL)
    except Exception as e: mara.problem(f'{title} broke off: {e!r}'); traceback.print_exc(); break
done(*ALL)
