"""Which things on this map can be cut down? Mara looks from a desk, Nina from a phone of 640x360. Then they aim at the ropes, cut one, and aim again. MAP48 names the maps."""
from a48 import *
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); R48=json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'ropes48.json')))
MAPS=os.environ.get('MAP48','The Belltower Foundry|Volcanic Forge').split('|')
def near(p,cell,g=None):
    q=at(p,cell,g); W,H=look_of(g or p.game())['view']['size']; return q if q and 6<q[0]<W-6 and 6<q[1]<H-6 else None
def strips(title):
    key=title.lower().replace('the ','').replace(' ','_').replace("'",''); return [(q['name'],s,q['box']) for q in R48[key] for s in q['supports']]
def reach(p,cell): m=mine(p); return m and math.dist(m['pos'],cell)
def hover_on(p,cell,tag,ms=3500):
    """The aim comes to rest on the rope, as the mouse does by itself; nothing is pressed."""
    g=p.game(); q=near(p,cell,g)
    if not q: return tell(p.name,tag+': off the screen')
    p.film(tag,ms,60,dict(op='hover',x=round(q[0]),y=round(q[1]))); p.shot(tag+'-aimed'); return q
def hold_on(p,cell,tag):
    """On a phone: pull back until the line lies on the rope, and keep the finger there a while."""
    g=p.game(); m=mine(p,g)
    if not m: return tell(p.name,tag+': is down')
    a=math.atan2(cell[1]-(m['pos'][1]-7),cell[0]-m['pos'][0]); x,y=320,150; p.film(tag,5000,60,dict(op='drag',**{'from':[x,y],'to':[x-math.cos(a)*115,y-math.sin(a)*115],'steps':10,'step_ms':60,'hold_end_ms':2200}))
def one_map(title,live):
    T=title.replace(' ','-'); begin(mara,ALL,title,live=live); time.sleep(4); [p.shot(T+'-whole') for p in ALL]; S=strips(title); tell('story',title+': what hangs',supports=[(n,s) for n,s,_ in S])
    if not live:   # in turns: nothing may shine before the aim is moved, though the mouse may lie on a rope by chance
        r=mara.my_turn(60); mara.film(T+'-turn-begins',2500,60)
    me=[(reach(mara,tuple(s['cell'])) or 999,n,tuple(s['cell']),s,b) for n,s,b in S]; me.sort(); n=0
    for d,name,cell,s,b in me[:4]:
        tag=f'{T}-{name}-{n}'.replace(' ','-'); n+=1; live or mara.my_turn(60); mara.send(op='click',id='btn.hud.spell.0')
        o=Thread(target=lambda:theo.film(tag+'-other',3500,120)); o.start(); hover_on(mara,cell,tag); o.join(); tell('host',tag+': aims',distance=round(d),strip=s,box=b)
        if (near(mara,cell) or (0,0))[0]: mara.send(op='hover',x=640,y=600 if near(mara,cell)[1]<360 else 200); mara.send(op='wait',ms=900); mara.shot(tag+'-aimed-away')
    mine_=[(reach(nina,tuple(s['cell'])) or 999,n,tuple(s['cell'])) for n,s,_ in S]; mine_.sort()
    for d,name,cell in mine_[:2]: live or nina.my_turn(60); nina.send(op='click',id='btn.hud.spell.0'); hold_on(nina,cell,f'{T}-{name}-phone'.replace(' ','-')); tell('nina',f'{T} {name}: aimed on the phone',distance=round(d)); nina.send(op='wait',ms=6500 if live else 1500); nina.shot(f'{T}-{name}-after'.replace(' ','-'))
    # Cut the nearest one, and aim at what is left.
    d,name,cell,s,b=me[0]; tag=f'{T}-{name}-cut'.replace(' ','-')
    for k in range(3):
        if not live and not mara.my_turn(60): break
        m=mine(mara)
        if not m: break
        if math.dist(m['pos'],cell)>225: walk(mara,cell[0]+(90 if m['pos'][0]>cell[0] else -90),10,25)
        mara.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',40); do=shoot(mara,0,cell); mara.send(op='wait',ms=700); mara.shot(f'{tag}-{k}-just-before'); do and mara.film(f'{tag}-{k}',5500,70,do); mara.shot(f'{tag}-{k}-after'); nina.shot(f'{tag}-{k}-after')
        if do: break
    live or mara.my_turn(80); mara.send(op='wait',ms=1200); hover_on(mara,cell,tag+'-aims-at-the-rest'); all_give_up(mara,ALL[1:]); back(ALL)
room(mara,((nina,'Nina',(640,360)),(theo,'Theo',None)),(CUT,CUT,FLAMES)); [p.send(op='wait',ms=500) for p in ALL]
for i,m in enumerate(MAPS):
    try: one_map(m,os.environ.get('LIVE48')!='0' and i%2==0)
    except Exception as e: mara.problem('broke off on '+m+': '+repr(e)[:300]); traceback.print_exc(); all_give_up(mara,ALL[1:]); back(ALL)
done(*ALL)
