"""Three pages on one unmodified room. The two players wait for the sky."""
from journey import *
WARN=['Next: acid rain','Next: oil and lightning','Next: ember meteors','The sky picks the highest']
TRACE47=r"""(() => {
 const seen = window.weatherLog = [];let last;
 setInterval(()=>{try{
   const s=window.__artificers_ui?.snapshot?.();
   if(!s?.nodes)return;
   if(s.active_screen!=='screen.match_hud'){
    if(seen.length&&seen.length<5600&&seen.at(-1).exit!==s.active_screen){
      const messages=Object.entries(s.nodes).filter(([id,n])=>n.role==='Toast'||id.startsWith('err.')).map(([id,n])=>[id,n.label,n.error_text]);
      seen.push({exit:s.active_screen,at:Date.now(),tick:seen.at(-1).tick,messages,modals:s.open_modals});
    }
    return;
   }
   const n=s.nodes,g=window.__artificers_game?.state?.();
   if(!g?.running)return;
   let o;try{o=window.__artificers_game.observe('brief'); if(typeof o==='string') o=JSON.parse(o)}catch{}
   const b=id=>{const q=n[id];return q&&[q.label,q.value,q.bounds&&[q.bounds.x,q.bounds.y,q.bounds.w,q.bounds.h]]};
   const row={tick:g.tick,age:g.storm_ticks,round:g.round,turn:g.turn,phase:g.phase,live:g.live,me:g.your_seats,
     active:g.active_seat,driver:g.driver,hash:g.live_hash,turnhash:g.hash,catching:g.catching_up,seq:g.cast_seq,
     lives:g.lives,full:g.full_tide,at:Date.now(),call:b('hud.toast.callout'),bar:b('hud.banner.turn'),clock:b('hud.timer.turn'),
     gust:b('btn.hud.utility'),spell:b('btn.hud.spell.3'),hp:o?.artificers?.map(a=>[a.hp,a.pos,!!a.knocked_out]),events:o?.events};
   let key=JSON.stringify([g.tick,g.catching_up,row.call,row.bar,row.lives]);
   if(key!==last&&seen.length<5600){seen.push(row);last=key;}
 }catch{}},160);
})()"""
def setup(*pages):
    for p in pages:
        p.send(op='eval',js=CLIP,onload=True)
        p.send(op='eval',js=TRACE47,onload=True)
        p.send(op='downloads')
    reload(pages[0])
def trace(p,name):
    rows=js(p,'window.weatherLog') or []
    json.dump(rows,open(p.d+'/trace-'+name+'.json','w'))
    def short(e):
        return [e['tick'],e.get('age'),e.get('round'),e.get('phase'),(e.get('call') or [''])[0]]
    cues=[]
    for e in rows:
        w=short(e)
        if not cues or cues[-1][-1]!=w[-1]:cues.append(w)
    tell(p.name,name+' timeline',count=len(rows),cues=[c for c in cues if c[-1] in WARN],end=short(rows[-1]) if rows else None)
