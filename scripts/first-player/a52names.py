"""Lists that move up under the finger: the party (Promote, Kick) and the lobby (Kick). And the other way round: which buttons feel dead while people simply use the lobby, the party window and the Anvil?"""
from a52 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); WHO={'Mara':mara,'Nina':nina,'Theo':theo,'Ada':ada}; ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); code=party(mara,((nina,'Nina',(568,320)),(theo,'Theo',None),(ada,'Ada',(800,360))))
def window(p):
    if 'btn.party.leave' not in p.nodes(): lab(p); p.click('station.hub.simulator'); p.send(op='wait',ms=500); p.click('btn.party.open'); p.send(op='wait',ms=700)
def rows(p,what='kick'): u=p.nodes(); return {int(k.split('.')[-1]):d['label'].split(' ',1)[1] for k,d in u.items() if k.startswith(f'btn.party.{what}.')}
def members(p): return js(p,"window.__artificers_ui.snapshot().nodes['list.party.members']?.value")
def leaves(name,after=2.5): q=WHO[name]; time.sleep(after); q.click('btn.party.leave')
def returns(name):
    q=WHO[name]; q.send(op='open',path='/#p='+js(mara,"window.__artificers_ui.snapshot().nodes['readout.party.code']?.value")); q.send(op='wait',ms=1000); 'btn.welcome.enter' in q.nodes() and q.click('btn.welcome.enter'); mara.until(lambda h,u:name in (members(mara) or ''),40) or mara.problem(name+' is not back')
def moves_up(boss,what,tag,**k):
    window(boss); r=rows(boss,what); i=sorted(r)[0]; gone,next_=r[i],r[sorted(r)[1]]; window(WHO[gone]); before=members(boss); both((do,leaves,gone),(do,lambda:press(boss,f'btn.party.{what}.{i}',tag,**k))); time.sleep(1.5); after=members(boss); now=rows(boss,what); tell(boss.name,'THE LIST '+tag,pressed=f'{what} {gone}',moved_up=next_,before=before,after=after,rows=now); boss.shot(tag)
    now.get(i)==next_ or boss.problem(f'{tag}: {next_} is not in that row any more: {now}'); dead(boss,tag); return gone,next_
def desk():
    window(mara); g,_=moves_up(mara,'kick','desk-kick-held',held=True,after=150); returns(g); window(mara); g,_=moves_up(mara,'promote','desk-promote-tapped',taps=[0,150,300,430],look=700); returns(g)
def phone():
    window(mara); r=rows(mara,'promote'); i=next(k for k,v in r.items() if v=='Nina'); mara.click(f'btn.party.promote.{i}'); time.sleep(1.5); window(nina); nina.shot('nina-leads'); g,n=moves_up(nina,'kick','phone-kick-tapped',taps=[0,150,300,430],look=700)
    r=rows(nina); i=next(k for k,v in r.items() if v==n); nina.click(f'btn.party.kick.{i}'); time.sleep(2); tell('nina','KICKED AFTER THE PAUSE',who=n,left=members(nina)); n in (members(nina) or '') and nina.problem('Kick does nothing after the pause'); nina.shot('kicked'); dead(WHO[n],'kicked')
def room():
    """The same list in a lobby: the player in the second row leaves while the host is about to press Kick beside them."""
    global code
    for p in ALL: window(p) if False else lab(p)
    mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=600); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); c=mara.nodes()['badge.lobby.room_code']['value']
    for p in (nina,theo,ada): p.send(op='open',path='/#r='+c) if False else None; lab(p); join_window(p,c); p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('cannot join')
    time.sleep(1); S=lambda:{k:d['label'] for k,d in mara.nodes().items() if 'btn.lobby.team.' in k}; before=S(); mara.shot('room-four'); tell('host','IN THE ROOM',seats=before)
    def go(): time.sleep(2.5); nina.click('btn.lobby.leave')
    i=next(k for k,v in before.items() if v.startswith('Nina')).split('.')[-1]; both((go,),(do,lambda:press(mara,f'btn.lobby.kick.{i}','lobby-kick-held',watch=f'btn.lobby.team.{i}',held=True,after=150))); time.sleep(1.5); a=S(); tell('host','THE ROOM AFTER A HELD KICK',pressed='Kick beside Nina, who left',before=before,after=a); mara.shot('room-after-held'); [p.shot('room-after-held') for p in (theo,ada)]; len(a)==3 or mara.problem(f'lobby: Nina left, and somebody else is gone too: {a}')
def use():
    """Simply uses the lobby, with quick hands. Every press should do something."""
    dead(mara,'before'); [dead(p,'before') for p in (theo,ada)]; kicks=lambda:[k for k in mara.nodes() if 'btn.lobby.kick.' in k]
    n=len(kicks()); [mara.send(op='click',id='btn.lobby.add_bot',force=True) for _ in range(3)]; time.sleep(1.5); m=len(kicks()); tell('host','THREE QUICK PRESSES ON ADD',before=n,after=m); m-n==min(3,6-1-n) or mara.problem(f'three quick presses on Add gave {m-n}'); mara.shot('bots')
    for _ in range(2): k=kicks()[-1]; mara.send(op='click',id=k,force=True)
    time.sleep(1.5); tell('host','TWO QUICK KICKS',before=m,after=len(kicks())); m-len(kicks())==2 or mara.problem(f'two quick presses on Kick removed {m-len(kicks())}')
    R='btn.lobby.toggle_ready'
    for p in (theo,ada,mara):
        say=lambda:(p.nodes().get(R) or {}).get('value'); a=say(); got=[]
        for _ in range(4): t=time.time(); x=p.send(op='click',id=R); w=say(); got.append((x.get('ok'),w,round(time.time()-t,2)))
        time.sleep(1.2); tell(p.name,'READY FOUR TIMES',first=a,got=got,last=say()); say()==a or p.problem(f'Ready pressed four times: {a} became {say()}')
    for m in ('Gallows Bridges','The Powder Mill'): choose(mara,'select.lobby.map',m)
    choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.play_style','Usurp'); choose(mara,'select.lobby.play_style','Turn-Based'); [mara.click('btn.lobby.toggle_rules') for _ in range(4)]; [mara.click('btn.lobby.copy_link') for _ in range(3)]
    for p in (theo,ada): p.click('btn.lobby.open_craft'); p.send(op='wait',ms=1200); p.shot('craft-from-the-lobby'); b=[k for k in p.nodes() if k.startswith(('btn.craft.cancel','btn.craft.save_back'))]; p.click(b[-1]); p.until(lambda h,u:'lobby_room' in h['screen'],20) or p.problem('not back in the lobby')
    [dead(p,'in the lobby') for p in (mara,theo,ada)]; start(mara,theo,ada); time.sleep(4); [dead(p,'the match begins') for p in (mara,theo,ada)]; [p.cast(1,'one',ms=1500,every=500) for p in (mara,theo,ada) if p.look()[0]['whose_turn']=='Your Turn']; time.sleep(25); [dead(p,'the match') for p in (mara,theo,ada)]
do(desk); do(phone); do(room); do(use); done(*ALL)
