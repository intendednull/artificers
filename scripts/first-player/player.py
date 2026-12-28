"""What the stories share: a person at a seat of scripts/qa-seat.mjs who looks, clicks, aims by eye and is filmed."""
import json,math,os,sys,time
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); from seatlib import Seat
OUT=sys.argv[1]; T0=time.time(); LOG=open(OUT+'/story.jsonl','a')
def tell(who,what,/,**more):
    more={(k+'_' if k in ('at','who','what') else k):v for k,v in more.items()}; e=dict(at=round(time.time()-T0,1),who=who,what=what,**more); LOG.write(json.dumps(e)+'\n'); LOG.flush(); print(f"{e['at']:7.1f} {who}: {what} {json.dumps(more) if more else ''}"[:600],flush=True)
class Player(Seat):
    def __init__(s,name,touch=False): super().__init__(OUT+'/'+name,name); s.touch=touch; s.films=0; s.taps=0; s.lift=.25; s.lifts=[.45,.1,.6,.3]; s.problems=[]
    def look(s): s.send(op='look'); return s.ui()
    def nodes(s): return s.look()[1]
    def click(s,*ids,wait=20000):
        for i in ids:
            s.send(op='wait',until={'node':i},timeout_ms=wait); a=s.send(op='click',id=i); s.taps+=1
            if not a.get('ok'): s.problem(f"cannot press {i}: {a.get('error','')[:120]}")
    def type(s,i,t): s.send(op='type',id=i,text=t)
    def problem(s,m): s.problems.append(m); tell(s.name,'PROBLEM '+m)
    def until(s,f,limit=40):
        t=time.time()
        while time.time()-t<limit:
            h,u,_=s.look()
            if f(h,u): return h,u
            s.send(op='wait',ms=400)
    def shot(s,tag): s.send(op='look'); super().shot(tag); tell(s.name,'picture '+tag)
    def game(s):
        s.send(op='game')
        try: return json.load(open(s.d+'/game.json')) or {}
        except (OSError,ValueError): return {}
    def film(s,name,ms=4000,every=250,do=None):
        s.films+=1; n=''.join(c if c.isalnum() or c in '_-' else '-' for c in f'{s.films:02d}-{name}'); s.send(op='film',name=n,ms=ms,every=every,timeout_ms=ms*4+20000,**({'do':do} if do else {}))
        try: log=json.load(open(f'{s.d}/film/{n}/log.json'))
        except (OSError,ValueError): return s.problem('no film '+n)
        hp=[[a.get('hp') for a in ((l['game'] or {}).get('observed') or {}).get('artificers',[])] for l in log]
        tell(s.name,'film '+n,pictures=len(log),health=[h for i,h in enumerate(hp) if i==0 or h!=hp[i-1]]); return log
    def people(s,g=None): return ((g or s.game()).get('observed') or {}).get('artificers',[])
    def on_screen(s,g,pos):
        v=g['view']; w,h=g['map']; return (v['size'][0]/2+(pos[0]-w/2-v['center'][0])*v['ppc'],v['size'][1]/2-(h/2-pos[1]-v['center'][1])*v['ppc'])
    def aim(s,lift=.25):
        """Towards the nearest rival, as somebody does who doesn't know the arc yet: a bit above the straight line."""
        g=s.game(); p=s.people(g); me=next((a for a in p if a.get('you')),None); them=[a for a in p if not (a.get('ally') or a.get('you') or a.get('knocked_out'))]
        if not me or not them or not g.get('view'): return None
        r=min(them,key=lambda a:math.dist(a['pos'],me['pos'])); a,b=s.on_screen(g,me['pos']),s.on_screen(g,r['pos']); dx,dy=b[0]-a[0],b[1]-a[1]
        return a,b,math.atan2(dy-lift*abs(dx),dx),math.dist(me['pos'],r['pos'])
    def learn(s,before):
        """Nobody was hurt by the last cast: aim higher or lower the next time."""
        now=[a.get('hp') for a in s.people() if not a.get('you')]
        if now==before: s.lifts.append(s.lift); s.lift=s.lifts.pop(0)
    def cast(s,slot,film,lift=None,power=.8,live=False,ms=6500,every=150,deg=None):
        """Chooses the spell, aims, and is filmed from just before letting go."""
        s.send(op='click',id=f'btn.hud.spell.{slot}'); at=s.aim(s.lift if lift is None else lift)
        if not at: return tell(s.name,'nobody to aim at')
        a,b,angle,far=at; W,H=s.game()['view']['size']
        if deg is not None: angle=math.radians(-deg if b[0]>a[0] else deg-180)
        if s.touch:
            pull=16+104*power; x,y=W*.5,H*.42; do=dict(op='drag',**{'from':[x,y],'to':[x-math.cos(angle)*pull,y-math.sin(angle)*pull],'steps':6,'step_ms':40})
        else:
            x=min(max(a[0]+math.cos(angle)*170,300),W-120); y=min(max(a[1]+math.sin(angle)*170,130),H-120); do=dict(op='click_at',x=round(x),y=round(y),hold_ms=60 if live else round(1200*power))
        tell(s.name,f'casts {slot}',distance=round(far),degrees=round(-math.degrees(angle))); return s.film(film,ms,every,do)
    def my_turn(s,limit=70): return s.until(lambda h,u:'post_match' in h['modals'] or (h['turn_phase']=='action' and h['whose_turn']=='Your Turn'),limit)
