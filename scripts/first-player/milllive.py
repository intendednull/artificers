from weather import *
p=Player('host')
setup(p)
p.click('station.hub.simulator')
p.shot('one-tap-portal')
p.click('btn.title.quick_duel')
assert p.until(lambda h,u:'btn.lobby.start_match' in u,25)
choose(p,'select.lobby.map','The Powder Mill')
choose(p,'select.lobby.play_style','Live Trial')
choose(p,'select.lobby.sudden_death','Alchemical Storm')
p.shot('setup-weather')
p.click('btn.lobby.toggle_rules')
p.shot('setup')
start(p)
g=p.game()
tell('host','playing',level=g.get('level_title'),live=g.get('live'))
assert g['live'] and g['level_title']=='The Powder Mill'
p.shot('kegs')
for i in range(270):
    s=labels(p)
    if s.get('done'):break
    if (s.get('call') or '').startswith('Next'):
        p.shot('live-notice')
        break
    time.sleep(.35)
trace(p,'live')
r=json.load(open(p.d+'/trace-live.json'))
cues=sorted({x['call'][0] for x in r if x.get('call') and x['call'][0].startswith('Next')})
tell('host','live forecast',labels=cues)
assert 'Next: acid rain' in cues and all(x.startswith('Next: ') for x in cues)
done(p)
