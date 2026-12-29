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
    click('btn.anvil.undo')
    shot('undo')
    click('btn.anvil.redo')
    shot('redo')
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
    p.send(op='reload',timeout_ms=120000)
    if device=='small':p.send(op='cutouts',side=59,bottom=16)
    shot('reloaded',1100)
    click('station.hub.crafting')
    u=shot('workshop-after-reload',1700)
    if 'Custom' not in u['btn.craft.paint_item']['value']:p.problem('paint lost on reload')
    click('btn.craft.paint_item')
    shot('art-after-reload')
    click('btn.anvil.cancel')
    click('btn.craft.save_back')
    wait(750)
def play():
    mode={'desktop':'Turn-Based','phone':'Live Trial','small':'Crown Hunt'}[device]
    live=mode!='Turn-Based'
    click('station.hub.simulator')
    shot('portal')
    click('btn.title.quick_duel')
    p.until(lambda h,u:'btn.lobby.toggle_ready' in u,30)
    u=shot('setup',700)
    if u['select.lobby.play_style']['value']!='Turn-Based':p.problem('default is not turns')
    if live:
        assert p.send(op='select',id='select.lobby.play_style',option=mode).get('ok')
        u=shot('style',900)
        if u['select.lobby.play_style']['value']!=mode:p.problem('not '+mode)
    click('btn.lobby.toggle_rules')
    u=shot('rules',500)
    if u['select.lobby.sudden_death']['value']!='Rising Lava Tide':p.problem('wrong default')
    click('btn.lobby.toggle_rules')
    click('btn.lobby.toggle_ready')
    p.until(lambda h,u:'disabled' not in u.get('btn.lobby.start_match',{'flags':'disabled'})['flags'],30)
    shot('ready')
    p.film('start',3500,300,dict(op='click',id='btn.lobby.start_match'))
    assert p.until(lambda h,u:'match_hud' in h['screen'],30)
    shot('opening')
    now=time.time()
    previous=None
    casts=0
    while time.time()-now<560:
        h,u,_=p.look()
        if 'post_match' in h['modals']:break
        g=p.game()
        if live and (g.get('respawn') or {}).get('down'):
            if 'tap to choose' in u.get('hud.banner.turn',{}).get('value','').lower():
                p.send(op='click_at',x=320 if p.touch else 640,y=127 if p.touch else 210)
        elif live or g.get('driver')=='human' and g.get('phase')=='Action' and previous!=g.get('turn'):
            if not casts:shot('aim',100)
            previous=g.get('turn')
            p.cast([0,2,5,3,4,6][casts%6],f'cast-{casts}',live=live,ms=1950 if live else 2600,every=300)
            if casts<2:shot(f'after-{casts}',0)
            casts+=1
        wait(410)
    u=shot('summary',900)
    if 'readout.post.winner' not in u:p.problem('no result')
    g=p.game()
    tell('visitor','match ends',style=mode,attempts=casts,confirmed=g.get('cast_seq'),tick=g.get('tick'),win=g.get('outcome'),lives=g.get('lives'),scores=u.get('list.post.stats',{}).get('value'))
try:
    p.send(op='film_loading',path='/',name='arrival',ms=1200,timeout_ms=120000)
    if device=='small':p.send(op='cutouts',side=59,bottom=16)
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
    draw()
    play()
except Exception as err:
    import traceback
    traceback.print_exc()
    p.problem(str(err))
    shot('stuck')
done(p)
