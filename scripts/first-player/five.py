"""Shared by volta.py, vial.py and zephyr.py: somebody new plays one of the ready-made books, turn after turn, and we note what was ready."""
from player import *
from threading import Thread
import re,traceback
def said(p): return ((p.game().get('cast_hint') or {}).get('text') or '')
def lobby(p,book,map_=None,friend=False,live=False):
    p.send(op='open',path='/'); p.send(op='wait',ms=1500); p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],25)
    # The second seat takes the book that the first one has equipped.
    if not p.send(op='select',id='select.lobby.spellbook.0',option=book+' · ready-made').get('ok'): p.problem('no book '+book)
    if map_ and not p.send(op='select',id='select.lobby.map',option=map_).get('ok'): p.problem('no map '+map_)
    if live and not p.send(op='select',id='select.lobby.play_style',option='Live Trial').get('ok'): p.problem('no live')
    if friend: p.click('btn.lobby.kick.1'); p.send(op='wait',ms=400); p.click('btn.lobby.add_bot')
    p.send(op='wait',ms=1200); u=p.nodes(); tell(p.name,'lobby card',book=u.get('select.lobby.spellbook.0',{}).get('value'),second=u.get('select.lobby.spellbook.1',{}).get('value'),card=u.get('readout.lobby.opening',{}).get('label')); p.shot(f'lobby-{book}-{"live" if live else "turns"}')
def go(p): p.click('btn.lobby.toggle_ready','btn.lobby.start_match'); p.until(lambda h,u:'match_hud' in h['screen'],40)
def mine(p,limit=90):
    """Waits for a turn that is played here. None when the match is over."""
    t=time.time()
    while time.time()-t<limit:
        h,u,_=p.look()
        if 'post_match' in h['modals']: return None
        if h['turn_phase']=='action':
            g=p.game()
            if g.get('active_seat') not in (g.get('bot_seats') or []): return g.get('active_seat'),u
        p.send(op='wait',ms=350)
def duel(p,name,book,attacks,way,friend,map_,want=9):
    """attacks: shortcut -> (name, turns it rests). way: 'new things' (left to right, each once) or 'big ones' (the dearest first)."""
    lobby(p,book,map_,friend); go(p); turns={}; tried={}; last={}; lifts={}
    for n in range(26):
        m=mine(p)
        if not m: tell(p.name,f'{name}: over',own_turns=turns); p.shot(f'{name}-over'); break
        seat,u=m; turns[seat]=t=turns.get(seat,0)+1
        dock={i:u[f'btn.hud.spell.{i}'] for i in range(7) if f'btn.hud.spell.{i}' in u}; ready=[i for i,d in dock.items() if d['value']=='ready']; can=[i for i in attacks if i in ready]
        chosen=[i for i,d in dock.items() if 'selected' in d['flags']]; hp=[(a.get('hp'),a.get('stain')) for a in p.people()]
        old=tried.setdefault(seat,[]); hint=said(p); tip=re.search(r'(\d+)° · (\d+)%',hint)
        order=sorted(can,key=lambda i:-attacks[i][1]) if way=='big ones' else can
        pick=next((i for i in order if i not in old),order[0] if order else None)
        if t==1 and tip and chosen and chosen[0] in can: pick=chosen[0]
        tell(p.name,f'{name}: turn {t} of seat {seat}',ready=[dock[i]['label'] for i in ready],attacks=[attacks[i][0] for i in can],in_hand=[dock[i]['label']+' '+dock[i]['value'] for i in chosen],hp=hp,hint=hint,takes=attacks[pick][0] if pick is not None else None)
        if pick is None:
            tell(p.name,f'{name}: NO ATTACK on turn {t}',waits={d['label']:d['value'] for d in dock.values()}); p.shot(f'{name}-t{t}-no-attack')
            p.click('btn.hud.touch.pass') if p.touch else p.send(op='key',key='Enter'); p.send(op='wait',ms=1500); continue
        if chosen and chosen[0] not in ready and last.get(seat): p.shot(f'{name}-t{t}-spell-in-hand-rests')
        old.append(pick); last[seat]=pick; before=[a.get('hp') for a in p.people() if not a.get('you')]
        p.cast(pick,f'{name}-t{t}-s{seat}-{attacks[pick][0].replace(" ","")}',deg=int(tip[1]) if tip and t==1 else None,power=1. if t==1 else .85,ms=3500,every=350); p.learn(before)
        if max(turns.values())>=want and (not friend or min(turns.values())>=want-1): tell(p.name,f'{name}: enough',own_turns=turns); p.shot(f'{name}-enough'); break
    return turns
def book_story(book,attacks,map_):
    mara,nina=Player('host'),Player('nina',touch=True)
    def person(p,name,size,way,other):
        try:
            first_visit(p,name,'/',size); total=0
            for k in range(3):
                got=duel(p,f'bot{k+1}',book,attacks,way,False,None); total+=max(got.values(),default=0)
                if total>=8: break
            duel(p,'friend',book,attacks,other,True,map_)
        except Exception as e: p.problem('broke off: '+repr(e)); traceback.print_exc()
    t=[Thread(target=person,args=a) for a in ((mara,'Mara',None,'new things','big ones'),(nina,'Nina',(800,360),'big ones','new things'))]
    [x.start() for x in t]; [x.join() for x in t]; done(mara,nina)
