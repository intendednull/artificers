"""Does a hanging piece answer only to one's own aim, and only once it has moved? In turns on Gallows Bridges: Mara's mouse already rests on a rope when her turn begins. Theo plays, Ada watches, and the replay is watched."""
from a48 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); SIT=(mara,nina,theo); R48=json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'ropes48.json')))
mara.send(op='downloads'); party(mara,((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375)))); ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.map','Gallows Bridges'); choose(mara,'select.lobby.turn_timer','30s'); choose(mara,'select.lobby.sudden_death','Off'); start(*SIT); time.sleep(2)
'btn.craft.cancel' in ada.nodes() and ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,40); ada.click('btn.party.watch'); on(ada,'match_hud',40,'ada-watches')
H=[(tuple(s['cell']),q['name'],s['hemp']) for q in R48['gallows_bridges'] for s in q['supports']]
def spot(p,cell): q=at(p,cell); return round(q[0]),round(q[1])
def nearest(p,hemp=True): m=mine(p); return min((x for x in H if x[2] or not hemp),key=lambda x:math.dist(m['pos'],x[0]))
def film_all(tag,ms,do): t=[Thread(target=p.film,args=(f'{tag}-{p.name}-other',ms,150)) for p in (theo,nina,ada)]; [x.start() for x in t]; mara.film(tag+'-mara',ms,60,do); [x.join() for x in t]
def my(p,limit=130): return p.until(lambda h,u:h['turn_phase']=='action' and h['whose_turn']=='Your Turn',limit)
def not_my(p,limit=60): return p.until(lambda h,u:h['whose_turn']!='Your Turn',limit)
try:
    # The first turn, and the mouse has not been touched in this match.
    if my(mara): mara.film('first-turn-untouched',3000,60); mara.shot('first-turn-untouched')
    for k,(cell,name,_) in enumerate((nearest(mara),('level',"straight to the right",0),nearest(mara))):
        not_my(mara); m=mine(mara); q=spot(mara,(m['pos'][0]+90,m['pos'][1]-7)) if cell=='level' else spot(mara,cell); mara.send(op='hover',x=q[0],y=q[1]); tag=f'rest-{k}'; mara.film(tag+'-in-anothers-turn',2000,100); tell('host',tag+': the mouse rests on',thing=name,cell=cell,at=q,me=m['pos'])
        my(mara); w=spot(mara,(m['pos'][0]+90,m['pos'][1]-7)) if cell=='level' else spot(mara,cell); mara.film(tag+'-turn-has-begun',3500,60); mara.shot(tag+'-turn-has-begun'); tell('host',tag+': the camera has it at',before=q,now=w)
        film_all(tag+'-moved',3500,dict(op='hover',x=w[0]+2,y=w[1]+1)); mara.shot(tag+'-moved')
        if k==2: mara.send(op='click',id='btn.hud.spell.0'); mara.send(op='hover',x=w[0],y=w[1]); film_all(tag+'-cast',5000,dict(op='click_at',x=w[0],y=w[1],hold_ms=800)); mara.shot('after-the-cast')
    my(nina); nina.film('phone-turn-begins',2500,80); nina.shot('phone-turn-begins'); cell,name,_=nearest(nina); m=mine(nina); a=math.atan2(cell[1]-(m['pos'][1]-7),cell[0]-m['pos'][0]); t=Thread(target=ada.film,args=('phone-aims-ada',5000,150)); t.start(); nina.film('phone-aims',5000,60,dict(op='drag',**{'from':[320,150],'to':[320-math.cos(a)*115,150-math.sin(a)*115],'steps':10,'step_ms':60,'hold_end_ms':2500})); t.join(); tell('nina','aimed at',thing=name,distance=round(math.dist(m['pos'],cell)))
except Exception as e: mara.problem('broke off '+repr(e)[:300]); traceback.print_exc()
all_give_up(mara,(nina,theo)); mara.click('btn.post.watch_replay'); mara.until(lambda h,u:'readout.replay.status' in u,20); mara.click('btn.replay.speed'); mara.film('the-replay',60000,250); tell('host','the replay',end=status(mara)); done(*ALL)
