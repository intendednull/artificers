"""What is new in a Live Trial: how far the catching up is, and a choice of where to come back while the connection breaks."""
from player import *
from threading import Thread
CABLE='''(() => { const all = window.__cables = []; const W = window.WebSocket; const send = W.prototype.send;
W.prototype.send = function (x) { if (window.__pulled) { window.__lost = (window.__lost || 0) + 1; return; } return send.call(this, x); };
window.WebSocket = new Proxy(W, {construct(t, a) { const s = Reflect.construct(t, a); all.push(s); return s; }}); })()'''
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); stop=[False]; began=[0.]; since=lambda:round(time.time()-began[0],1)
for p in ALL: p.look(); p.send(op='eval',js=CABLE,onload=True)
mara.send(op='reload',timeout_ms=60000); mara.look()
def js(p,x):
    p.send(op='eval',js=x)
    try: return json.load(open(p.d+'/eval.json'))
    except (OSError,ValueError): return None
def re(p): return p.game().get('respawn') or {}
def cast(p,s=0):
    at=p.aim(.25)
    if not at: return
    a,b,angle,far=at; W,H=p.game()['view']['size']; p.send(op='click',id=f'btn.hud.spell.{s}'); p.send(op='click_at',x=round(min(max(a[0]+math.cos(angle)*230,60),W-60)),y=round(min(max(a[1]+math.sin(angle)*230,90),H-120)),hold_ms=50)
def fight(p):
    while not stop[0]:
        try: cast(p); p.send(op='wait',ms=7000)
        except Exception as e: tell(p.name,'fight: '+repr(e)); time.sleep(2)
def screen_of(p,v,cell):
    g=p.game(); return p.on_screen({'view':g['respawn']['view'],'map':g['respawn']['map']},cell)
def knock_out(p,limit=70):
    """At one's own feet with the heavy spells, until down."""
    t=time.time(); k=0
    while time.time()-t<limit:
        r=re(p)
        if (r.get('down') or 0)>0 or r.get('open'): return True
        if r.get('alive') and r.get('me') and r.get('view'):
            p.send(op='click',id=f'btn.hud.spell.{(6,5,4,2)[k%4]}'); k+=1; x,y=screen_of(p,r,[r['me'][0],r['me'][1]+6]); p.send(op='click_at',x=round(x),y=round(y))
        p.send(op='wait',ms=150)
    return False
def pick(p,tag,break_it):
    """Chooses where to come back. With `break_it` nothing leaves the page from just before the click on, and then the connection is gone."""
    if not knock_out(p): return p.problem(tag+': is not knocked out')
    p.shot(tag+'-down'); r=None; t=time.time()
    while time.time()-t<12:
        r=re(p)
        if r.get('open') and r.get('spots') and r['map'][0]*r['view']['ppc']<=r['view']['size'][0]+1: break
        p.send(op='wait',ms=60)
    else: return p.problem(tag+': no choice is offered')
    W,H=r['view']['size']; at=[(c,screen_of(p,r,c)) for c in r['spots']]; at=[(c,q) for c,q in at if 330<q[0]<W-200 and 120<q[1]<H-170] or at; cell,q=at[len(at)//2]; count=(r.get('sent') or {}).get('count')
    if break_it: js(p,'window.__pulled=true')
    p.send(op='click_at',x=round(q[0]),y=round(q[1])); t=time.time(); p.shot(tag+'-clicked'); s=re(p); tell(p.name,tag+': has chosen',cell=cell,sent=s.get('sent'),pick=s.get('pick'),down=s.get('down'),before=count)
    if break_it: time.sleep(.3); tell(p.name,tag+': the connection is gone',lost=js(p,'(()=>{const n=window.__lost||0; window.__pulled=false; for (const s of window.__cables) if (s.readyState<2) s.close(); return n;})()'))
    last=None
    while time.time()-t<15:
        g=p.game(); s=g.get('respawn') or {}; b=(p.nodes().get('hud.banner.turn') or {}).get('value')
        if b!=last: tell(p.name,tag+': reads',after_s=round(time.time()-t,1),banner=b); p.shot(f'{tag}-{round(time.time()-t)}s'); last=b
        if s.get('alive') and s.get('me') and not g.get('catching_up'):
            place=s.get('placement') or {}; far=round(math.dist(s['me'],cell)); tell(p.name,tag+': IS BACK',after_s=round(time.time()-t,1),chosen=cell,placement=place,me=s['me'],cells_from_the_choice=far,reconnects=g.get('reconnects')); p.shot(tag+'-back')
            if place.get('fallback') is not False: p.problem(tag+': was dropped in somewhere, not where they chose')
            return
        p.send(op='wait',ms=80)
    p.problem(tag+': never comes back')
mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
for p,name,size in ((nina,'Nina',(667,375)),(theo,'Theo',None)): first_visit(p,name,'/#p='+code,size)
mara.until(lambda h,u:'3/8' in u.get('badge.party.status',{'value':''})['value'],60); mara.click('btn.party.play')
for p in ALL: p.until(lambda h,u:'lobby_room' in h['screen'],40)
def choose(k,v):
    r=mara.send(op='select',id=k,option=v); mara.send(op='wait',ms=1500); got=(mara.nodes().get(k) or {}).get('value')
    if got!=v: mara.problem(f'cannot choose {v}: {k} says {got}, {str(r)[:200]}')
choose('select.lobby.play_style','Live Trial'); mara.click('btn.lobby.toggle_rules'); choose('select.lobby.sudden_death','Off'); mara.click('btn.lobby.toggle_rules')
start(*ALL); began[0]=time.time(); tell('story','the trial begins'); time.sleep(5)
pick(theo,'an ordinary choice',False); time.sleep(4); pick(theo,'a broken choice',True); time.sleep(3); pick(mara,'the hosts broken choice',True)
f=Thread(target=fight,args=(mara,)); f.start()
time.sleep(max(0,began[0]+130-time.time()))
# Nina reloads on the phone, over two minutes in. Which words are there, and how long?
p=nina; before=re(p).get('me'); p.shot('before-the-reload'); t=time.time(); p.send(op='reload',timeout_ms=60000); last=None; words=[]
while time.time()-t<60:
    h,u,_=p.look(); b=(u.get('hud.banner.turn') or {}).get('value'); now=(h['screen'],b)
    if now!=last: words.append((round(time.time()-t,1),b or h['screen'])); 'atching' in (b or '') and len(words)<9 and p.shot(f'catching-up-{len(words)}'); last=now
    if 'match_hud' in h['screen'] and b and 'atching' not in b and 'ync' not in b: break
    p.send(op='wait',ms=60)
tell('nina','what Nina reads while catching up',match_s=since(),words=words); any('%' in w for _,w in words) or p.problem('no percentage while catching up'); p.shot('back-in-the-trial'); tell('nina','is back',before=before,after=re(p).get('me'))
stop[0]=True; f.join()
for p in (nina,theo): 'btn.hud.pause' in p.nodes() and (p.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'),p.send(op='wait',ms=1000))
mara.until(lambda h,u:'post_match' in h['modals'],60); mara.shot('the-end'); done(*ALL)
