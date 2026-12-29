from player import *
device=sys.argv[2]
p=Player('visitor',device!='desktop')
def wait(ms=500):p.send(op='wait',ms=ms)
def shot(tag):
    wait(300);p.shot(tag)
first_visit(p,'Mica')
if device=='cut':p.send(op='cutouts',side=59,bottom=16)
p.click('station.hub.simulator')
shot('portal')
p.click('btn.title.quick_duel')
shot('setup')
p.click('btn.lobby.toggle_ready')
wait(600)
p.click('btn.lobby.start_match')
for index in range(3):
    if not p.my_turn(45) or 'post_match' in p.look()[0]['modals']:break
    shot('aim-'+str(index))
    g=p.game();tell('visitor','aim',hint=g.get('cast_hint'),positions=[a['pos'] for a in p.people(g)])
    p.cast([0,2,1][index],'shot',deg=[-12,8,4][index],power=1,ms=4300,every=145)
    wait(4000)
done(p)
