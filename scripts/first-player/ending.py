from journey import *
host,guest,eye=Player('host'),Player('nina',True),Player('ada',True)
pages=host,guest,eye
events="""(()=>{window.states=[];let last;setInterval(()=>{try{
 const s=window.__artificers_ui.snapshot(),n=s.nodes;
 const r=n['readout.post.winner'],t=n['toast.party.notice'];
 const v=[s.active_screen,s.open_modals.join(','),!!r,!!n['btn.post.watch_replay']?.enabled,t?.label];
 if(last!==String(v)&&states.length<500){last=String(v);states.push([Date.now(),...v])}
}catch{}},60)})()"""
for p in pages:p.send(op='eval',js=events,onload=True)
reload(host)
party(host,((guest,'Nina',(667,375)),(eye,'Ada',(640,360))))
sizes(guest,medium);sizes(eye,small)
eye.click('station.hub.crafting')
lobby(host,(host,guest))
choose(host,'select.lobby.map','Obsidian Spire')
choose(host,'select.lobby.turn_timer','15s')
if 'select.lobby.turn_timer' in host.nodes():host.click('btn.lobby.toggle_rules')
start(host,guest);watch(eye)
marks=js(eye,'window.marks??[]')
tell('ada','first watch',markers=marks)
def due(sec):
    if marks:time.sleep(max(0,marks[0][0]/1000+sec-time.time()))
    else:time.sleep(max(0,start_at+sec-time.time()))
start_at=time.time()
def stop():
    due(49)
    host.click('btn.hud.pause','btn.pause.forfeit')
    host.shot('confirm')
    due(56)
    host.click('btn.forfeit.confirm')
    tell('host','gave up')
    time.sleep(8);host.shot('result')
def return_seat():
    due(52);tell('nina','reloading')
    reload(guest);sizes(guest,medium);guest.shot('back')
def see():
    due(45)
    eye.shot('watching')
    due(54)
    if os.getenv('DELAY')=='slow':
        js(eye,'window.__artificers_ui.cmd({manual_clock:true})')
        due(61)
        js(eye,'window.__artificers_ui.cmd({manual_clock:false})')
    if os.getenv('DELAY')=='brief':
        js(eye,'window.__artificers_ui.cmd({manual_clock:true})')
        due(58)
        js(eye,'window.__artificers_ui.cmd({manual_clock:false})')
    eye.film('renewal',ms=12000,every=350)
    due(74);eye.shot('result')
run_parallel(stop,return_seat,see)
for p in pages:
    tell(p.name,'markers',rows=js(p,'window.marks??[]'))
    tell(p.name,'screen changes',rows=js(p,'window.states??[]'))
    tell(p.name,'final',result=state(p),over=over(p))
    if not over(p): p.problem('lost result')
if over(eye) and 'enabled' in eye.nodes().get('btn.post.watch_replay',{}).get('flags',''):
    eye.click('btn.post.watch_replay')
    on(eye,'replay',25,'opens')
    replay(eye,'replay',True)
else:eye.problem('watcher has no replay')
done(*pages)
