from player import *
device=sys.argv[2]
p=Player('visitor',device!='desktop')
def wait(ms=250):p.send(op='wait',ms=ms)
def shot(tag,ms=150):
    if ms:wait(ms)
    p.shot(tag)
    h,u,_=p.ui()
    tell('visitor',tag,screen=h['screen'],modals=h['modals'],turn=h.get('whose_turn'),note={k:v['bounds'] for k,v in u.items() if k.startswith('toast.')},spell=u.get('btn.hud.spell.0'))
    return u
def click(key):
    result=p.send(op='click',id=key)
    if not result.get('ok'):raise ValueError('cannot click '+key+' '+str(result.get('error',''))[:120])
def rect(key):
    return list(map(float,p.nodes()[key]['bounds'].split(',')))
def leave(tag):
    u=p.nodes()
    if 'btn.hud.pause' in u and 'btn.post.main_menu' not in u:
        click('btn.hud.pause')
        click('btn.pause.forfeit')
        if 'btn.forfeit.confirm' in p.nodes():click('btn.forfeit.confirm')
    if p.until(lambda h,u:'btn.post.main_menu' in u or 'station.hub.crafting' in u,6):
        if 'btn.post.main_menu' in p.nodes():click('btn.post.main_menu')
    if not p.until(lambda h,u:'station.hub.crafting' in u,6):
        shot(tag+'-stranded')
        p.problem('no return to Lab after '+tag)
        p.send(op='open',path='/')
    wait(300)
def enter(tag,live=False):
    click('station.hub.simulator')
    if tag=='duel':shot('portal')
    click('btn.title.quick_duel')
    wait(450)
    if live:p.send(op='select',id='select.lobby.play_style',option='Live Trial')
    u=shot(tag+'-setup',450)
    if 'disabled' in u.get('btn.lobby.start_match',{}).get('flags',''):
        click('btn.lobby.toggle_ready')
        shot(tag+'-ready')
    click('btn.lobby.start_match')
    if not p.until(lambda h,u:'match_hud' in h['screen'] or 'btn.hud.spell.0' in u,14):raise ValueError('did not start '+tag)
    shot(tag+'-opening',600)
def play(tag,live=False):
    enter(tag,live)
    now=time.time()
    previous=None
    casts=0
    while time.time()-now < (18 if live else 45) and casts<3:
        h,u,_=p.look()
        if 'post_match' in h['modals']:break
        g=p.game()
        if live and (g.get('respawn') or {}).get('down'):
            p.send(op='click_at',x=int(g['view']['size'][0]*.5),y=125 if p.touch else 220)
            continue
        if live or g.get('driver')=='human' and g.get('phase')=='Action' and previous!=g.get('turn'):
            if not casts:shot(tag+'-aim',100)
            previous=g.get('turn')
            p.cast([0,2,1][casts],tag+'-'+str(casts),live=live,ms=1850 if live else 2350,every=300)
            shot(tag+'-shot-'+str(casts),0)
            casts+=1
        else:wait(300)
    g=p.game()
    tell('visitor',tag,shots=casts,confirmed=g.get('cast_seq'),phase=g.get('phase'),live=g.get('live'))
    if casts==0:p.problem('no casts in '+tag)
    leave(tag)
def draw():
    click('station.hub.crafting')
    shot('anvil',1200)
    p.film('test-spell',1900,230,dict(op='click',id='canvas.craft.testbox',hold_ms=260))
    shot('preview',0)
    click('btn.craft.paint_item')
    shot('painter')
    click('btn.anvil.clear')
    click('palette.anvil.color.14')
    click('tool.anvil.fill')
    x,y,w,h=rect('canvas.anvil.grid')
    def cell(i,j):return [round(x+w*(i+.5)/16),round(y+h*(j+.5)/16)]
    a,b=cell(7,7)
    p.send(op='click_at',x=a,y=b)
    click('tool.anvil.pencil')
    click('palette.anvil.color.19')
    for j in range(3,13):
        p.send(op='drag',**{'from':cell(3,j),'to':cell(12,j),'steps':2})
    click('palette.anvil.color.0')
    for i in [1,0,-1]:
        p.send(op='drag',**{'from':cell(5,5+i),'to':cell(10,10+i),'steps':4})
        p.send(op='drag',**{'from':cell(5,10+i),'to':cell(10,5+i),'steps':4})
    shot('painted')
    click('btn.anvil.export')
    shot('share')
    t=time.monotonic()
    click('btn.share.copy')
    click('btn.share.close')
    u=shot('returned-after-copy',0)
    tell('visitor','after copy',ms=round((time.monotonic()-t)*1000),tools={k:n['bounds'] for k,n in u.items() if k.startswith(('tool.anvil','toggle.anvil','palette.anvil.color.2','toast.'))})
    click('toggle.anvil.mirror_x')
    u=shot('mirror-tap',0)
    tell('visitor','mirror',ms=round((time.monotonic()-t)*1000),state=u.get('toggle.anvil.mirror_x'))
    if 'selected' not in u['toggle.anvil.mirror_x']['flags']:p.problem('Mirror tap lost')
    wait(max(10,round((2.3-time.monotonic()+t)*1000)))
    shot('after-copy',0)
    click('btn.anvil.save')
    u=shot('applied',0)
    if 'Custom' not in u['btn.craft.paint_item']['value']:p.problem('custom flag missing')
    t=time.monotonic()
    click('btn.craft.save_back')
    shot('left-after-save',0)
    tell('visitor','after save',ms=round((time.monotonic()-t)*1000))
    if 'station.hub.simulator' not in p.nodes():raise ValueError('save did not return to Lab')
    enter('painted-duel')
    if p.until(lambda h,u:'Your Turn' in h.get('whose_turn','') or 'post_match' in h['modals'],12):
        shot('equipped',0)
    wait(850)
    p.send(op='reload',timeout_ms=120000)
    u=shot('reloaded',1000)
    if 'btn.hud.spell.0' in u or 'btn.post.main_menu' in u:leave('reloaded')
    if 'btn.lobby.leave' in p.nodes():click('btn.lobby.leave')
    click('station.hub.crafting')
    u=shot('workshop-after-reload')
    if 'Custom' not in u['btn.craft.paint_item']['value']:p.problem('paint lost on reload')
    click('btn.craft.paint_item')
    shot('art-after-reload')
    click('btn.anvil.cancel')
    click('btn.craft.save_back')
    enter('again')
    shot('icon-after-reload',1200)

try:
    p.send(op='film_loading',path='/',name='arrival',ms=1200,timeout_ms=120000)
    shot('welcome')
    p.send(op='type',id='input.welcome.name',text='Mica')
    shot('named')
    click('btn.welcome.enter')
    shot('lab',1300)
    x,y,w,h=rect('station.hub.customize')
    a=[round(x+w*.2),round(y+h*.5)]
    b=[round(x+w*.8 if p.touch else x+w+30),round(y+h*.5)]
    tell('visitor','swipe',box=[x,y,w,h],start=a,end=b)
    p.send(op='drag',**{'from':a,'to':b,'steps':6,'hold_end_ms':120})
    u=shot('landmark-swipe')
    if 'station.hub.simulator' not in u:
        p.problem('swipe left the Lab')
        if 'btn.wardrobe.save_back' in u:click('btn.wardrobe.save_back')
    play('duel')
    play('trial',True)
    draw()
except Exception as err:
    import traceback
    traceback.print_exc()
    p.problem(str(err))
    shot('stuck')
done(p)
