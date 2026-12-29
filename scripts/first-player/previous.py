from journey import *
import shutil
def previous(live):
    p=Player('host')
    p.H=720
    init(p)
    p.click('station.hub.simulator','btn.title.quick_duel')
    p.until(lambda h,u:'btn.lobby.start_match' in u,30)
    choose(p,'select.lobby.map','Gallows Bridges')
    if live:choose(p,'select.lobby.play_style','Live Trial')
    else:choose(p,'select.lobby.turn_timer','15s')
    p.shot('lobby')
    start(p)
    last=-1
    t=time.time()
    for i in range(380):
        if over(p):break
        g=p.game()
        if time.time()-t>290:
            p.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm')
            break
        if live or (g.get('phase')=='Action' and g.get('driver')=='human' and g.get('turn')!=last):
            last=g.get('turn')
            p.cast([2,5,0][i%3],'real',live=live,power=.8,ms=900,every=320)
        time.sleep(.75)
    if not waitpost(p,60):
        p.shot('missing')
        raise AssertionError('did not finish')
    record(p,'before')
    path,_=export(p,'saved')
    assert path
    shutil.copyfile(path,OUT+('/live.artreplay' if live else '/turns.artreplay'))
    done(p)
