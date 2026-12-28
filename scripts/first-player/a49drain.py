"""The aim rests on a rope while the bath below it runs empty through a hole in its floor. Does the line follow the falling acid?"""
from a48 import *
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); R48=json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'ropes48.json')))
room(mara,((nina,'Nina',(640,360)),(theo,'Theo',None)),(CUT,'ball.explosive',FLAMES))
def one(k):
    title='The Acid Catacombs'; begin(mara,ALL,title,live=True); time.sleep(3); m=mine(mara); Q=sorted(R48['acid_catacombs'],key=lambda q:math.dist(m['pos'],(q['box'][0]+q['box'][2]/2,q['box'][1]+q['box'][3])))
    for n,q in enumerate(Q[:2]):
        x,y,w,h=q['box']; c=tuple(q['supports'][1 if n==0 else 0]['cell']); mara.until(lambda h_,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',40); s=shoot(mara,0,(x+w//2+(-1)**k*5,y+h-2)); a=at(mara,c); r=dict(op='hover',x=round(a[0]),y=round(a[1]))
        tell('host',f'DRAIN {k}-{n}',name=q['name'],box=[round(v) for v in (*at(mara,(x,y)),*at(mara,(x+w,y+h)))],rope=a,me=m['pos'])
        if s: s['hold_ms']=250; mara.send(**s); mara.film(f'drain-{k}-{n}',9000,60,r)
    all_give_up(mara,ALL[1:]); back(ALL)
for k in range(2):
    try: one(k)
    except Exception as e: mara.problem('broke off '+repr(e)[:300]); traceback.print_exc(); all_give_up(mara,ALL[1:]); back(ALL)
done(*ALL)
