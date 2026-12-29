from player import *
device=sys.argv[2]
p=Player('visitor',device!='desktop')
def wait(ms=500):p.send(op='wait',ms=ms)
def begin():
    first_visit(p,'Mica')
    if device=='cut':p.send(op='cutouts',side=59,bottom=16)
def hit(k):
    if not p.send(op='click',id=k).get('ok'):raise Exception('no click '+k)
def evaluate(js):p.send(op='eval',js=js)
def shot(name):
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
    shot(name+'-save')
    wait(2100)
def share(name,key):
    hit(key);hit('btn.share.copy');hit('btn.share.close')
    shot(name+'-copy')
def notices():
    begin()
    hit('station.hub.crafting')
    hit('btn.craft.paint_item')
    wait(2100)
    share('item','btn.anvil.export')
    hit('toggle.anvil.mirror_x')
    shot('item-mirror')
    save_note('item')
    hit('btn.anvil.cancel')
    if 'select.craft.more' in p.nodes():
        p.send(op='select',id='select.craft.more',option='Export')
        hit('btn.share.copy');hit('btn.share.close')
        shot('workshop-copy')
    else:share('workshop','btn.craft.export')
    save_note('workshop')
    hit('btn.craft.save_back')
    hit('station.hub.customize')
    if p.touch:hit('btn.wardrobe.edit')
    wait(2200)
    share('wardrobe','btn.wardrobe.export')
    save_note('wardrobe')
def table():
    begin()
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
    shot('long-turn')
    wait(2200);shot('after-turn')
for task in [notices,table]:
    try:task()
    except Exception as err:
        p.problem(str(err));p.shot('problem-'+task.__name__)
done(p)
