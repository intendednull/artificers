"""MAP=NAME hint.py DIR: pictures and checks of the casting hint and the party button, for the seats host (1280x720) and nina (a phone
that has not opened the page yet) of scripts/qa-seat.mjs in DIR."""
import sys,os,time,json
sys.path.insert(0,os.path.dirname(os.path.abspath(__file__))); from seatlib import Seat
D=sys.argv[1]; M,N=S=[Seat(D+'/'+n,n) for n in('host','nina')]; bad=[]
def look(s): s.send(op='look'); return s.ui()
def ck(ok,m): M.note(('ok  ' if ok else 'BAD ')+m); ok or bad.append(m)
def click(s,*ids):
    for i in ids: s.send(op='wait',until={'visible':i},timeout_ms=20000); s.send(op='click',id=i)
def until(s,f,limit=40):
    t=time.time()
    while time.time()-t<limit:
        h,u,_=look(s)
        if f(h,u): return max(1,round(time.time()-t))
        s.send(op='wait',ms=400)
def hint(s):
    s.send(op='game'); g=json.load(open(s.d+'/game.json')); return (g or {}).get('cast_hint')
def myturn(s): return until(s,lambda h,u:h['turn_phase']=='action' and h['whose_turn']=='Your Turn',60)
inroom=lambda n:lambda h,u:'lobby_room' in h['screen'] and u.get('list.lobby.players',{}).get('value','').startswith(f'{n}/')
look(M); click(M,'station.hub.simulator','btn.party.open'); M.send(op='type',id='input.party.name',text='Mara'); click(M,'btn.party.create'); until(M,lambda h,u:'readout.party.code' in u)
party=look(M)[1]['readout.party.code']['value']
N.send(op='open',path='/#p='+party); N.send(op='viewport',w=800,h=360); N.send(op='type',id='input.welcome.name',text='Nina'); click(N,'btn.welcome.enter')
ck(until(M,lambda h,u:'btn.party.play' in u,20) is not None,'Play together appears when a friend is there'); M.shot('panel-host')
click(M,'btn.party.play'); ck(until(M,lambda h,u:'lobby_room' in h['screen'],20) is not None,'one click opens the room')
click(N,'btn.party.follow_cancel','station.hub.simulator','btn.party.open'); u=look(N)[1]; N.shot('panel-phone'); ck(u.get('btn.party.play',{}).get('label')=='Join room','Join room after Sit Out'); click(N,'btn.party.play'); ck(until(N,inroom(2),20) is not None,'back in with one tap')
def start():
    for s in S: click(s,'btn.lobby.toggle_ready')
    until(M,lambda h,u:'disabled' not in u['btn.lobby.start_match']['flags']); click(M,'btn.lobby.start_match'); [until(s,lambda h,u:'match_hud' in h['screen']) for s in S]
import shutil
MAP=os.environ.get('MAP')
if MAP: M.send(op='select',id='select.lobby.map',option=MAP); time.sleep(3)
start(); done=set()
def me(g): return next((a for a in g.get('artificers',[]) if a.get('seat') in (g.get('your_seats') or [])),None)
for _ in range(60):
    if len(done)==2: break
    s=next((s for s in S if s.name not in done and look(s)[0]['whose_turn']=='Your Turn' and look(s)[0]['turn_phase']=='action'),None)
    if s is None: time.sleep(.5); continue
    h=hint(s); s.shot('hint'); ck(h is not None,f'{s.name}: {h}')
    # The frame of the player list with two players, on desktop.
    behind=lambda h:s is M and h and h['box'][0]<272 and h['box'][0]+h['box'][2]>18 and h['box'][1]<128 and h['box'][1]+h['box'][3]>6
    ck(not behind(h),f'{s.name}: not behind the player list')
    if s is N: a,b=[400,150],[330,190]
    else: a,b=[760,330],[790,260]
    s.send(op='drag',**{'from':a,'to':b,'steps':6,'step_ms':50,'hold_end_ms':500,'shot':True}); shutil.copy(s.d+'/held.png',s.d+'/pics/held.png'); g=json.load(open(s.d+'/held.json')); ck((g.get('cast_hint') or {}).get('text')=='Let go to cast',f"{s.name} pulling: {g.get('cast_hint')}")
    ck(not behind(g.get('cast_hint')),f'{s.name} pulling: not behind the player list')
    s.send(op='wait',ms=700); h=hint(s); ck(h is None,f'{s.name}: gone with the cast'); done.add(s.name)
ck(len(done)==2,f'cast: {done}')
print('RESULT',bad or 'all good'); sys.exit(1 if bad else 0)
