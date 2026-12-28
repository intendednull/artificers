"""Things that hang, in turns: four friends, two on phones, on three maps. Whoever can reach a rope cuts it, above a friend if possible."""
from hang import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(844,390))))
def play(key,title,turns):
    m=Map(key); gone=set(); cut={}; short=key.split('_')[0]; begin(mara,ALL,title); n=0; t=time.time()
    while n<turns and time.time()-t<600:
        p=None
        for q in ALL:
            h,u,_=q.look()
            if 'post_match' in h['modals']: return m
            if h['turn_phase']=='action' and h['whose_turn']=='Your Turn': p=q; break
        if not p: time.sleep(.4); continue
        n+=1; g=p.game(); me=mine(p,g); them=[a for a in p.people(g) if not a.get('you') and not a.get('knocked_out')]; best=None
        if not me: continue
        eye=(me['pos'][0],me['pos'][1]-7)
        for i,x in enumerate(m.pieces):
            if i in gone: continue
            X,Y,W,H=x['box']; under=sum(X-4<=a['pos'][0]<=X+W+4 and a['pos'][1]>Y for a in them)
            for j,s in enumerate(x['supports']):
                if (i,j) in cut: continue
                far=math.dist(eye,s[:2]); wall=m.between(eye,s[:2])
                if far<235 and shoot_ok(p,s[:2],g): best=max(best or (-1e9,),(under*300+(120 if x['bell'] else 0)-far-wall*3-60*len([1 for k in range(len(x['supports'])) if (i,k) not in cut]),i,j))
        if best and (u.get('btn.hud.spell.0') or {}).get('value')=='ready':
            _,i,j=best; x=m.pieces[i]; s=x['supports'][j]; before=state_of(p,g); do=shoot(p,0,s[:2],g); p.shot(f'{short}-{n}-aims-at-{x["name"][:16]}'); p.film(f'{short}-{n}-{x["name"][:16]}',8000,200,do); cut[(i,j)]=1; last=all((i,k) in cut for k in range(len(x['supports'])))
            if last: gone.add(i)
            after=state_of(p); tell(p.name,f'{short} turn {n}: cuts {x["name"]}',last_support=last,distance=round(math.dist(eye,s[:2])),box=x['box'],before=before,after=after)
            for q in ALL: q is not p and q.shot(f'{short}-{n}-seen-by-{q.name}')
        else:
            near=min((x for i,x in enumerate(m.pieces) if i not in gone),key=lambda x:abs(x['box'][0]+x['box'][2]/2-eye[0]),default=None)
            ok=near and walk(p,near['box'][0]+near['box'][2]/2,5); tell(p.name,f'{short} turn {n}: walks below {near and near["name"]}',arrived=ok); before=state_of(p); p.cast(1,f'{short}-{n}-fire',power=.6,ms=7000,every=300); tell(p.name,f'{short} turn {n}: fire',before=before,after=state_of(p))
        p.until(lambda h,u:h['whose_turn']!='Your Turn' or 'post_match' in h['modals'],25)
    return m
def shoot_ok(p,cell,g): q=at(p,cell,g); W,H=look_of(g)['view']['size']; return 0<q[0]<W and 0<q[1]<H
ONLY=os.environ.get('MAP45','')
for key,title,turns in (('gallows_bridges','Gallows Bridges',12),('belltower_foundry','The Belltower Foundry',12),('acid_catacombs','The Acid Catacombs',12)):
    if ONLY not in key: continue
    try: play(key,title,turns); all_give_up(mara,ALL[1:]); [summary(p,key.split('_')[0]) for p in (mara,nina)]; back(ALL)
    except Exception as e: mara.problem(f'{title} broke off: {e!r}'); traceback.print_exc(); break
done(*ALL)
