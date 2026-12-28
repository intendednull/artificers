"""The explanation of the cast log on a phone: does a tap, a swipe or a hold bring it, and how long does it stay?"""
from second import *
nina,ada=Player('nina',touch=True),Player('ada',touch=True)
def tip(p):
    p.send(op='eval',js='window.__artificers_ui.view().tooltip ?? null')
    try: return json.load(open(p.d+'/eval.json'))
    except (OSError,ValueError): return None
def watch(p,what,box,hold,limit=9):
    """A finger rests in the middle of `box` for `hold` ms. When does an explanation come and go?"""
    x,y=box; t=time.time(); p.send(op='drag',**{'from':[x,y],'to':[x,y+1],'steps':2,'step_ms':10,'hold_end_ms':hold}); up=round(time.time()-t,1); first=last=None; text=None; shot=False
    while time.time()-t<limit:
        s=tip(p)
        if s:
            text=s; last=round(time.time()-t,1); first=first or last
            if not shot: p.shot(what); shot=True
        elif first: break
    if not shot: p.shot(what)
    tell(p.name,what,finger_up_s=up,seen_from_s=first,seen_until_s=last,explanation=text)
def go(size):
    def run(p):
        W,H=size; first_visit(p,p.name.title(),'/',size); p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'match_hud' in h['screen'] or 'btn.lobby.start_match' in u,40)
        if 'match_hud' not in p.look()[0]['screen']: start(p)
        for k in range(3):
            if p.my_turn(60): p.cast((5,4,6)[k],f'cast-{k}',power=.7,ms=4000,every=1000)
        p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=700); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm')
        if not p.until(lambda h,u:'post_match' in h['modals'],40): p.problem('no summary'); return
        p.send(op='wait',ms=1500); u=p.nodes(); tell(p.name,'the summary',nodes={k:(d['label']+' | '+d['value']+' | '+d['bounds'])[:500] for k,d in u.items() if 'post' in k and not k.startswith('btn')}); p.shot('summary')
        p.send(op='drag',**{'from':[W*.5,H*.62],'to':[W*.5,H*.25],'steps':8,'step_ms':30,'hold_end_ms':250}); p.send(op='wait',ms=900); p.shot('summary-swiped'); b=p.nodes().get('panel.post.cast_log',{}).get('bounds','none'); tell(p.name,'after the swipe',log=b,tip=tip(p))
        x,y=(lambda v:(v[0]+v[2]/2,v[1]+v[3]/2))([int(q) for q in b.split(',')]) if ',' in b else (W*.5,H*.7)
        watch(p,'a tap on the log',(x,y),60,3); watch(p,'a hold on the log',(x,y),900,12); p.send(op='wait',ms=500); watch(p,'a long hold on the log',(x,y),6000,14)
        watch(p,'a hold on the scores',(W*.4,H*.32),900,10)
    return run
people((go((667,375)),nina),(go((640,360)),ada))