def band(t):
    if t is None:return 'dry'
    if t<180:return 'alert'
    if t>=2700:return 'highest'
    return ('acid','oil','ember','acid2','oil2','ember2')[(t-180)//420]
def rules(p,mode,arena,weather=True):
    p.shot('lobby-default')
    get=lambda i:p.nodes().get('select.lobby.'+i,{}).get('value')
    if get('play_style')!='Turn-Based':p.problem('default play style '+str(get('play_style')))
    choose(p,'select.lobby.map',arena)
    if mode!='Turn-Based':choose(p,'select.lobby.play_style',mode)
    if not get('sudden_death'): p.click('btn.lobby.toggle_rules');time.sleep(.55)
    p.shot('rules-default')
    if get('sudden_death')!='Rising Lava Tide':p.problem('default hazard '+str(get('sudden_death')))
    if mode=='Turn-Based':
        choose(p,'select.lobby.turn_timer','15s')
        choose(p,'select.lobby.sd_round','Round 6')
    if weather:
        choose(p,'select.lobby.sudden_death','Alchemical Storm')
        p.shot('rules-picked')
        p.send(op='click',id='select.lobby.sudden_death',hold_ms=850)
        p.shot('rules-menu')
        if p.touch:p.send(op='click_at',x=110,y=38)
        else:p.send(op='select',id='select.lobby.sudden_death',option='Alchemical Storm')
        time.sleep(.35)
    if 'select.lobby.sudden_death' in p.nodes():p.click('btn.lobby.toggle_rules')
    p.shot('rules-closed')
def summary(p,name,weather=True):
    if not waitpost(p,110):
        p.shot('missing-summary');p.problem('did not reach a summary');return
    u=record(p,name)
    trace(p,name)
    check_totals(p,u,'post')
    log=u.get('panel.post.cast_log',['',''])[1] or ''
    lines=[l for l in log.splitlines() if ' · the Storm · ' in l]
    p.stormrows=lines
    if not lines and weather:tell(p.name,'no weather lines',tag=name)
    if not weather and not lines: tell(p.name,'no weather reported in lava game')
    why=u.get('readout.post.why',[''])[0]
    p.win=u.get('readout.post.winner',['',''])[1]
    p.result=state(p)
    tell(p.name,'outcome',winner=p.win,why=why,storm=lines,result=p.result)
    if not weather and (lines or 'KO by the Storm' in why):p.problem('storm in the tide')
    k=re.search(r'(\d+) KO by the Storm · (\d+) damage',why)
    if k:
        total=lambda word:sum(int(x) for x in re.findall(r'(\d+) '+word,' '.join(lines)))
        if tuple(map(int,k.groups()))!=(total('KO'),total('damage')):p.problem('storm totals disagree within the summary')
    if p.touch:
        for i in range(2):
            p.send(op='drag',**{'from':[300,161],'to':[300,62],'steps':6,'step_ms':45})
            time.sleep(.35);p.shot(name+'-more-'+str(i))
def labels(p):return js(p,"""(()=>{let n=window.__artificers_ui.snapshot().nodes,g=window.__artificers_game.state();return {screen:window.__artificers_ui.snapshot().active_screen,a:g.storm_ticks,t:g.tick,r:g.round,s:g.turn,driver:g.driver,h:g.phase,c:g.catching_up,call:n['hud.toast.callout']?.label,bar:n['hud.banner.turn']?.value,done:!!n['readout.post.winner'],full:g.full_tide,l:g.lives}})()""") or {}
def parallel(*jobs):
    failures=[]
    def wrap(job):
        try:job()
        except Exception:failures.append(traceback.format_exc()[-750:])
    tasks=[Thread(target=wrap,args=(j,)) for j in jobs]
    for t in tasks:t.start()
    for t in tasks:t.join()
    if failures:
        tell('story','script exception',errors=failures)
        raise RuntimeError(failures[0])
def weather_match(mode,arena='Gallows Bridges',storm=True):
    turns=mode=='Turn-Based'
    host,nina,ada=Player('host'),Player('nina',True),Player('ada',True)
    pages=host,nina,ada
    setup(*pages)
    party(host,((nina,'NinaMoonlight123',(667,375)),(ada,'Ada',(640,360))))
    sizes(ada,small); sizes(nina,medium);ada.click('station.hub.crafting')
    lobby(host,(host,nina));rules(host,mode,arena,storm)
    nina.shot('joined-rules')
    start(host,nina);watch(ada)
    begun=time.time()
    for p in pages:p.shot('begin')
    def play(p):
        passed=-1; seen=set(); reloaded=False; reacted=False; last=None; since=time.time()
        while time.time()-begun<650:
            e=labels(p)
            if e.get('done'):break
            if e.get('screen')=='screen.title':
                p.shot('left-the-match')
                trace(p,'exit')
                tell(p.name,'departed',previous=e,events=[s[:200] for s in p.ui()[2].splitlines() if any(k in s for k in ['toast','screen:','modal+','error ','phase:','turn:'])][-28:])
                p.problem('left before result')
                return
            if not e or e.get('c'):
                time.sleep(.45);continue
            age=e.get('a');stage=band(age)
            if last!=e.get('s'):last=e.get('s');since=time.time()
            if stage not in seen:
                seen.add(stage)
                tell(p.name,'entered '+stage,**e)
                p.shot('entered-'+stage)
            call=e.get('call')
            if call in WARN and call not in seen:
                seen.add(call);tell(p.name,'warned',**e);p.shot('warn-'+str(WARN.index(call)))
            if not storm:
                if 'ava' in str(call) and 'lava' not in seen:seen.add('lava');p.shot('lava')
                if e.get('full') and 'full' not in seen:seen.add('full');p.shot('full')
            if p==nina and storm and not reloaded and age!=None and age>=630 and not os.getenv('SKIP_RETURN'):
                reloaded=True
                trace(p,'prior');tell(p.name,'reloading',**e)
                reload(p,'reload',2300);sizes(p,medium)
                on(p,'match_hud',45,'returned');tell(p.name,'returns',**labels(p));continue
            if not os.getenv('SHELTER') and not reacted and p==host and stage in ('oil','ember') and (not turns or e.get('driver')=='human' and e.get('h')=='Action'):
                reacted=True
                p.film('react',ms=1550,every=180,do=dict(op='key',key='KeyD',hold_ms=360))
                p.shot('reacted')
            if turns and p!=ada and e.get('driver')=='human' and e.get('h')=='Action' and passed!=e['s'] and time.time()-since>1.45:
                passed=e['s']
                steps=['end_turn']
                if os.getenv('SHELTER'):
                    g=p.game();me=mine(p,g)
                    if me and not me.get('knocked_out'):
                        x,y=me['pos']
                        height=max(4,y-16-6*((e.get('r',1)-1)%5))
                        roof=[[max(x-29,4),height+5],[x,height],[min(x+29,g['map'][0]-4),height+5]]
                        steps=[{'cast_stroke':{'slot':2,'points':roof,'retreat':'stay'}}]
                reply=js(p,'window.__artificers_game.act('+json.dumps({'steps':steps})+')')
                if isinstance(reply,dict) and reply.get('error'):
                    tell(p.name,'passed instead',reason=reply.get('error'));js(p,"window.__artificers_game.act({steps:['end_turn']})")
                if passed<2:tell(p.name,'pass',reply=str(reply)[:100])
            if stage in ('oil','ember','highest') and stage+'-film' not in seen and (not turns or e.get('h') not in ('Action','TurnIntro')):
                seen.add(stage+'-film');p.film(stage,ms=3000,every=170)
            time.sleep(.24 if stage!='dry' else .58)
        tell(p.name,'finished play',seen=sorted(seen),seconds=round(time.time()-begun,1))
        summary(p,'result',storm)
    parallel(*[lambda p=p:play(p) for p in pages])
    if hasattr(host,'result') and hasattr(ada,'result'):
        if host.result!=ada.result:tell('story','watcher end comparison',player=host.result,watcher=ada.result)
        if (host.win,host.stats,host.stormrows)!=(ada.win,ada.stats,ada.stormrows):host.problem('watcher summary differs')
    def again(p):
        if over(p) and 'enabled' in p.nodes().get('btn.post.watch_replay',{}).get('flags',''):
            p.click('btn.post.watch_replay');replay(p,'again',True)
        else:tell(p.name,'replay unavailable',buttons=post(p).get('btn.post.watch_replay'))
    if over(host) and not os.getenv('QUICK'):
        parallel(lambda:replay_three(host),lambda:again(ada),lambda:again(nina))
    if os.getenv('QUICK'):
        time.sleep(12)
        for p in pages:
            h,u,full=p.look()
            if 'readout.post.winner' not in u:
                trace(p,'after')
                p.shot('after')
                tell(p.name,'after end',screen=h['screen'],events=[x[:150] for x in full.splitlines() if 'toast ' in x or 'screen:' in x or 'modal+' in x or 'modal-' in x][-20:])
                p.problem('lost summary after match')
    done(*pages)