def own_book(p,spells):
    """A book from spell links, one shortcut after another, as friends send them. Save & Back equips it."""
    for i,spell in enumerate(spells):
        p.send(op='open',path='/#spell=1.'+spell); hello(p,'Ilse')
        if not p.until(lambda h,u:'btn.combo.use' in u,25): p.problem('link opens nothing: '+spell); continue
        for _ in range(8):
            if p.nodes()['btn.combo.use']['label'].endswith(f'Spell {i+1}'): break
            p.click('btn.combo.next')
        tell(p.name,'takes '+spell,into=p.nodes()['btn.combo.use']['label']); p.click('btn.combo.use'); p.click('btn.craft.save_back'); p.send(op='wait',ms=1200)
def hello(p,name):
    """Answers the question for a name, if the page asks for one."""
    h,u,_=p.look()
    if 'modal.welcome' in h['modals']: tell(p.name,'the page asks for a name'); 'input.welcome.name' in p.nodes() and p.type('input.welcome.name',name); p.click('btn.welcome.enter'); p.send(op='wait',ms=1500)
def first_visit(p,name,path='/',turned=None):
    p.send(op='open',path=path)
    if turned: p.send(op='viewport',w=turned[0],h=turned[1])
    hello(p,name)
def together(host,guest,name,friend,turned,mode=None,setup=lambda h:None):
    """Host and friend in one room, by a party link."""
    host.look(); host.click('station.hub.simulator','btn.party.open'); host.type('input.party.name',name); host.click('btn.party.create')
    code=host.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
    first_visit(guest,friend,'/#p='+code,turned); host.until(lambda h,u:'btn.party.play' in u); host.click('btn.party.play')
    guest.until(lambda h,u:'lobby_room' in h['screen']); setup(host)
def start(*people):
    for p in people: p.click('btn.lobby.toggle_ready')
    people[0].until(lambda h,u:'disabled' not in u.get('btn.lobby.start_match',{'flags':'disabled'})['flags'],60); people[0].click('btn.lobby.start_match')
    for p in people: p.until(lambda h,u:'match_hud' in h['screen'])
def done(*people):
    bad=[f'{p.name}: {m}' for p in people for m in p.problems]; errors={p.name:p.look()[0].get('console_errors') for p in people}
    tell('story','end',problems=bad,console_errors=errors)
    for p in people: p.send(op='quit')
    sys.exit(1 if bad or any(e not in ('0',None) for e in errors.values()) else 0)
