"""The thin line round a hanging bath of which a part is already gone: seen from a desk and a phone, and while somebody else shoots at it."""
from a48 import *
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); R48=json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'ropes48.json')))
MAPS=os.environ.get('MAP49','The Acid Catacombs|Volcanic Forge').split('|'); room(mara,((nina,'Nina',(640,360)),(theo,'Theo',None)),(CUT,'ball.explosive',FLAMES)); BANG=1
def key(t): return t.lower().replace('the ','').replace(' ','_')
def off(p,cell): q=at(p,cell); mara.send(op='hover',x=round(q[0]),y=round(min(700,q[1]+170))); p.send(op='wait',ms=900)
def rope(p,q,tag):
    """Aims at each of its ropes, a thumb's rest between, and looks."""
    for i,s in enumerate(q['supports']):
        c=tuple(s['cell']); off(p,c); a=at(p,c); p.film(f'{tag}-rope{i}',1800,60,dict(op='hover',x=round(a[0]),y=round(a[1]))); p.shot(f'{tag}-rope{i}'); b=q['box']; x0,y0=at(p,(b[0],b[1])); x1,y1=at(p,(b[0]+b[2],b[1]+b[3])); tell(p.name,f'LOOK {tag}-rope{i}',box=[round(v) for v in (x0,y0,x1,y1)],rope=[round(v) for v in a],me=(mine(p) or {}).get('pos'))
def hold(p,cell,tag):
    m=mine(p)
    if not m: return tell(p.name,tag+': is down')
    a=math.atan2(cell[1]-(m['pos'][1]-7),cell[0]-m['pos'][0]); p.film(tag,5000,60,dict(op='drag',**{'from':[320,150],'to':[320-math.cos(a)*115,150-math.sin(a)*115],'steps':10,'step_ms':60,'hold_end_ms':2200}))
def alive(p): p.until(lambda h,u:(mine(p) or {}).get('hp') and not mine(p).get('knocked_out'),30)
def one(title):
    T=title.replace(' ','-'); begin(mara,ALL,title,live=True); time.sleep(3); [p.shot(T+'-whole') for p in ALL]; m=mine(mara); Q=sorted(R48[key(title)],key=lambda q:math.dist(m['pos'],(q['box'][0]+q['box'][2]/2,q['box'][1]+q['box'][3])))
    for n,q in enumerate(Q[:2]):
        x,y,w,h=q['box']; tag=f'{T}-{n}'; tell('story',tag+': this one',name=q['name'],box=q['box'],ropes=[s['cell'] for s in q['supports']],me=m['pos']); alive(mara); rope(mara,q,tag+'-whole')
        # A slice through a wall or the floor, from below, first with the ray, then with the blast.
        for k,(slot,cell) in enumerate(((0,(x+3,y+h//2)),(0,(x+w//2,y+h-2)),(BANG,(x+w-3,y+h-3)))):
            alive(mara); mara.until(lambda h_,u:(u.get(f'btn.hud.spell.{slot}') or {}).get('value')=='ready',40); s=shoot(mara,slot,cell); s and mara.film(f'{tag}-hit{k}',4000,80,s); mara.send(op='wait',ms=1200); alive(mara); rope(mara,q,f'{tag}-after{k}')
        alive(nina); hold(nina,tuple(q['supports'][0]['cell']),tag+'-phone'); nina.shot(tag+'-phone-after')
    # Mara's aim rests on a rope while Theo takes the bath apart.
    q=Q[2 if len(Q)>2 else 0]; x,y,w,h=q['box']; c=tuple(q['supports'][0]['cell']); alive(mara); alive(theo); a=at(mara,c); mara.send(op='click',id='btn.hud.spell.0'); mara.send(op='hover',x=round(a[0]),y=round(a[1])); s=shoot(theo,BANG,(x+w//2,y+h-3)); jobs=[(mara.film,T+'-theo-shoots',9000,80)]; s and jobs.append((lambda:(time.sleep(1.5),theo.send(**s)),)); t=[Thread(target=f,args=a_) for f,*a_ in jobs]; [z.start() for z in t]; [z.join() for z in t]; tell('host',T+': Theo shoots at',name=q['name'],box=q['box'],aimed=bool(s),rope=a); all_give_up(mara,ALL[1:]); back(ALL)
for m in MAPS:
    try: one(m)
    except Exception as e: mara.problem('broke off on '+m+': '+repr(e)[:300]); traceback.print_exc(); all_give_up(mara,ALL[1:]); back(ALL)
done(*ALL)
