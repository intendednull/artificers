"""Three people gave up and have the summary open when the match ends. A finger lies on Keep watching, or taps while it changes. Then a friend's New Room makes theirs Join Room. Where does the footer stand on a desk?"""
from a52 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); OUT3=(nina,ada,theo); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(800,360)),(theo,'Theo',None),(ada,'Ada',(568,320)))); B='btn.post.rematch'
def begin():
    for _ in range(4):   # a friend's page follows the party into a room that is still open
        both(*[(do,lab,p) for p in ALL]); time.sleep(4)
        if all('title' in p.look()[0]['screen'] and p.look()[0]['modals'] in ('none','') for p in ALL): break
    lobby(mara,ALL); choose(mara,'select.lobby.map','The Powder Mill'); choose(mara,'select.lobby.turn_timer','Unlimited'); choose(mara,'select.lobby.sudden_death','Off'); mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=900); start(*ALL); time.sleep(2)
    if 'match_hud' not in mara.look()[0]['screen']: raise RuntimeError('no match')
def three_give_up():
    for p in OUT3: goes_on(p,p.name+'-gave-up',give_up(p,p.name+'-gave-up'))
    [dead(p,'before the end') for p in ALL]; [foot(p,'so far') for p in OUT3[2:]]
def ends(after=2.5): time.sleep(after); mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=400); mara.click('btn.forfeit.confirm')
def still(tag,people=OUT3):
    time.sleep(1); 
    for p in people:
        h,u,_=p.look(); tell(p.name,'IS NOW '+tag,screen=h['screen'],modals=h['modals'],button=(u.get(B) or {}).get('label'),flags=(u.get(B) or {}).get('flags'))
        if 'match_hud' not in h['screen']: p.problem(f'{tag}: a new room by mistake? {h["screen"]}')
def friend(tag):
    """Nina opens the next room. The others' buttons turn while they are pressed."""
    both((press,ada,B,tag+'-join-tapped',),(press,theo,B,tag+'-join-held')) if False else None
    def nina_goes(): time.sleep(2.5); nina.click(B)
    both((nina_goes,),(do,lambda:press(ada,B,tag+'-join-tapped',taps=[0],look=1500)),(do,lambda:press(theo,B,tag+'-join-held',held=True,after=200))); nina.until(lambda h,u:'lobby_room' in h['screen'],25) or nina.problem('New Room opens none'); still(tag+' after the early taps',(ada,theo)); [dead(p,tag+' join') for p in (ada,theo)]
    for p in (ada,theo): p.click(B); p.until(lambda h,u:'lobby_room' in h['screen'],25) or p.problem('Join Room does nothing after the pause'); p.shot(tag+'-joined')
    c={p.name:(p.nodes().get('badge.lobby.room_code') or {}).get('value') for p in (nina,ada,theo)}; tell('story','THE SAME ROOM?',codes=c); len(set(c.values()))==1 or mara.problem('not the same room '+str(c))
def held():
    begin(); three_give_up(); both((ends,),*[(do,lambda p=p:press(p,B,'held',held=True,after=150)) for p in OUT3]); still('held'); foot(theo,'1280x720'); [dead(p,'held') for p in OUT3]; [p.shot('end-held') for p in OUT3]; friend('first')
def tapped():
    theo.send(op='viewport',w=1024,h=600); begin(); three_give_up(); both((ends,),*[(do,lambda p=p,t=t:press(p,B,'tapped',taps=t,look=1500)) for p,t in zip(OUT3,([0,150],[50],[0,150]))]); still('tapped'); foot(theo,'1024x600'); [dead(p,'tapped') for p in OUT3]; theo.click(B); theo.until(lambda h,u:'lobby_room' in h['screen'],25) or theo.problem('New Room does nothing after the pause'); theo.shot('new-room-after-the-pause')
def crossing():
    """They press Keep watching at the moment it ends: a bit before, at once, a bit after. And again, as somebody who is not sure it worked."""
    theo.send(op='viewport',w=1600,h=900); begin(); three_give_up(); mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=500)
    def twice(p,s):
        b=js(p,f"(() => {{ const b = window.__artificers_ui.snapshot().nodes['{B}'].bounds; return [b.x + b.w / 2, b.y + b.h / 2]; }})()"); time.sleep(s); p.send(op='click_at',x=round(b[0]),y=round(b[1])); p.send(op='click_at',x=round(b[0]),y=round(b[1]))
    both((mara.click,'btn.forfeit.confirm'),(do,twice,nina,0),(do,twice,ada,.25),(do,twice,theo,.1)); time.sleep(2)
    for p in OUT3: h,u,_=p.look(); tell(p.name,'PRESSED TWICE AT THE END',screen=h['screen'],modals=h['modals'],record=[(e['ms'],e['label']) for e in []],dead=js(p,'window.__dead.slice(-4)')); p.shot('crossing'); 'match_hud' in h['screen'] or p.problem('crossing: pressed Keep watching twice as the match ended, and is in '+h['screen'])
    foot(theo,'1600x900')
do(tapped); do(crossing); done(*ALL)
