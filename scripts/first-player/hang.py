"""Shared by the stories of v0.45.0: friends on a map where things hang. They aim at the ropes as somebody does who sees them."""
from second import *
import base64,zlib
D=json.load(open(os.path.join(os.path.dirname(os.path.abspath(__file__)),'maps45.json'))); SOLID=set(D['solid'])
CUT='line.dig'+'.range_up'*7; FLAMES='ball.on_impact.gas.element-Fire.duration_up.duration_up'; TRAP='ball.when_near.explosive.gas'
FRAMES='''(() => { const f = window.__frames = []; const on = t => { f.push(Math.round(t * 10) / 10); if (f.length > 20000) f.splice(0, 5000); requestAnimationFrame(on); }; requestAnimationFrame(on); })()'''
class Map:
    def __init__(s,key): m=D['maps'][key]; s.key=key; s.w,s.h=m['size']; s.c=zlib.decompress(base64.b64decode(m['cells'])); s.pieces=m['pieces']
    def solid(s,x,y): return 0<=x<s.w and 0<=y<s.h and s.c[int(y)*s.w+int(x)] in SOLID
    def between(s,a,b):
        n=int(math.dist(a,b)); return sum(s.solid(a[0]+(b[0]-a[0])*i/n,a[1]+(b[1]-a[1])*i/n) for i in range(6,max(7,n-3)))
def js(p,x):
    p.send(op='eval',js=x)
    try: return json.load(open(p.d+'/eval.json'))
    except (OSError,ValueError): return None
def mine(p,g=None): return next((a for a in p.people(g) if a.get('you')),None)
def look_of(g): v=(g.get('respawn') or {}).get('view') or g['view']; return {'view':v,'map':(g.get('respawn') or {}).get('map') or g['map']}
def at(p,cell,g=None): return p.on_screen(look_of(g or p.game()),cell)
def shoot(p,slot,cell,g=None):
    """What to do to send the spell of this shortcut straight at a cell. None when the cell is off the screen."""
    p.send(op='click',id=f'btn.hud.spell.{slot}'); q=None
    for k in range(5 if not p.touch else 1):   # the view of a large map follows the pointer, so aim in steps
        g=p.game(); me=mine(p,g); W,H=look_of(g)['view']['size']; n=at(p,cell,g)
        if not me: return None
        if p.touch: break
        n=(min(max(n[0],8),W-8),min(max(n[1],8),H-8)); done_=q and math.dist(n,q)<2; q=n; p.send(op='hover',x=round(q[0]),y=round(q[1])); p.send(op='wait',ms=350)
        if done_: break
    if not p.touch:
        real=at(p,cell); tell(p.name,'aims',off_by_px=round(math.dist(real,q),1)); return dict(op='click_at',x=round(q[0]),y=round(q[1]),hold_ms=700) if math.dist(real,q)<14 else None
    a=math.atan2(cell[1]-(me['pos'][1]-7),cell[0]-me['pos'][0]); x,y=W*.5,H*.42; return dict(op='drag',**{'from':[x,y],'to':[x-math.cos(a)*115,y-math.sin(a)*115],'steps':6,'step_ms':40,'hold_end_ms':250})
def heard(p): return js(p,"(() => { try { return JSON.parse(window.__artificers_audio.snapshot()); } catch (e) { return String(e); } })()")
def walk(p,x,limit=9,near=6):
    """Walks until the feet are at this column, jumping when stuck."""
    t=time.time(); last=None
    while time.time()-t<limit:
        m=mine(p)
        if not m or m.get('knocked_out'): return False
        d=x-m['pos'][0]
        if abs(d)<=near: return True
        stuck=last is not None and abs(m['pos'][0]-last)<2; last=m['pos'][0]; ms=int(min(700,max(60,abs(d)*14)))
        if p.touch: p.send(op='drag',**{'from':[85,p.H*.72],'to':[85+(55 if d>0 else -55),p.H*.72-(45 if stuck else 0)],'steps':3,'step_ms':20,'hold_end_ms':ms})
        elif stuck: p.send(op='hold',keys=['KeyD' if d>0 else 'KeyA','KeyW'],ms=ms)
        else: p.send(op='key',key='KeyD' if d>0 else 'KeyA',hold_ms=ms)
    return False
def state_of(p,g=None): return [dict(hp=a.get('hp'),pos=a.get('pos'),out=bool(a.get('knocked_out')),you=bool(a.get('you'))) for a in p.people(g)]
def room(host,friends,book=(CUT,FLAMES,TRAP)):
    """A party of these, each with the same three spells in a book of their own."""
    host.look(); own_book(host,book); host.click('station.hub.simulator','btn.party.open'); host.type('input.party.name','Mara'); host.click('btn.party.create'); code=host.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
    def come(a): p,name,size=a; p.H=size[1] if size else 720; first_visit(p,name,'/#p='+code,size); own_book(p,book)
    t=[Thread(target=come,args=(a,)) for a in friends]; [x.start() for x in t]; [x.join() for x in t]; host.H=720; n=len(friends)+1
    host.until(lambda h,u:f'{n}/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],60); return code
def choose(p,k,v):
    if k not in p.nodes(): p.click('btn.lobby.toggle_rules')
    r=p.send(op='select',id=k,option=v); p.send(op='wait',ms=1500); got=(p.nodes().get(k) or {}).get('value') or ''
    if v.lower() not in got.lower(): p.problem(f'cannot choose {v}: {k} says {got}, {str(r)[:300]}'); return False
    return True
def begin(host,everybody,title,live=False,endless=True):
    if 'btn.party.play' not in host.nodes(): host.click('station.hub.simulator','btn.party.open'); host.send(op='wait',ms=700)
    host.click('btn.party.play')
    for p in everybody: p.until(lambda h,u:'lobby_room' in h['screen'],60) or p.problem('is not in the lobby')
    if live: choose(host,'select.lobby.play_style','Live Trial')
    choose(host,'select.lobby.map',title)
    if endless: choose(host,'select.lobby.sudden_death','Off')
    host.shot('lobby-'+title.replace(' ','-')); start(*everybody); g=host.game(); tell('story',f'{title}: the match begins',live=g.get('live'),level=g.get('level_title'),people=len(host.people(g))); [js(p,FRAMES) for p in everybody]
def frames(p,since,until):
    """How evenly did the picture come between these two moments of the page's own clock?"""
    f=js(p,f'window.__frames.filter(t => t >= {since} && t <= {until})') or []; d=sorted(b-a for a,b in zip(f,f[1:]))
    return dict(pictures=len(f),middle_ms=round(d[len(d)//2],1),worst_ms=round(d[-1],1),above_100ms=sum(x>100 for x in d)) if d else None
now=lambda p: js(p,'performance.now()')
def all_give_up(host,others):
    for p in others:
        if 'post_match' not in p.look()[0]['modals'] and 'btn.hud.pause' in p.nodes(): p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=600); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm'); p.send(op='wait',ms=800)
    host.until(lambda h,u:'post_match' in h['modals'],90) or host.problem('the match does not end')
def summary(p,tag):
    h,u,_=p.look(); tell(p.name,tag+': what the summary says',nodes={k:(d['label']+' | '+d['value'])[:1500] for k,d in u.items() if 'post' in k and not k.startswith('btn')}); p.shot(tag+'-summary')
def back(everybody):
    for p in everybody:
        if 'btn.post.main_menu' in p.nodes(): p.click('btn.post.main_menu')
        elif 'btn.hud.leave' in p.nodes(): p.click('btn.hud.leave')
        p.until(lambda h,u:'title' in h['screen'],25) or p.problem('is not back in the Lab')
