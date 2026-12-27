"""A new player on a phone, a friend who plays the lightning book, and two bots that hit: clouds on somebody, waiting while
a cloud hangs, walking through it."""
from player import *
mara,nina=Player('host'),Player('nina',touch=True)
def setup(h):
    book(h,'Volta')
    for _ in range(2): h.click('btn.lobby.add_bot'); h.send(op='wait',ms=500)
def book(p,name):
    # The entry's text differs between the versions ("Preset: Volta", "Volta").
    for option in (name,'Preset: '+name):
        if p.send(op='select',id='select.lobby.spellbook.0',option=option).get('ok'): return
    p.problem('no book '+name)
together(mara,nina,'Mara','Nina',(800,360),setup=setup); mara.shot('lobby'); nina.shot('lobby'); start(mara,nina)
# Volta: 4 Shock Flask (a lightning cloud), 2 Arc (a bolt, also into the cloud), 6 Thunderhead. Ignis: 4 Burning Veil, 2 Firebomb.
plan={mara.name:[4,2,2,6,5,4,2],nina.name:[0,4,2,5,4,2,6]}
for n in range(16):
    p=next((q for q in (mara,nina) if (lambda h:h['turn_phase']=='action' and h['whose_turn']=='Your Turn')(q.look()[0])),None)
    if p is None:
        if any('post_match' in q.look()[0]['modals'] for q in (mara,nina)): break
        # A bot plays. What does it look like to be hit?
        nina.film(f'others-{n}',5000,250); continue
    # Does the world look broken while it stands still? Three seconds without touching anything.
    p.film(f'waiting-{n}',3000,250)
    if n in (4,5):
        if p.touch: p.send(op='hold',id='hold.hud.touch.right',ms=500)
        else: p.send(op='key',key='KeyD',hold_ms=500)
        p.film(f'walked-{n}',2000,200)
    slot=(plan[p.name] or [0]).pop(0); before=[a.get('hp') for a in p.people() if not a.get('you')]; p.cast(slot); p.film(f'cast-{n}-slot{slot}',6500,200); p.shot(f'after-{n}'); p.learn(before)
for q in (mara,nina): q.shot('end')
done(mara,nina)
