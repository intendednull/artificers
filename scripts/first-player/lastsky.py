from weather import *
from threading import Event
host,nina,eye=Player('host'),Player('nina',True),Player('ada',True)
pages=(host,nina,eye)
setup(*pages)
party(host,((nina,'Nina',(568,320)),(eye,'Ada',(568,320))))
for p in (nina,eye):sizes(p,(568,320,0))
eye.click('station.hub.crafting')
lobby(host,(host,nina))
choose(host,'select.lobby.map','Obsidian Spire')
choose(host,'select.lobby.turn_timer','30s')
choose(host,'select.lobby.sudden_death','Alchemical Storm')
choose(host,'select.lobby.sd_round','Round 6')
host.shot('match-setup')
host.click('btn.lobby.toggle_rules')
start(host,nina)
watch(eye)
when=time.time()
last=Event()
returning=Event()
def play(p):
    prev=-1
    while time.time()-when < 300:
        s=labels(p)
        if s.get('done') or s.get('screen')=='screen.title':break
        if (s.get('r') or 0)>=7 and s.get('h') in ['TurnIntro','Action']:
            last.set()
        if last.is_set():
            # Keep the round open for a reload. Time the end near the second
            # renewal, as in the two earlier watcher losses.
            if p==eye:
                p.shot('final-round')
                p.film('last',ms=19000,every=550)
                break
            if p==host:
                p.click('btn.hud.pause','btn.pause.forfeit')
                if not returning.wait(28):p.problem('no guest reload')
                time.sleep(2.2)
                tell(p.name,'end round',**labels(p))
                if 'btn.forfeit.confirm' in p.nodes():p.click('btn.forfeit.confirm')
                break
            time.sleep(min(10,max(0,when+109-time.time())))
            tell(p.name,'reload',**labels(p))
            returning.set()
            reload(p,'last-reload',1800)
            sizes(p,(568,320,0))
            p.shot('returned')
            break
        if p!=eye and s.get('h')=='Action' and s.get('driver')=='human' and prev!=s.get('s'):
            prev=s['s']
            time.sleep(1.05)
            js(p,"window.__artificers_game.act({steps:['end_turn']})")
        time.sleep(.25)
parallel(*[lambda p=p:play(p) for p in pages])
assert returning.is_set()
for p in (host,eye):
    waitpost(p,35) or p.problem('summary absent')
    p.shot('result')
    trace(p,'end')
    tell(p.name,'result',game=state(p),winner=p.nodes().get('readout.post.winner'))
time.sleep(12)
eye.shot('kept')
assert over(eye)
assert 'enabled' in eye.nodes()['btn.post.watch_replay']['flags']
eye.click('btn.post.watch_replay')
assert eye.until(lambda h,u:'readout.replay.status' in u,35)
time.sleep(.75)
eye.shot('replay-open')
tell('ada','replay',status=status(eye))
for p in [host,eye]:
    r=json.load(open(p.d+'/trace-end.json'))
    cues=sorted({x['call'][0] for x in r if x.get('call') and x['call'][0].startswith('Next')})
    tell(p.name,'forecasts',labels=cues)
    assert 'Next round: oil and lightning' in cues and all(x.startswith('Next round: ') for x in cues)
done(*pages)
