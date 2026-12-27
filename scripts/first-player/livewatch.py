"""Two friends play a Live Trial. After 30 seconds a third opens the link and presses Watch: one on a desktop, one on a phone. First as
somebody whose page asks for a name, then (another trial) as a friend whom the page knows."""
from player import *
from threading import Thread
import traceback
mara,nina=Player('host'),Player('nina',touch=True); theo,ada=Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
WORDS=('watch','follow','leave','banner','party.play','party.status','party.members','timer.turn','post.winner','rematch','toast','lives')
def view(u): return {k:(v['label']+' | '+v['value'])[:110] for k,v in u.items() if any(w in k for w in WORDS)}
def sees(p,what): h,u,_=p.look(); tell(p.name,what,screen=h['screen'],modals=h['modals'],nodes=view(u)); p.shot(what.replace(' ','-')); return h,u
began=[0.]; over=[None]; stop=[False]
clock=[]   # when Mara's page was at which tick
def behind(tick):
    t=next((a for a,b in clock if b>=(tick or 1e9)),None); return round(time.time()-t,1) if t else None
def since(): return round(time.time()-began[0],1)
def fight(p,slots):
    """Casts now and then, so that there is something to see."""
    n=0
    while not stop[0]:
        try:
            h,u,_=p.look()
            if 'post_match' in h['modals']:
                if over[0] is None: over[0]=time.time(); tell(p.name,'the players see the end',match_s=since())
                return
            if p is mara: clock.append((time.time(),p.game().get('tick') or 0))
            s=slots[n%len(slots)]; n+=1
            if u.get(f'btn.hud.spell.{s}',{}).get('value')=='ready':
                at=p.aim(.2)
                if at:
                    a,b,angle,far=at; W,H=p.game()['view']['size']; p.send(op='click',id=f'btn.hud.spell.{s}')
                    if p.touch: x,y=W*.5,H*.42; p.send(op='drag',**{'from':[x,y],'to':[x-math.cos(angle)*90,y-math.sin(angle)*90],'steps':4,'step_ms':30})
                    else: p.send(op='click_at',x=round(min(max(a[0]+math.cos(angle)*230,60),W-60)),y=round(min(max(a[1]+math.sin(angle)*230,90),H-120)),hold_ms=50)
            p.send(op='wait',ms=2500)
        except Exception as e: tell(p.name,'fight: '+repr(e)); time.sleep(2)
def arrive(p,name,code,size,after,tag):
    try:
        time.sleep(max(0,began[0]+after-time.time())); tell(name,f'{tag}: opens the link',match_s=since()); p.send(op='open',path='/#p='+code)
        if size: p.send(op='viewport',w=size[0],h=size[1])
        hello(p,name); tell(name,f'{tag}: is in the Lab',match_s=since()); h,u=sees(p,f'{tag} arrives')
        t=time.time(); found=None; line=u.get('panel.party.follow',{}).get('value')
        while time.time()-t<25 and not found:
            h,u,_=p.look(); found='btn.party.watch' in u
            if not found: p.send(op='wait',ms=400)
        if not found: tell(name,f'{tag}: NO WATCH BUTTON',match_s=since(),nodes=view(u)); p.shot(f'{tag}-no-watch'); return
        p.click('btn.party.watch'); tell(name,f'{tag}: pressed Watch',match_s=since()); pressed=time.time(); last=None; caught=None
        while time.time()-pressed<200:
            h,u,_=p.look(); line=(u.get('hud.banner.turn',{}).get('value'),h['screen'],h['modals']); clock=u.get('hud.timer.turn',{}).get('value')
            key=(str(line[0]).split('·')[0],line[1],line[2])
            if key!=last: tell(name,f'{tag}: sees',match_s=since(),heading=line[0],screen=line[1],modals=line[2],clock=clock,toasts=[v['label'] for k,v in u.items() if 'toast' in k]); p.shot(f'{tag}-{str(line[0])[:14].replace(" ","-")}'); last=key
            if caught is None and line[0] and 'behind' in str(line[0]):
                caught=time.time(); tell(name,f'{tag}: has caught up',after_press=round(caught-pressed,1)); mine=p.game().get('tick'); tell(name,f'{tag}: ticks',watcher=mine,behind_s=behind(mine)); p.film(f'{tag}-watching',4000,300)
                if p.touch: p.send(op='drag',**{'from':[430,180],'to':[330,220],'steps':6,'step_ms':50})
                else: p.send(op='key',key='KeyD',hold_ms=500)
                p.shot(f'{tag}-after-touching')
            if 'post_match' in h['modals']: tell(name,f'{tag}: sees the result',match_s=since(),after_players=round(time.time()-over[0],1) if over[0] else 'BEFORE THE PLAYERS'); sees(p,f'{tag} result'); return
            if 'title' in h['screen'] and time.time()-pressed>8: tell(name,f'{tag}: is back in the Lab',match_s=since(),nodes=view(u)); p.shot(f'{tag}-back'); return
            p.send(op='wait',ms=300)
        tell(name,f'{tag}: 200 s without a result')
    except Exception as e: p.problem('broke off: '+repr(e)); traceback.print_exc()
def trial(tag,code,after,later=None):
    for p in (mara,nina): p.click('btn.lobby.toggle_ready')
    mara.until(lambda h,u:'disabled' not in u.get('btn.lobby.start_match',{'flags':'disabled'})['flags'],60); mara.click('btn.lobby.start_match')
    mara.until(lambda h,u:'match_hud' in h['screen']); began[0]=time.time(); over[0]=None; stop[0]=False; clock.clear()
    f=[Thread(target=fight,args=a) for a in ((mara,[0,2,4,5]),(nina,[0,4,2,6]))]; w=[Thread(target=arrive,args=(*a,(later or after) if a[0] is ada else after,tag)) for a in ((theo,'Theo',code,None),(ada,'Ada',code,(844,390)))]
    for t in f+w: t.start()
    while since()<135 and over[0] is None: time.sleep(1)
    if over[0] is None: stop[0]=True; [t.join() for t in f]; nina.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'); mara.until(lambda h,u:'post_match' in h['modals'],20); over[0]=time.time(); tell('mara','the players see the end',match_s=since(),by='giving up')
    [t.join() for t in w]; stop[0]=True; [t.join() for t in f]; sees(mara,f'{tag} players summary')
mara.look(); mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create')
code=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']; first_visit(nina,'Nina','/#p='+code,(800,360))
mara.until(lambda h,u:'btn.party.play' in u); mara.click('btn.party.play'); nina.until(lambda h,u:'lobby_room' in h['screen'],40); mara.send(op='select',id='select.lobby.play_style',option='Live Trial')
trial('new',code,30)
# The next room takes everybody along. The two friends close their page before it starts.
for p in (theo,ada): p.send(op='away')
mara.click('btn.post.rematch'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); nina.look(); 'btn.post.rematch' in nina.nodes() and nina.click('btn.post.rematch'); nina.until(lambda h,u:'lobby_room' in h['screen'],30); sees(mara,'second room')
trial('known',code,30,70); done(*ALL)
