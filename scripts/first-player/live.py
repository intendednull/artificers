"""A crowd: two friends and four bots in a Live Trial. Can one read whose damage is whose, and one's own?"""
from player import *
mara,nina=Player('host'),Player('nina',touch=True)
def setup(h):
    h.send(op='select',id='select.lobby.play_style',option='Live Trial'); h.send(op='select',id='select.lobby.map',option=os.environ.get('MAP','Sunken Orchard'))
    for _ in range(4): h.click('btn.lobby.add_bot'); h.send(op='wait',ms=500)
together(mara,nina,'Mara','Nina',(844,390),setup=setup); mara.shot('lobby'); start(mara,nina); time.sleep(2)
for n in range(9):
    for p in (mara,nina):
        if 'post_match' in p.look()[0]['modals']: break
        p.cast([4,2,0,5,6][n%5],live=True); p.film(f'fight-{n}',3500,200)
for q in (mara,nina): q.shot('end')
done(mara,nina)
