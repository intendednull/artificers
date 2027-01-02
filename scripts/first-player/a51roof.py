"""The last phase of the storm with roofs: both paint stone over their own heads, again and again. What was above the one whom the sky picked?"""
from a51 import *
mara,theo=Player('host'),Player('theo'); ALL=(mara,theo); ready51(*ALL); do=step(mara)
ABOVE="""(() => { const A = window.__above = []; let was = -1; setInterval(() => { let g; try { g = window.__artificers_game.state(); } catch (e) { return; } const s = g?.storm_ticks; if (s == null || s < 2640 || A.length > 120) return; const slot = Math.floor(g.tick / 12); if (slot === was) return; was = slot;
let o = window.__artificers_game.observe('full'); if (typeof o === 'string') o = JSON.parse(o); const m = o.map, k = m.scale, out = []; for (const a of o.artificers) { const [x, y] = a.pos; let col = ''; for (let r = 3; r * k < y - 12; r++) col += m.rows[r][Math.min(m.rows[0].length - 1, Math.floor(x / k))]; out.push([a.id, x, y, a.hp, col, !!a.knocked_out]); } A.push([g.tick, s, out]); }, 40); })()"""
for p in ALL: p.send(op='eval',js=ABOVE,onload=True)
mara.send(op='reload',timeout_ms=60000); party(mara,((theo,'Theo',None),)); lobby(mara,ALL); choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.map','Gallows Bridges'); choose(mara,'select.lobby.sudden_death','Alchemical Storm'); start(*ALL); T=time.time()
def roof(p):
    g=p.game(); me=mine(p,g)
    if not me or me.get('knocked_out') or not me.get('hp'): return
    x,y=me['pos']; a=p.on_screen(g,(x-26,y-30)); b=p.on_screen(g,(x+26,y-30)); p.send(op='click',id='btn.hud.spell.1',force=True); p.send(op='drag',**{'from':[round(a[0]),round(a[1])],'to':[round(b[0]),round(b[1])],'steps':6,'step_ms':15})
def build(p):
    n=0
    while time.time()-T<300 and not over(p):
        s=p.game().get('storm_ticks')
        if s is None or s<2300: time.sleep(.4); continue
        roof(p); n+=1; n in (2,4) and p.shot(f'roof-{n}')
    tell(p.name,'painted roofs',times=n)
both((do,build,mara),(do,build,theo)); [p.until(lambda h,u:'post_match' in h['modals'],60) for p in ALL]; time.sleep(1)
A=js(mara,'window.__above') or []; json.dump(A,open(OUT+'/above.json','w')); S='#BCdnw:'; hits=[]
for (t,s,x),(t2,s2,y) in zip(A,A[1:]):
    hp={a[0]:a[3] for a in y}
    for a in x:
        if s2>=2700 and a[3]-hp.get(a[0],0)>=23: top=min(x,key=lambda q:q[2]); hits.append(dict(tick=t2,who=a[0],lost=a[3]-hp.get(a[0],0),y=a[2],highest=top[0],above=a[4],roof=any(c in S for c in a[4])))
tell('story','STRUCK',strikes=hits,under_a_roof=sum(h['roof'] for h in hits)); do(agree,'roof',*ALL); do(result,*ALL); done(*ALL)
