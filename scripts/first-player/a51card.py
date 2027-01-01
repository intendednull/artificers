"""The explanation card on a desk, frame by frame: it opens, the pointer goes from spell to spell, and the countdown runs. Also at the Anvil and in the Lab's windows."""
from a51 import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); ready51(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(667,375)),)); lobby(mara,ALL); choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.map','Gallows Bridges'); choose(mara,'select.lobby.sudden_death','Off'); start(*ALL); time.sleep(3); p=mara
def fire(slots):
    for s in slots: p.send(op='click',id=f'btn.hud.spell.{s}',force=True); p.send(op='click_at',x=640,y=130,hold_ms=60); p.send(op='wait',ms=1400)
def on_(i): return lambda: p.send(op='hover',id=i)
def away(): W,H=size(p); p.send(op='hover',x=W//2,y=150); p.send(op='wait',ms=900)
B='btn.hud.spell.'
def moves(tag,ids):
    away(); frames(p,f'{tag}-opens',on_(ids[0]))
    for a,b in zip(ids,ids[1:]): frames(p,f'{tag}-{a.split(".")[-1]}-to-{b.split(".")[-1]}',on_(b),700)
    away()
def cools(): fire((6,5,4,3)); away(); [hold(p,s,f'cooling-{s}',4200) for s in (4,6,5)]
def match():
    cools(); moves('ready',(B+'0',B+'3',B+'6','btn.hud.utility')); fire((6,5,4)); moves('cooling',(B+'4',B+'5',B+'6',B+'0')); p.send(op='click',id='btn.hud.utility',force=True); p.send(op='click_at',x=640,y=130,hold_ms=60); p.send(op='wait',ms=600); hold(p,None,'swift',3500)
    for w,h in ((1024,600),(1600,900)): p.send(op='viewport',w=w,h=h); p.send(op='wait',ms=900); fire((5,)); moves(f'{w}',(B+'5',B+'0',B+'6')); hold(p,5,f'{w}',2600)
    p.send(op='viewport',w=1280,h=720); p.send(op='wait',ms=900)
def phone(): [nina.send(op='click',id=f'{B}{s}',force=True) or 1 for s in (6,)]; W,H=size(nina); nina.send(op='drag',**{'from':[W*.5,H*.42],'to':[W*.5+20,H*.42+105],'steps':5,'step_ms':30}); nina.send(op='wait',ms=900); hold(nina,6,'phone',4200); nina.shot('phone')
def anvil():
    all_give_up(mara,(nina,)); mara.until(lambda h,u:'btn.post.main_menu' in u,40); lab(mara); mara.click('station.hub.crafting'); mara.send(op='wait',ms=1500); c=[k for k in p.nodes() if k.startswith('card.craft.rune.')]; moves('anvil',(c[0],c[1],c[5],c[2])); s=[k for k in p.nodes() if k.startswith('slot.craft.rune.')]; moves('rail',s[:3]); moves('header',('btn.craft.try_swap','btn.craft.combos','btn.craft.save_back'))
do(match); do(phone); do(anvil); done(*ALL)
