from weather import *
from threading import Event
host,nina,eye=Player('host'),Player('nina',True),Player('ada',True)
pages=host,nina,eye
for p in pages:p.send(op='eval',onload=True,js="""(()=>{window.ends=[];let before;setInterval(()=>{try{
 const s=window.__artificers_ui.snapshot(),n=s.nodes;
 const e=[s.active_screen,!!n['readout.post.winner'],!!n['btn.post.watch_replay']?.enabled,n['toast.party.notice']?.label];
 if(String(e)!==before){window.ends.push([Date.now(),...e]);before=String(e)}
}catch{}},120)})()""")
reload(host)
party(host,((nina,'Nina',(667,375)),(eye,'Ada',(640,360))))
sizes(eye,small);sizes(nina,medium)
eye.click('station.hub.crafting')
lobby(host,(host,nina))
choose(host,'select.lobby.map','Obsidian Spire')
choose(host,'select.lobby.turn_timer','30s')
choose(host,'select.lobby.sudden_death','Alchemical Storm')
choose(host,'select.lobby.sd_round','Round 6')
host.click('btn.lobby.toggle_rules')
start(host,nina);watch(eye)
when=time.time()
last,returning=Event(),Event()
def play(p):
    prev=-1
    while time.time()-when<1150:
        s=labels(p)
        if s.get('done') or s.get('screen')=='screen.title':break
        if s.get('r',0)>=6 and s.get('s',0)>=11 and s.get('h') in ['TurnIntro','Action']:
            last.set()
        if last.is_set():
            tell(p.name,'last round',**s)
            if p==host:
                host.click('btn.hud.pause','btn.pause.forfeit')
                assert returning.wait(65)
                time.sleep(2)
                tell(p.name,'finish',**labels(p))
                if 'btn.forfeit.confirm' in host.nodes():host.click('btn.forfeit.confirm')
            else:
                delay=110-(time.time()-when)
                if 0<delay<15:time.sleep(delay)
                tell(p.name,'reloading',**labels(p))
                returning.set()
                reload(p,'reload',1800)
                tell(p.name,'returned',**labels(p))
            return
        if s.get('driver')=='human' and s.get('h')=='Action' and prev!=s.get('s'):
            prev=s['s']
            tell(p.name,'pass',turn=prev,round=s['r'])
            js(p,"window.__artificers_game.act({steps:['end_turn']})")
        time.sleep(.3)
parallel(lambda:play(host),lambda:play(nina))
assert returning.is_set()
assert waitpost(eye,70)
eye.shot('watch-result')
time.sleep(14)
eye.shot('kept')
tell(eye.name,'transitions',states=js(eye,'window.ends.slice(-5)'))
for p in pages:
    tell(p.name,'terminal',game=state(p),winner=p.nodes().get('readout.post.winner'))
assert over(eye)
assert 'enabled' in eye.nodes()['btn.post.watch_replay']['flags']
eye.click('btn.post.watch_replay')
assert eye.until(lambda h,u:'readout.replay.status' in u,40)
time.sleep(.8)
eye.shot('replay-open')
tell(eye.name,'replay',status=status(eye))
done(*pages)
