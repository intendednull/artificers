from journey import *
host,nina,ada=Player('host'),Player('nina',True),Player('ada',True)
pages=(host,nina,ada); init(*pages)
party(host,((nina,'NinaMaximillianW',(640,360)),(ada,'AdaMoonlightStar',(667,375))))
sizes(ada,medium);sizes(nina,small);ada.click('station.hub.crafting')
lobby(host,(host,nina));choose(host,'select.lobby.turn_timer','15s')
choose(host,'select.lobby.sudden_death','Off');start(host,nina)
nina.shot('opening');watch(ada)
def notice(p,tag):
    if 'btn.hud.watchers' in p.nodes():
        p.send(op='click',id='btn.hud.watchers')
        record(p,tag)
        p.film(tag,1750,300)
    else:record(p,'no-watchers-'+tag)
def turns():
    seen=set()
    for i in range(90):
        if over(host): break
        h=host.look()[0]
        if h['turn_phase']=='action' and h['whose_turn']=='Your Turn':
            t=host.game().get('turn')
            if t not in seen:
                seen.add(t);host.cast(0,'turn',power=.65,ms=2400,every=400,deg=55)
        time.sleep(1)
def phone():
    for i,size in enumerate([small,medium]):
        sizes(nina,size)
        if not nina.my_turn(50) or over(nina):break
        notice(nina,'during-turn-'+str(i))
        nina.cast(0,'nina',power=.6,ms=3500,every=240,deg=50)
        notice(nina,'between-'+str(i))
        if i==0:
            save(nina,'before-reload');reload(nina,'reload',2600);on(nina,'match_hud',45,'returned')
    time.sleep(4)
    if not over(nina):nina.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm')
def film():
    for i in range(24):
        if over(ada):break
        if i==3:sizes(ada,small)
        if i in (1,4):record(ada,'long-name-'+str(i))
        ada.send(op='film',name='turn-'+str(i),ms=5500,every=400,timeout_ms=35000)
run_parallel(turns,phone,film)
run_parallel(*[lambda p=p:check_end(p,'summary','turns') for p in pages])
if over(host):host.click('btn.post.watch_replay');replay(host,'turns')
done(*pages)
