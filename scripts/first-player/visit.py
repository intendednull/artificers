from player import *
device=sys.argv[2]
p=Player('visitor',device!='desktop')
def wait(ms=500):p.send(op='wait',ms=ms)
def shot(tag):
    wait(260);p.shot(tag)
def portal():
    first_visit(p,'Mica')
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
    p.film(label,4700,155,dict(op='choose_place',after=580))
    try:tell(device,'picked',answer=json.load(open(p.d+'/eval.json')))
    except Exception:pass
    shot(label+'-return')
if launch('duel'):
    for index in range(3):
        if not p.my_turn(45) or 'post_match' in p.look()[0]['modals']:break
        shot('aim-'+str(index))
        g=p.game();tell('visitor','aim',hint=g.get('cast_hint'),positions=[a['pos'] for a in p.people(g)])
        p.cast([0,2,1][index],'shot',deg=[-12,8,4][index],power=1,ms=4300,every=145)
        wait(4000)
if launch('live'):
    if p.touch:drop('live-pick')
    else:p.cast(0,'live-cast',live=True,ms=2600,every=150)
portal()
p.click('btn.title.quick_duel')
shot('setup')
if device=='phone':
    p.send(op='select',id='select.lobby.play_style',option='Crown Hunt')
    wait(500);p.click('btn.lobby.add_bot')
    shot('crown-setup')
    start(p);wait(3000);drop('crown-pick')
done(p)
