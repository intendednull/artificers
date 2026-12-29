"""A real local Quick Duel with the starter Ignis book and a bot.
Approach the real powder on foot during the first turn. No map or spawn changes."""
from weather import *
def play(p,mapname,size):
    if size:
        first_visit(p,'Nina',turned=size[:2]);sizes(p,size)
    else:p.look()
    p.click('station.hub.simulator','btn.title.quick_duel')
    p.until(lambda h,u:'btn.lobby.start_match' in u,30)
    choose(p,'select.lobby.map',mapname)
    p.shot('bot-lobby')
    start(p)
    p.shot('begin')
    turn=-1;casts=0;t=time.time()
    while time.time()-t<500:
        if over(p):break
        g=p.game()
        if g.get('phase')=='Action' and g.get('driver')=='human' and g.get('turn')!=turn:
            turn=g['turn']
            me=mine(p,g)
            if not me:continue
            x,y=me['pos']; left=x<256
            aim=0 if left else 180
            if casts==0:
                walkpx=abs(x-((179 if left else 333) if mapname=='The Powder Mill' else (154 if left else 358)))
                steps=[]
                if walkpx:steps.append({'walk':{'dir':'right' if left else 'left','px':walkpx}})
                steps.append({'cast':{'slot':3,'aim_deg':(aim+(-8 if left else 8))%360,'power':.95,'retreat':'stay','only_if_arrived':False,'allow_self_blast':True}})
            else:
                foe=next((a for a in p.people(g) if not a.get('you')),None)
                if not foe:break
                angle=math.degrees(math.atan2(y-foe['pos'][1],foe['pos'][0]-x))
                slot=next((a['slot'] for a in g['observed']['spells'] if a['ready'] and a['slot'] in [3,4,6,7,1]),1)
                steps=[{'cast':{'slot':slot,'aim_deg':(angle+(12 if math.cos(math.radians(angle))>=0 else -12))%360,'power':.85,'retreat':'stay','allow_self_blast':True}}]
            tell(p.name,'input',turn=turn,me=me,plan=steps)
            action='window.__artificers_game.act('+json.dumps({'steps':steps})+')'
            if not casts:
                p.film('powder',ms=8000,every=100,do=dict(op='eval',js=action))
                reply=json.load(open(p.d+'/eval.json'))
            else:reply=js(p,action)
            tell(p.name,'reply',reply=str(reply)[:230])
            if isinstance(reply,dict) and reply.get('error'):
                p.problem('refused shot');js(p,"window.__artificers_game.act({steps:['end_turn']})")
            if not casts:p.shot('landing')
            casts+=1
        time.sleep(.45)
    summary(p,'over',False)
    if over(p):
        p.click('btn.post.watch_replay')
        replay(p,'duel',True)
p=Player('host');q=Player('nina',True);r=Player('ada',True)
setup(p,q,r)
parallel(lambda:play(p,'The Powder Mill',None),lambda:play(q,'Gallows Bridges',medium),lambda:play(r,'The Powder Mill',small))
done(p,q,r)
