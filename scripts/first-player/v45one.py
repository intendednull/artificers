"""One page alone: a duel in the Foundry against the Easy Bot, the bell cut in the first turn, everything recorded."""
from hang import *
import longtasks
WAY=os.environ.get('WAY45','plain'); ROUND=int(os.environ.get('ROUND45','0')); MAP=os.environ.get('MAP45') or 'The Belltower Foundry'; mara=Player('host'); mara.H=720; mara.look()
QUERY={'nojuice':'?juice=0','nofx':'?fx=0','nolight':'?light=0'}.get(WAY,'')
if WAY=='nosound': mara.send(op='eval',onload=True,js='delete window.AudioContext; delete window.webkitAudioContext; window.AudioContext = undefined; window.webkitAudioContext = undefined;')
GL="""(() => { const P = WebGL2RenderingContext.prototype, now = () => performance.now(); const log = window.__gl = {programs: [], slow: [], seen: [[0, document.visibilityState]], pictures: []}; document.addEventListener('visibilitychange', () => log.seen.push([Math.round(now()), document.visibilityState])); const beat = (t) => { if (log.pictures.length < 240) log.pictures.push(Math.round(t)); requestAnimationFrame(beat); }; requestAnimationFrame(beat); const src = new WeakMap(), prog = new WeakMap(); let cur = null;
const wrap = (n, f) => { const o = P[n]; if (o) P[n] = function (...a) { const t = now(); const r = o.apply(this, a); f.call(this, a, now() - t, t, r); return r; }; };
const slow = (n, d, t) => { if (d > 25 && log.slow.length < 400) log.slow.push([n, Math.round(t), Math.round(d), cur ? cur.id : null]); };
wrap('shaderSource', (a) => { src.set(a[0], String(a[1])); });
wrap('attachShader', (a) => { let p = prog.get(a[0]); if (!p) { p = {id: log.programs.length, name: '', chars: 0, linked: null, link_ms: 0, asked_ms: 0, first_draw: null, first_draw_ms: 0, draws: 0, first30: 0}; prog.set(a[0], p); log.programs.push(p); }
  const s = src.get(a[1]) || ''; p.chars += s.length; for (const w of ['Gas', 'Emit', 'Blur', 'Post', 'Cell', 'Ui', 'Sprite', 'gradient', 'Border', 'Shadow']) if (new RegExp('(struct|_)' + '[ _]?' + w).test(s) || s.includes(w + 'Params') || s.includes(w + 'Material')) if (!p.name.includes(w)) p.name += w + ' '; });
wrap('compileShader', (a, d, t) => slow('compileShader', d, t));
wrap('linkProgram', (a, d, t) => { const p = prog.get(a[0]); if (p) { p.linked = Math.round(t); p.link_ms = Math.round(d); } slow('linkProgram ' + (p ? p.id : '?'), d, t); });
for (const n of ['getProgramParameter', 'getProgramInfoLog', 'getUniformLocation', 'getUniformBlockIndex', 'getActiveUniform']) wrap(n, (a, d, t) => { const p = prog.get(a[0]); if (p) p.asked_ms = Math.round((p.asked_ms + d) * 10) / 10; slow(n + ' ' + (p ? p.id : '?'), d, t); });
wrap('getShaderParameter', (a, d, t) => slow('getShaderParameter', d, t));
wrap('useProgram', (a, d, t) => { cur = a[0] ? prog.get(a[0]) : null; slow('useProgram', d, t); });
for (const n of ['drawElements', 'drawArrays', 'drawElementsInstanced', 'drawArraysInstanced', 'drawRangeElements']) wrap(n, (a, d, t) => { if (cur) { if (cur.first_draw === null) { cur.first_draw = Math.round(t); cur.first_draw_ms = Math.round(d); } cur.draws++; if (cur.name.includes('Gas')) { const c = cur, dt = c.last === undefined ? 0 : t - c.last; c.starts = c.starts || []; if (dt > 2500) c.starts.push([Math.round(t)]); else if (c.starts.length && c.starts[c.starts.length - 1].length < 6) c.starts[c.starts.length - 1].push(Math.round(dt)); c.last = t; } if (cur.name.includes('Gas') && (cur.when = cur.when || []).length < 45) cur.when.push(Math.round(t)); } slow(n, d, t); });
for (const n of ['texImage2D', 'texSubImage2D', 'texStorage2D', 'bufferData', 'bufferSubData', 'readPixels', 'clientWaitSync', 'getSyncParameter', 'finish', 'flush', 'blitFramebuffer', 'clear', 'getError', 'checkFramebufferStatus', 'getParameter']) wrap(n, (a, d, t) => slow(n, d, t));
})()"""
mara.send(op='eval',onload=True,js=GL)
def loading():
    """The gaps between the page's pictures while it loads, and those around the first draws of the mist."""
    g=js(mara,'window.__gl') or {}; t=g.get('pictures',[]); gaps=sorted(((b-a,a) for a,b in zip(t,t[1:])),reverse=True)[:5]; m=next((p for p in g.get('programs',[]) if 'Gas' in p['name']),{}); w=m.get('when',[])
    tell('host',f'{WAY}: loading, round {ROUND}',filmed=ROUND in (0,1),first_picture=t[0] if t else None,first_draw=min((p['first_draw'] for p in g.get('programs',[]) if p['first_draw'] is not None),default=None),mist_linked=m.get('linked'),mist_first_draw=w[0] if w else None,longest_gaps=[[d,a] for d,a in gaps],warm_up_gaps=sorted((b-a for a,b in zip(w,w[1:])),reverse=True)[:4],warm_up_ends=w[28] if len(w)>28 else None)
