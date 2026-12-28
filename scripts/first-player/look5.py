"""One short look at the version to ship: the tip in the match belongs to one spell of one seat; Add offers the material at once; the digits on a phone."""
from player import *
from threading import Thread
theo,ada=Player('host'),Player('nina',touch=True)
def said(p): return ((p.game().get('cast_hint') or {}).get('text') or '')
def expect(p,what,want,limit=8):
    t=time.time(); s=said(p)
    while (('Ember Dart' in s)!=want) and time.time()-t<limit: p.send(op='wait',ms=400); s=said(p)
    tell(p.name,what,line=s); p.shot(what.replace(' ','-'))
    if ('Ember Dart' in s)!=want: p.problem(f'{what}: {s!r}')
def play(p,name,size):
    first_visit(p,name,'/',size)
    p.click('station.hub.crafting','btn.craft.add_book'); p.send(op='wait',ms=700); p.click('card.craft.rune.element','btn.craft.add_rune'); p.send(op='wait',ms=700); h=p.look()[0]; tell(p.name,'added element',open_select=h.get('open_select')); p.shot('add-with-choice')
    if h.get('open_select')!='select.craft.mat_param': p.problem('Add opened no choice')
    if size:
        p.send(op='key',key='Escape')
        for card in ('liquid','gas'): p.click('card.craft.rune.'+card,'btn.craft.add_rune'); p.send(op='wait',ms=600); p.look()[0].get('open_select') in (None,'none') or p.send(op='key',key='Escape')
        p.send(op='wait',ms=500); p.shot('digits-prices'); p.send(op='viewport',w=667,h=375); p.send(op='wait',ms=700); p.shot('digits-prices-667'); p.send(op='viewport',w=size[0],h=size[1]); p.send(op='wait',ms=500)
    if size is None:
        p.send(op='key',key='Escape'); p.click('card.craft.rune.ball'); p.send(op='wait',ms=500); before=len([i for i in p.nodes() if i.startswith('slot.craft.rune.')])
        p.send(op='key',key='Tab'); p.send(op='wait',ms=500); u=p.nodes(); offered='btn.craft.add_rune' in u; tell(p.name,'after Tab',add_offered=offered); p.shot('after-tab')
        if offered: p.problem('Add still offered after Tab')
    p.send(op='open',path='/'); p.send(op='wait',ms=1500)
    p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],20); p.send(op='select',id='select.lobby.spellbook.0',option='Ignis · ready-made')
    p.click('btn.lobby.toggle_ready','btn.lobby.start_match'); p.my_turn(60); expect(p,'first spell',True)
    p.click('btn.hud.spell.1'); expect(p,'another spell',False); p.click('btn.hud.spell.0'); expect(p,'first spell again',True)
    if size:
        p.shot('digits-120'); p.cast(4,'digits',deg=-88,power=.5,ms=6000,every=400); p.shot('digits-hurt'); p.my_turn(60); p.shot('digits-next-turn')
    p.send(op='open',path='/'); p.send(op='wait',ms=1500)
    # Two people on one device. The second has another book.
    p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],20); p.send(op='select',id='select.lobby.spellbook.0',option='Ignis · ready-made')
    p.click('btn.lobby.kick.1','btn.lobby.add_bot'); p.send(op='wait',ms=700); p.send(op='select',id='select.lobby.spellbook.1',option='Volta · ready-made'); p.shot('two-here')
    p.click('btn.lobby.toggle_ready','btn.lobby.start_match'); seen=set(); t=time.time()
    while len(seen)<2 and time.time()-t<150:
        h,u,_=p.look(); g=p.game(); seat=g.get('active_seat')
        if h['turn_phase']!='action' or seat in seen: p.send(op='wait',ms=400); continue
        seen.add(seat); expect(p,f'seat {seat}',seat==0)
    if len(seen)<2: p.problem(f'only seats {seen}')
t=[Thread(target=play,args=a) for a in ((theo,'Theo',None),(ada,'Ada',(800,360)))]
for x in t: x.start()
for x in t: x.join()
done(theo,ada)
