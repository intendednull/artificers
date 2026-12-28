"""Pictures of the staged "Stole a life": Nina plays on a phone of 667x375, Ada watches on one of 640x360."""
from a46 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True); PAGES=(mara,nina,ada)
for p in PAGES: note(p)
mara.send(op='reload',timeout_ms=60000); code=room(mara,((nina,'Nina',(667,375)),),()); first_visit(ada,'Ada','/#p='+code,(640,360)); ada.H=360; ada.click('station.hub.crafting')
mara.click('station.hub.simulator','btn.party.open') if 'btn.party.play' not in mara.nodes() else None; mara.click('btn.party.play'); [p.until(lambda h,u:'lobby_room' in h['screen'],60) for p in (mara,nina)]
choose(mara,'select.lobby.play_style',MODE); choose(mara,'select.lobby.map','The Acid Catacombs')
for _ in range(4): mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=900)
start(mara,nina)
def roll(p,first=lambda:None):
    first()
    for k in range(3): p.send(op='film',name=f'roll-{k:02d}',ms=11000,every=60,timeout_ms=60000)
def watch():
    ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,30) or ada.problem('is not offered to watch'); ada.click('btn.party.watch'); ada.until(lambda h,u:'match_hud' in h['screen'],40) or ada.problem('sees no match')
R=[Thread(target=roll,args=(nina,)),Thread(target=roll,args=(ada,watch))]; [t.start() for t in R]
[t.join() for t in R]; mara.shot('desktop'); done(*PAGES)
