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
def portal():
    if 'station.hub.simulator' not in p.nodes():first_visit(p,'Mica')
    if device=='cut':p.send(op='cutouts',side=59,bottom=16)
    p.click('station.hub.simulator')
    shot('portal')
    p.send(op='eval',js='window.__artificers_ui.view().solo_fights')
    cards=json.load(open(p.d+'/eval.json'))
    tell(device,'buttons',boxes=cards)
    return cards
def launch(kind):
    cards=portal()
    b=cards[kind]
    p.send(op='click_at',x=round(b['x']+b['w']/2),y=round(b['y']+b['h']/2))
    wait(1200)
    shot(kind)
    if 'lobby_room' in p.look()[0]['screen']:
        p.problem('stopped in setup '+kind)
        if kind=='live':p.send(op='select',id='select.lobby.play_style',option='Live Trial')
        if 'disabled' in p.nodes()['btn.lobby.start_match']['flags']:p.click('btn.lobby.toggle_ready')
        p.click('btn.lobby.start_match')
    if not p.until(lambda h,u:'match_hud' in h['screen'],15):
        p.problem('no match '+kind);return False
    g=p.game()
    tell(device,kind,live=g.get('live'),bots=g.get('bot_seats'),map=g.get('level_title'))
    if g.get('live')!=(kind=='live') or g.get('bot_seats')!=[1]: p.problem('wrong fight '+kind)
    return True
def drop(label):
    if not p.send(op='knock_out',ms=40000,timeout_ms=47000).get('ok'):
        p.shot('still-standing');tell(device,'no knockout');return
    p.film(label,4700,155,dict(op='choose_place',after=475))
    try:tell(device,'picked',answer=json.load(open(p.d+'/eval.json')))
    except Exception:pass
    shot(label+'-return')
def hit(k):
    if not p.send(op='click',id=k).get('ok'):raise Exception('no click '+k)
def evaluate(js):p.send(op='eval',js=js)
def check_note(name):
    p.shot(name)
    u=p.ui()[1]
    def box(n):
        return list(map(float,n['bounds'].split(','))) if ',' in n.get('bounds','') else []
    def over(r,b):
        return b and r[0]<b[0]+b[2] and b[0]<r[0]+r[2] and r[1]<b[1]+b[3] and b[1]<r[1]+r[3]
    notices={k:box(n) for k,n in u.items() if k.startswith('toast.')}
    tools={k:box(n) for k,n in u.items() if k.startswith(('btn.','input.','slot.','tab.','toggle.','select.','palette.','tool.','card.','list.anvil.','canvas.anvil.','canvas.wardrobe.','canvas.craft.','hud.'))}
    for toast,r in notices.items():
        overlaps=[k for k,b in tools.items() if r and over(r,b)]
        tell(device,'notice',place=name,id=toast,rect=r,over=overlaps)
        if overlaps and (p.touch or 'turn' in name):p.problem('covered '+str(overlaps))
    return u
def save_note(name):
    wait(2100)
    evaluate('window.__artificers_ui.act({Profile:{Notice:"Session only · Back up in Settings / Profile"}})')
    wait(130)
    check_note(name+'-save')
    wait(2100)
def share(name,key):
    hit(key);hit('btn.share.copy');hit('btn.share.close')
    check_note(name+'-copy')
def table():
    first_visit(p,'Mica')
    if device=='cut':p.send(op='cutouts',side=59,bottom=16)
    hit('station.hub.simulator');hit('btn.title.quick_duel');wait(700)
    p.send(op='select',id='select.lobby.map',option='The Powder Mill')
    p.send(op='select',id='select.lobby.play_style',option='Live Trial')
    for _ in range(4):hit('btn.lobby.add_bot')
    p.send(op='select',id='select.lobby.play_style',option='Turn-Based')
    shot('six')
    hit('btn.lobby.toggle_ready')
    wait(350)
    p.film('roster',2800,145,dict(op='click',id='btn.lobby.start_match'))
    if not p.until(lambda h,u:'btn.hud.spell.0' in u,16):raise Exception('start')
    wait(200)
    g=p.game()
    tell(device,'players',level=g.get('level_title'),positions=[a['pos'] for a in p.people(g)],view=g.get('view'))
    shot('health')
    evaluate('window.__artificers_ui.act('+json.dumps({'Party':{'Failed':' · '.join('Wanderer Mirabel'+str(i) for i in range(8))}})+')')
    wait(120)
    check_note('long-turn')
    wait(2200);shot('after-turn')
def draw():
    click('station.hub.crafting')
    shot('anvil',1200)
    p.film('test-spell',1900,230,dict(op='click',id='canvas.craft.testbox',hold_ms=260))
    shot('preview',0)
    if 'select.craft.more' in p.nodes():
        p.send(op='select',id='select.craft.more',option='Export')
        hit('btn.share.copy');hit('btn.share.close')
        check_note('workshop-copy')
    else:share('workshop','btn.craft.export')
    save_note('workshop')
    click('btn.craft.paint_item')
    shot('painter')
    save_note('item')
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
    if device=='cut':p.send(op='cutouts',side=59,bottom=16)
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
    if device=='cut':p.send(op='cutouts',side=59,bottom=16)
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
    if launch('duel'):
        for index in range(3):
            if not p.my_turn(45) or 'post_match' in p.look()[0]['modals']:break
            shot('aim-'+str(index))
            g=p.game()
            tell(device,'aim',hint=g.get('cast_hint'),positions=[a['pos'] for a in p.people(g)])
            p.cast([0,2,1][index],'shot',deg=[-12,8,4][index],power=1,ms=4300,every=145)
        leave('direct-duel')
    if launch('live'):
        if p.touch:drop('live-pick')
        p.cast(0,'live-cast',live=True,ms=2300,every=150)
        leave('direct-live')
    if device=='phone':
        portal()
        click('btn.title.quick_duel')
        wait(500)
        p.send(op='select',id='select.lobby.play_style',option='Crown Hunt')
        wait(500);p.click('btn.lobby.add_bot')
        shot('crown-setup')
        start(p);wait(2300);drop('crown-pick')
        leave('crown')
    if p.touch:
        hit('station.hub.customize')
        hit('btn.wardrobe.edit')
        wait(2200)
        share('wardrobe','btn.wardrobe.export')
        save_note('wardrobe')
        hit('btn.wardrobe.cancel')
        if 'station.hub.crafting' not in p.nodes() and 'btn.wardrobe.save_back' in p.nodes():hit('btn.wardrobe.save_back')
    draw()
except Exception as err:
    import traceback
    traceback.print_exc()
    p.problem(str(err))
    shot('stuck')
try:table()
except Exception as e:
    p.problem(str(e));p.shot('table-stuck')
done(p)