def first_mist():
    m=next((p for p in (js(mara,'window.__gl') or {}).get('programs',[]) if 'Gas' in p['name']),{}); w=m.get('when',[]); k=next((i for i,(a,b) in enumerate(zip(w,w[1:])) if b-a>2500),None)
    tell('host',f'{WAY}: THE FIRST REAL MIST, round {ROUND}',next_gaps=[b-a for a,b in zip(w[(k if k is not None else 99)+1:],w[(k if k is not None else 99)+2:])][:8],draws=m.get('draws'))
def shaders(what,since=0):
    """Which programs were compiled and drawn when, and which calls took long. Times are the page's own clock."""
    g=js(mara,'window.__gl') or {}; P=g.get('programs',[]); tell('host',f'{WAY}: shaders {what}',at=round(now(mara) or 0),programs=len(P),visible=g.get('seen'),first_draw_of_anything=min((p['first_draw'] for p in P if p['first_draw'] is not None),default=None),pictures_before_the_mist=sum(1 for t in g.get('pictures',[]) if t<min((p['first_draw'] for p in P if 'Gas' in p['name'] and p['first_draw'] is not None),default=0)),mist=[p for p in P if 'Gas' in p['name']],late=[p for p in P if (p['linked'] or 0)>=since or (p['first_draw'] or 0)>=since][:14] if since else None,slow=[x for x in g.get('slow',[]) if x[1]>=since][-30:])
CUTS=['brush-Stone.dig'+'.range_up'*12,('gas' if WAY.startswith('mist') or WAY=='twomaps' else 'ball.on_impact.gas'),'ball.explosive.size_up.size_up']; own_book(mara,CUTS)
mara.send(op='film_loading',path='/'+QUERY,ms=4000,timeout_ms=120000) if ROUND in (0,1) else (mara.send(op='open',path='/'+QUERY),mara.send(op='wait',ms=4000)); loading(); tell('host','DRAWS WITH',renderer=js(mara,"(() => { const g = document.createElement('canvas').getContext('webgl2'); const e = g && g.getExtension('WEBGL_debug_renderer_info'); return g ? g.getParameter(e ? e.UNMASKED_RENDERER_WEBGL : g.RENDERER) : 'no webgl2'; })()")); shaders('in the Lab'); mara.shot('lab'); mara.click('station.hub.simulator','btn.title.quick_duel'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); choose(mara,'select.lobby.map',MAP.split('|')[0]); start(mara); js(mara,FRAMES); mara.send(op='wait',ms=3000); shaders('when the match has begun')
def stroke(p,a,b):
    p.send(op='click',id='btn.hud.spell.0'); q=None
    for k in range(6):
        n=at(p,a); steady=q and math.dist(n,q)<2; q=n; p.send(op='hover',x=round(q[0]),y=round(q[1])); p.send(op='wait',ms=350)
        if steady: break
    g=p.game(); u,v=at(p,a,g),at(p,b,g); return dict(op='drag',**{'from':[round(u[0]),round(u[1])],'to':[round(v[0]),round(v[1])],'steps':10,'step_ms':35,'hold_end_ms':60})
