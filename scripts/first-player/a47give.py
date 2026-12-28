"""Four friends. Nina on a phone gives up, then the host does, and two play on. Both reload at different moments, watch, and must hear how it ends."""
from a47 import *
LIVE=os.environ.get('LIVE47')=='1'; mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready(*ALL); mara.send(op='reload',timeout_ms=60000)
code=party(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(640,360)))); lobby(mara,ALL); LIVE and choose(mara,'select.lobby.play_style','Live Trial'); LIVE or choose(mara,'select.lobby.turn_timer','15s'); choose(mara,'select.lobby.sudden_death','Off'); start(*ALL); time.sleep(4)
def box(d): return tuple(map(int,d['bounds'].split(','))) if d and ',' in d['bounds'] else None
def gust(p):
    """Does the swift spell keep off the seventh, and does a finger near its edge still choose it?"""
    for w,h in ((640,360),(667,375)):
        for c in (0,44,59):
            p.send(op='viewport',w=w,h=h); p.send(op='cutouts',side=c,bottom=21 if c else 0); p.send(op='wait',ms=500); u=p.nodes(); S=[box(u.get(f'btn.hud.spell.{i}')) for i in range(7)]; g=box(u.get('btn.hud.utility')); bad=[]
            for i,s in enumerate(S):
                if s and g and min(s[0]+s[2],g[0]+g[2])-max(s[0],g[0])>0 and min(s[1]+s[3],g[1]+g[3])-max(s[1],g[1])>0: bad.append(f'over spell {i+1}')
                if s and (s[2]<44 or s[0]<c or s[0]+s[2]>w-c): bad.append(f'spell {i+1} {s}')
            tell(p.name,f'GUST {w}x{h} cut {c}',spells=S,gust=g,bad=bad); p.shot(f'gust-{w}-{c}'); bad and p.problem(f'GUST {w}x{h} {c}: {bad}')
            if S[6]:
                for x in (S[6][0]+4,S[6][0]+S[6][2]-4):
                    p.send(op='click',id='btn.hud.spell.0'); p.send(op='click_at',x=x,y=S[6][1]+S[6][3]//2); p.send(op='wait',ms=250); f=p.nodes().get('btn.hud.spell.6',{}).get('flags',''); 'selected' in f or tell(p.name,f'a finger at x={x} does not choose spell 7',flags=f)
    p.send(op='viewport',w=640,h=360); p.send(op='cutouts',side=0)
gust(ada)
def run(f,*a):
    try: return f(*a)
    except Exception as e: tell('story','PROBLEM broke off '+f.__name__+repr(e)[:300]); mara.problems.append('broke off '+f.__name__+repr(e)[:200]); traceback.print_exc()
def ninas():
    LIVE or nina.until(lambda h,u:h.get('whose_turn')!='Your Turn',40); got=give_up(nina,'gives-up'); goes_on(nina,'gives-up',got); reload_after(nina,'reload-at-the-summary',LIVE); keep_watching(nina,'after-the-first-reload',LIVE); reload_after(nina,'reload-while-watching',LIVE); keep_watching(nina,'after-the-second-reload',LIVE)
def hosts():
    LIVE or mara.my_turn(90); mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=400); mara.click('btn.forfeit.confirm'); time.sleep(.3); reload_after(mara,'host-reloads-at-once',LIVE); keep_watching(mara,'host-after-the-reload',LIVE)
run(ninas); run(hosts); bars={}
t=time.time()
while time.time()-t<(20 if LIVE else 50):   # the two who are left play on; what do the others read?
    for p in (nina,mara): bars.setdefault(p.name,{}).setdefault((p.nodes().get('hud.banner.turn') or {}).get('value'),round(time.time()-t))
    time.sleep(1)
tell('story','WHAT THE BARS SAID',**bars); [tell(p.name,'the match as this page has it',**state(p)) for p in ALL]
# Nina goes back to the summary? She stays; the host reloads once more, and then it ends.
run(reload_after,mara,'host-reloads-again',LIVE); ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400); ada.click('btn.forfeit.confirm'); ends={}
for p in ALL:   # Mara still has the summary open, Nina watches, Theo has won, Ada just gave up
    p.until(lambda h,u:'post_match' in h['modals'] and 'Last Artificer' in (u.get('readout.post.winner') or {'value':''})['value'],70) or p.problem('never hears how it ended'); ends[p.name]=summary_of(p,'the-real-end',5)
tell('story','THE END ON ALL PAGES',**{k:list(v) for k,v in ends.items()}); len({v[0] for v in ends.values()})==1 or theo.problem('the pages name different ends')
reload(nina,'reload-after-the-end',5000); h,u,_=nina.look(); tell('nina','a reload after the end',screen=h['screen'],modals=h['modals'],words=js(nina,WORDS)); nina.shot('reload-after-the-end'); done(*ALL)
