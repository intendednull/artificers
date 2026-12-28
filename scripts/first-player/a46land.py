"""Right below when a bath comes down on dry ground: how much does it hurt, and can one see it coming on a phone?"""
from hang import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))),(CUT,'line.element-Fire'+'.range_up'*6,FLAMES))
m=Map('acid_catacombs'); begin(mara,ALL,'The Acid Catacombs',live=True); time.sleep(5); stands={p:(mine(p) or {}).get('pos') for p in ALL}; tell('story','who stands where',**{p.name:v for p,v in stands.items()})
for i,want in ((1,80),(0,432)):
    x=m.pieces[i]; X,Y,W,H=x['box']; up=[p for p in ALL if (mine(p) or {'pos':[0,999]})['pos'][1]<170]; victim=min(up,key=lambda p:abs(mine(p)['pos'][0]-want),default=None); cutter=min((p for p in ALL if p is not victim and mine(p)),key=lambda p:math.dist(mine(p)['pos'],x['supports'][0][:2]))
    if not victim: mara.problem('nobody up there'); continue
    ok=walk(victim,want,14,8); tell(victim.name,f'stands below {x["name"]}',arrived=ok,place=(mine(victim) or {}).get('pos'),box=x['box'],cutter=cutter.name)
    for j,s in enumerate(x['supports']):
        do=None
        for tries in range(3):
            cutter.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',35); do=shoot(cutter,0,s[:2])
            if do: break
        if not do: cutter.problem('no aim at '+x['name']); break
        if j: walk(victim,want,6,8)
        before=state_of(victim); victim.shot(f'under-{i}-{j}-before'); T=[Thread(target=lambda q=q:q.film(f'under-{i}-{j}',5000,70)) for q in {victim,ada,nina}-{cutter}]; [t.start() for t in T]; time.sleep(.3); cutter.send(**do); [t.join() for t in T]; tell(victim.name,f'rope {j+1} of {x["name"]} is cut above them',before=before,after=state_of(victim)); victim.shot(f'under-{i}-{j}-after'); time.sleep(1)
tell('host','sound',snapshot=str(heard(mara))[:1500]); all_give_up(mara,ALL[1:]); summary(mara,'baths'); summary(nina,'baths'); done(*ALL)
