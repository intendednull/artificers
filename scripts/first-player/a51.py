"""Shared by the stories of v0.48.0. Every page writes down what the storm announces, who stands where with how much health, the hashes of the
match, and any text that still names the old mode."""
from a50 import *
TRAIL="""(() => { const T = window.__trail = {hash: {}, live: {}, says: [], people: [], old: [], end: null}; let last = '', k = 0; setInterval(() => { let s, g; try { s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); g = window.__artificers_game.state(); } catch (e) { return; } if (!s) return; k++;
if (k % 8 === 0) for (const [i, n] of Object.entries(s.nodes)) { const t = [n.label, n.value, n.error_text, n.tooltip && JSON.stringify(n.tooltip)].join(' '); if (/crown/i.test(t) && T.old.length < 40 && !T.old.some(o => o[0] === i)) T.old.push([i, t.slice(0, 200)]); }
if (!g?.running) return; if (g.hash) T.hash[g.hashes] = g.hash; if (g.live_hash) { const [a, b] = g.live_hash.split(':'); T.live[a] = b; } const say = s.nodes['hud.toast.callout']?.label ?? ''; if (say !== last) { last = say; if (say && T.says.length < 400) T.says.push([g.tick, g.round, g.storm_ticks, say]); }
if (g.outcome && !T.end) T.end = [g.tick, JSON.stringify(g.outcome)]; if (g.storm_ticks != null && k % 2 === 0 && T.people.length < 6000) { let o = window.__artificers_game.observe('brief'); if (typeof o === 'string') o = JSON.parse(o); if (o?.artificers) T.people.push([g.tick, g.storm_ticks, o.artificers.map(a => [a.id, a.pos[0], a.pos[1], a.hp]), g.lives]); } }, 90); })()"""
NOROOM="""(() => { const f = window.fetch; window.fetch = (u, ...a) => window.__noroom && /\\/api\\/rooms/.test(String(u?.url ?? u)) ? (window.__asked = (window.__asked || 0) + 1, Promise.reject(new TypeError('Failed to fetch'))) : f(u, ...a); const o = XMLHttpRequest.prototype.open; XMLHttpRequest.prototype.open = function (m, u, ...a) { if (window.__noroom && /\\/api\\/rooms/.test(String(u))) { window.__asked = (window.__asked || 0) + 1; u = 'http://127.0.0.1:59999/none'; } return o.call(this, m, u, ...a); }; })()"""
KEEP="""(() => { const K = window.__keep = {on: false, got: []}; let c, x; const go = () => { requestAnimationFrame(go); const s = document.getElementById('artificers'); if (!K.on || !s || K.got.length >= 70) return; if (!c) { c = document.createElement('canvas'); c.width = 640; c.height = 360; x = c.getContext('2d'); } x.drawImage(s, 0, 0, 640, 360); K.got.push([Math.round(performance.now()), c.toDataURL('image/jpeg', .75)]); }; setTimeout(() => requestAnimationFrame(go), 3000); })()"""
def ready51(*people):
    ready50(*people)
    for p in people: [p.send(op='eval',js=s,onload=True) for s in (TRAIL,NOROOM,KEEP)]
def trail(p): return js(p,'window.__trail') or {}
def rules(p,tag):
    """What the lobby says about the finale, closed and opened."""
    u=p.nodes(); line=(u.get('btn.lobby.toggle_rules') or {}).get('value'); style=(u.get('select.lobby.play_style') or {}).get('value'); m=(u.get('select.lobby.map') or {}).get('value'); p.shot('rules-'+tag)
    if 'select.lobby.sudden_death' not in u: p.click('btn.lobby.toggle_rules'); p.send(op='wait',ms=700)
    u=p.nodes(); sd=u.get('select.lobby.sudden_death') or {}; r=dict(line=line,style=style,map=m,finale=sd.get('value'),can_change='enabled' in sd.get('flags',''),round=(u.get('select.lobby.sd_round') or {}).get('value'),timer=(u.get('select.lobby.turn_timer') or {}).get('value')); p.shot('rules-open-'+tag); tell(p.name,'RULES '+tag,**r)
    'select.lobby.sudden_death' in u and p.click('btn.lobby.toggle_rules'); p.send(op='wait',ms=500); return r
def finale(p,tag,want):
    r=rules(p,tag); r['finale']==want or p.problem(f'{tag}: the finale is {r["finale"]}, not {want}'); return r
def agree(tag,*people):
    """The same hashes at the same moments, and the same end."""
    T={p.name:trail(p) for p in people}; names=list(T)
    for kind in ('hash','live'):
        for a in names[1:]:
            x,y=T[names[0]].get(kind,{}),T[a].get(kind,{}); both_=[k for k in x if k in y]; wrong=[k for k in both_ if x[k]!=y[k]]; tell('story',f'AGREE {tag} {kind}: {names[0]} and {a}',compared=len(both_),different=wrong[:5]); wrong and people[0].problem(f'{tag}: {names[0]} and {a} differ at {wrong[:3]}')
    for n,t in T.items(): tell(n,'STORM '+tag,says=t.get('says'),end=t.get('end'),old_name=t.get('old'),last=(t.get('people') or [None])[-1])
    json.dump(T,open(f'{OUT}/trail-{tag}.json','w')); return T
def done_turn(p):
    g=js(p,"(() => { const g = window.__artificers_game.state(); if (!g || g.phase !== 'Action' || g.driver !== 'human' || !(g.your_seats ?? []).includes(g.active_seat)) return null; let r = window.__artificers_game.act({steps: ['end_turn']}); return [g.turn, g.round, g.storm_ticks, typeof r === 'string' ? r.slice(0, 80) : JSON.stringify(r).slice(0, 80)]; })()"); return g
def lab(p):
    for _ in range(6):
        h,u,_x=p.look()
        if 'title' in h['screen'] and h['modals'] in ('none',''): return
        for b in ('btn.post.main_menu','btn.lobby.leave','btn.party.close','btn.create.cancel','btn.replay.exit','btn.hud.leave','btn.craft.cancel'):
            if b in u: p.click(b); break
        else: p.send(op='key',key='Escape')
        p.send(op='wait',ms=1200)
def frames(p,tag,do,ms=900):
    """Every frame from just before this on."""
    js(p,'(Object.assign(window.__keep,{on:true,got:[]}),1)'); do(); p.send(op='wait',ms=ms); js(p,'(window.__keep.on=false,1)'); g=js(p,'window.__keep.got') or []; d=f'{p.d}/frames/{tag}'; os.makedirs(d,exist_ok=True)
    for i,(t,u) in enumerate(g): open(f'{d}/{i:03d}-{t}.jpg','wb').write(base64.b64decode(u.split(',')[1]))
    tell(p.name,'KEPT '+tag,frames=len(g))
def film_ends(p,tag,limit,every=900):
    """Films while the storm picks the highest."""
    p.film(tag,limit,every)
