"""The server changes while people sit in a lobby, play and watch: what does each page say, and is the seat still there after the reload?"""
from a47 import *
LIVE=os.environ.get('LIVE47')=='1'; mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready(*ALL); mara.send(op='reload',timeout_ms=60000)
def step(f,*a):
    try: return f(*a)
    except Exception as e: tell('story','PROBLEM broke off '+str(a[1:])+': '+repr(e)[:300]); mara.problems.append('broke off '+repr(e)[:200]); traceback.print_exc()
def seat(p): g=p.game(); return dict(me=mine(p,g),tick=g.get('tick'),turn=g.get('turn'),driver=g.get('driver'),lives=g.get('lives'))
def cut(p,tag,screen,room='room',text=AGE):
    """The connection breaks, and the server that answers is a newer one."""
    before=seat(p); js(p,f"window.__old='room'"); n=js(p,"window.__cut('room')"); tell(p.name,tag+': cut',connections=n,before=before); expect(p,tag,text,45); p.send(op='wait',ms=6500); p.shot(tag+'-later'); tell(p.name,tag+': seven seconds later',words=js(p,WORDS)); back_to(p,tag,screen,before)
def back_to(p,tag,screen,before):
    new(p); reload(p,tag+'-reload',4000); on(p,screen,40,tag+'-the-seat-again'); p.send(op='wait',ms=1500); after=seat(p); tell(p.name,tag+': THE SAME SEAT',before=before,after=after,players=[k+' '+d['label'] for k,d in p.nodes().items() if 'lobby.team' in k])
    if screen=='match_hud' and p is not ada and not after['me']: p.problem(tag+': back without a body')
def late(p,tag,screen):
    """The page was closed or reloaded and is an old copy: it comes back to its seat and is refused."""
    before=seat(p); old(p,'room'); reload(p,tag+'-film',9000); w=js(p,WORDS); tell(p.name,tag+': nine seconds after',words=w,hellos=js(p,'window.__hellos')); reload(p); expect(p,tag,AGE,25); back_to(p,tag,screen,before)
code=party(mara,((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375)))); ada.click('station.hub.crafting'); lobby(mara,(mara,nina,theo)); LIVE and choose(mara,'select.lobby.play_style','Live Trial'); LIVE or choose(mara,'select.lobby.turn_timer','15s'); choose(mara,'select.lobby.sudden_death','Off')
step(cut,nina,'in-the-lobby','lobby_room'); step(late,theo,'comes-back-to-the-lobby','lobby_room'); mara.shot('lobby-afterwards'); start(mara,nina,theo); time.sleep(3)
def watcher():
    js(ada,"window.__old='room'"); 'btn.craft.cancel' in ada.nodes() and ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,40) or ada.problem('is not offered to watch'); ada.click('btn.party.watch'); expect(ada,'wants-to-watch','Reload to watch this match'); new(ada); reload(ada); ada.until(lambda h,u:'btn.party.watch' in u,40) or ada.problem('is not offered to watch after the reload'); ada.shot('watch-offered-again'); ada.click('btn.party.watch'); on(ada,'match_hud',40,'watches-after-the-reload')
    js(ada,"window.__old='room'"); tell('ada','watching: cut',n=js(ada,"window.__cut('room')")); expect(ada,'was-watching','Reload to watch this match',45); new(ada); reload(ada); ada.until(lambda h,u:'btn.party.watch' in u,40) and ada.click('btn.party.watch'); on(ada,'match_hud',40,'watches-again')
T=[Thread(target=step,args=a) for a in ((cut,nina,'in-the-match','match_hud'),(watcher,))]; [x.start() for x in T]; [x.join() for x in T]; step(late,theo,'comes-back-to-the-match','match_hud')
for p in (nina,theo): tell(p.name,'can still play',seat=seat(p),spells=len([k for k in p.nodes() if 'btn.hud.spell' in k])); p.shot('can-still-play')
[give_up(p,'gives-up') for p in (nina,theo)]; mara.until(lambda h,u:'post_match' in h['modals'],90) or mara.problem('the match does not end'); summary_of(mara,'the-end',5); done(*ALL)
