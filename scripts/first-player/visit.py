from player import *
p=Player('visitor',sys.argv[2]=='phone')
def shot(tag,ms=500):
    p.send(op='wait',ms=ms)
    p.shot(tag)
    h,u,_=p.ui()
    tell('visitor','state',screen=h['screen'],modals=h['modals'],turn=h.get('whose_turn'))
    return u
def click(*keys):
    for k in keys:
        if k not in p.nodes():
            shot('missing-'+k)
            p.problem('could not see '+k)
            return False
        p.click(k)
        p.send(op='wait',ms=350)
    return True
def home():
    u=p.nodes()
    if 'btn.post.main_menu' in u:click('btn.post.main_menu')
    if 'station.hub.crafting' not in p.nodes():
        p.send(op='open',path='/')
    shot('home')
def match(live):
    tag='trial' if live else 'duel'
    click('station.hub.simulator')
    shot(tag+'-menu')
    click('btn.title.quick_duel')
    u=shot(tag+'-setup',1300)
    if live:
        p.send(op='select',id='select.lobby.play_style',option='Live Trial')
        u=shot('trial-selected')
    if 'disabled' in u.get('btn.lobby.start_match',{}).get('flags',''):
        click('btn.lobby.toggle_ready')
        shot(tag+'-ready')
    p.film(tag+'-start',3900,280,dict(op='click',id='btn.lobby.start_match'))
    shot(tag+'-opening')
    now=time.time()
    previous=None
    casts=0
    while time.time()-now < (54 if live else 88):
        h,u,_=p.look()
        if 'post_match' in h['modals']: break
        g=p.game()
        if live and g.get('respawn',{}):
            if (g.get('respawn') or {}).get('down'):
                shot('pick',100)
                p.send(op='click_at',x=335 if p.touch else 640,y=125 if p.touch else 220)
                continue
        if g.get('driver')=='human' and g.get('phase')=='Action' and previous!=g.get('turn') or live:
            if casts==0:shot(tag+'-aim',350)
            previous=g.get('turn')
            slot=[0,2,1,3,5,4,6][casts%7]
            p.cast(slot,tag+'-'+str(casts),live=live,ms=2400 if live else 5100,every=330)
            shot(tag+'-shot-'+str(casts),150)
            casts+=1
        else:
            p.send(op='wait',ms=450)
    g=p.game()
    tell('visitor',tag,shots=casts,confirmed=g.get('cast_seq'),state=g.get('phase'),live=g.get('live'))
    if 'btn.hud.pause' in p.nodes() and 'btn.post.main_menu' not in p.nodes():
        click('btn.hud.pause')
        shot(tag+'-pause')
        click('btn.pause.forfeit','btn.forfeit.confirm')
    shot(tag+'-result',1300)
    home()
p.send(op='film_loading',path='/',name='arrival',ms=1200,timeout_ms=120000)
shot('welcome')
p.send(op='type',id='input.welcome.name',text='Mica')
shot('named')
p.film('enter',3200,250,dict(op='click',id='btn.welcome.enter'))
shot('lab')
if p.touch:p.send(op='drag',**{'from':[84,280],'to':[34,260],'steps':5,'hold_end_ms':400})
else:p.send(op='hold',keys=['KeyA','KeyW'],ms=450)
shot('walk')
if 'btn.wardrobe.save_back' in p.nodes():p.problem('swipe opened the wardrobe');click('btn.wardrobe.save_back');shot('lab-return')
for live in (False,True):
    try:match(live)
    except Exception as err:
        p.problem(str(err));shot('stuck');home()
click('station.hub.crafting')
shot('anvil',2600)
p.film('test-spell',2500,300,dict(op='click',id='canvas.craft.testbox',hold_ms=400));shot('test-spell')
click('slot.craft.rune.0')
shot('first-rune')
click('tab.craft.emitters') if 'tab.craft.emitters' in p.nodes() else None
if 'card.craft.rune.gas' in p.nodes():click('card.craft.rune.gas')
shot('experiment')
done(p)