CATS=['devtools.timeline','disabled-by-default-devtools.timeline','v8','v8.wasm','disabled-by-default-v8.cpu_profiler','disabled-by-default-v8.gc','gpu','disabled-by-default-gpu.service','cc','viz','audio','toplevel']
def recorded(what,do,seconds=9):
    ROUND or mara.send(op='trace_start',categories=CATS); a=now(mara); mara.send(**do); time.sleep(seconds); f=js(mara,f'window.__frames.filter(t => t >= {a}-300 && t <= {a}+{seconds*1000})') or []; ROUND or mara.send(op='trace_stop',name=what.replace(' ','-'),timeout_ms=120000)
    d=[(round(y-x),round(x-a)) for x,y in zip(f,f[1:])]; s=heard(mara); tell('host',f'{WAY}: {what}',worst_ms=max((x[0] for x in d),default=None),stalls_ms_at=[x for x in d if x[0]>200],middle_ms=sorted(x[0] for x in d)[len(d)//2] if d else None,sounds={k:v for k,v in ((s or {}).get('counts') or {}).items() if k in ('foundry_bell','support_creak','gunpowder')} if isinstance(s,dict) else str(s)[:80])
    shaders('after '+what,since=a-500)
    if ROUND: return first_mist()
    try:
        r=longtasks.report(f'{mara.d}/{what.replace(" ","-")}.json.gz')
        for o in r['stops'][:24]: tell('host',f'{WAY}: {what}: a long stop',**o)
        tell('host',f'{WAY}: {what}: sampler',top=r['sampler'],gc=r['gc_over_30ms'])
    except Exception as e: tell('host','cannot read the trace: '+repr(e)[:200])
mara.my_turn(60) or mara.problem('no turn')
if WAY=='twomaps':   # one page, one match after another: does the first mist stop again on another map?
    MAPS=MAP.split('|')
    for k,m in enumerate(MAPS):
        me=mine(mara)['pos']; mara.until(lambda h,u:(u.get('btn.hud.spell.1') or {}).get('value')=='ready',30); do=shoot(mara,1,(me[0]+70,me[1]-30)); do and mara.send(**do); time.sleep(7); mara.shot(f'mist-{k+1}')
        p=next((q for q in (js(mara,'window.__gl') or {}).get('programs',[]) if 'Gas' in q['name']),{}); tell('host',f'TWO MAPS {k+1}: {m}',version=os.environ.get('VERSION45'),size=(mara.game().get('respawn') or {}).get('map'),mists=p.get('starts'),draws=p.get('draws'))
        if k+1<len(MAPS):
            mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=600); 'btn.forfeit.confirm' in mara.nodes() and mara.click('btn.forfeit.confirm'); mara.until(lambda h,u:'post_match' in h['modals'],40); mara.click('btn.post.main_menu'); mara.until(lambda h,u:'title' in h['screen'],20)
            mara.click('station.hub.simulator','btn.title.quick_duel'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); choose(mara,'select.lobby.map',MAPS[k+1]); start(mara); mara.my_turn(60) or mara.problem('no turn')
    done(mara); sys.exit()
if WAY.startswith('mist'):
    me=mine(mara)['pos']; recorded('the first mist',shoot(mara,1,(me[0]+70,me[1]-30)) or dict(op='wait',ms=50)); mara.shot('after-the-first-mist'); tell('host','ON THE MAP '+MAP,size=(mara.game().get('respawn') or {}).get('map')); WAY=='mistonly' and (done(mara),sys.exit()); mara.my_turn(90)
mara.until(lambda h,u:(u.get('btn.hud.spell.0') or {}).get('value')=='ready',30); recorded('the first fall',stroke(mara,(374,128),(396,128))); mara.shot('after-the-fall')
mara.my_turn(90); me=(mine(mara) or {}).get('pos'); me and WAY!='mistfirst' and recorded('a mist after the fall',shoot(mara,1,(me[0]-60,me[1]-20)) or dict(op='wait',ms=50)); done(mara)
