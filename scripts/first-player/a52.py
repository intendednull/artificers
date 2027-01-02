"""Shared by the stories of the browser update after v0.48.0. Every page writes down which buttons go dead and for how long, where the
summary's buttons stand, when each turn begins and ends, and who goes down in whose turn."""
from a51 import *
import re
DEAD="""(() => { const D = window.__dead = [], F = window.__foot = [], off = {}; let prev = {}, where = '', foot = ''; setInterval(() => { let s; try { s = window.__artificers_ui.snapshot(); } catch (e) { return; } if (!s) return; const now = performance.now(), w = s.active_screen + (s.open_modals ?? []).join(), n = s.nodes;
for (const [k, b] of Object.entries(n)) { if (!k.startsWith('btn.')) continue; const a = prev[k]; if (w === where && a && a.on && !b.enabled && !off[k]) off[k] = {id: k, at: Math.round(now), was: a.l, now: b.label, where: w}; if (off[k] && (b.enabled || w !== where)) { const e = off[k]; delete off[k]; e.ms = Math.round(now - e.at); e.label = b.label; if (D.length < 500) D.push(e); } }
for (const k of Object.keys(off)) if (!n[k]) delete off[k]; prev = Object.fromEntries(Object.entries(n).filter(([k]) => k.startsWith('btn.')).map(([k, b]) => [k, {on: b.enabled, l: b.label}])); where = w;
if (w.includes('post_match')) { const f = JSON.stringify(Object.entries(n).filter(([k, b]) => k.startsWith('btn.post') && b.bounds).map(([k, b]) => [k, b.label, ...[b.bounds.x, b.bounds.y, b.bounds.w, b.bounds.h].map(Math.round)])); if (f !== foot && F.length < 300) { foot = f; F.push([Date.now(), innerWidth, innerHeight, n['readout.post.winner']?.value ?? null, JSON.parse(f)]); } } }, 30); })()"""
DOWN="""(() => { const K = window.__down_ = [], T = window.__turns = []; let hp = {}, last = ''; setInterval(() => { let g, o; try { g = window.__artificers_game.state(); if (!g?.running) { hp = {}; return; } o = window.__artificers_game.observe('brief'); if (typeof o === 'string') o = JSON.parse(o); } catch (e) { return; }
const k = [g.turn, g.phase, g.active_seat].join(); if (k !== last && T.length < 4000) { last = k; T.push([Date.now(), g.tick, g.turn, g.phase, g.active_seat, g.ticks_left, g.driver]); } else if (T.length) T[T.length - 1][5] = g.ticks_left;
if (g.catching_up) return; const all = Object.fromEntries((o?.artificers ?? []).map(a => [+String(a.id).slice(1) - 1, a])); for (const i of Object.keys(hp)) if (hp[i] > 0 && !(all[i]?.hp > 0) && K.length < 200) K.push({tick: g.tick, who: +i, turn_of: g.active_wizard, phase: g.phase, storm: g.storm_ticks ?? null, round: g.round, had: hp[i]}); hp = Object.fromEntries(Object.entries(all).map(([i, a]) => [i, a.hp])); }, 60); })()"""
AUTO="""(() => { let done = -1; setInterval(() => { if (!window.__auto) return; let g; try { g = window.__artificers_game.state(); } catch (e) { return; } if (!g?.running || g.phase !== 'Action' || g.driver !== 'human' || !(g.your_seats ?? []).includes(g.active_seat) || g.turn === done) return; done = g.turn;
window.__artificers_game.act({steps: [window.__auto === 'pass' ? 'end_turn' : {cast: {slot: (g.turn * 3) % 7, aim_deg: 35 + (g.turn * 37) % 110, power: 0.75, retreat: 'stay'}}]}); }, 60); })()"""
def ready52(*people):
    ready51(*people)
    for p in people: [p.send(op='eval',js=s,onload=True) for s in (DEAD,DOWN,AUTO)]
def auto(p,how): js(p,f'(window.__auto={json.dumps(how)},1)')
def dead(p,tag):
    """Buttons that went dead under a person's eyes, without a change of window."""
    d=js(p,'window.__dead.splice(0)') or []; tell(p.name,'DEAD BUTTONS '+tag,n=len(d),which=[(e['id'],e['was'],e['now'],e['ms']) for e in d][:60]); return d
def foot(p,tag):
    f=js(p,'window.__foot.splice(0)') or []; line=[]
    for at,W,H,w,b in f:
        if W and b: line.append(dict(at=at-f[0][0],size=[W,H],winner=w,buttons=b))
    tell(p.name,'FOOTER '+tag,line=line[:12]); return line
def press(p,i,tag,**k):
    """A finger on a button while it becomes another one. What the page did then."""
    a=p.send(op='press_as_it_changes',id=i,timeout_ms=60000,**k); r=json.load(open(p.d+'/eval.json')) if a.get('ok') else {'line':[]}
    if not a.get('ok'): p.problem(f'{tag}: {a.get("error","")[:200]}')
    tell(p.name,'UNDER THE FINGER '+tag,line=[[e['ms'],e.get('what'),e['label'],e['on'],e['w'] if e['w']!=e['label'] else None,e['screen'].split('.')[-1],e['modals']] for e in r['line']][:24]); p.shot('pressed-'+tag); return r['line']
ROW=re.compile(r'^(.*?): (\d+) damage(?: \((\d+) indirect\))?(?: · (\d+) self-damage)?(?: · (\d+) KOs?)?')
def scores(p):
    t=(p.nodes().get('list.post.stats') or {}).get('value') or ''; full=js(p,"window.__artificers_ui.snapshot().nodes['list.post.stats']?.value") or t; out={}
    for l in re.split(r'[\n;]',full):
        m=ROW.match(l.strip())
        if m: out[m[1]]=dict(damage=int(m[2]),indirect=int(m[3] or 0),own=int(m[4] or 0),kos=int(m[5] or 0))
    return full,out
def logged(text):
    """Knockouts by caster, as the lines say."""
    n={}
    for l in (text or '').split('\n'):
        q=l.split(' · '); k=re.search(r'(\d+) KO\b',l)
        if k and len(q)>2: n[q[1]]=n.get(q[1],0)+int(k[1])
    return n
def weigh(p,tag,silent=()):
    """The summary against its own cast log."""
    full,S=scores(p); n=js(p,"(() => { const n = window.__artificers_ui.snapshot().nodes; return {log: n['panel.post.cast_log'], high: n['badge.post.highlight']?.label, why: n['readout.post.why']?.value, winner: n['readout.post.winner']?.value}; })()") or {}; L=n.get('log') or {}; text=L.get('value') or ''; K=logged(text); tip=json.dumps(L.get('tooltip') or L.get('tip') or ''); downs=js(p,'window.__down_.splice(0)') or []
    swift='Swift spell has no line' in tip; real={k:v['kos'] for k,v in S.items() if v['kos']}; lines={k:v for k,v in K.items() if k in S}; missing=sum(real.values())-sum(lines.values())
    tell(p.name,'SUMMARY '+tag,winner=n.get('winner'),why=n.get('why'),high=n.get('high'),rows=full,title=L.get('label'),kos_rows=real,kos_lines=K,swift=swift,tip_seen=len(tip)>10,downs=downs,lines_with_ko=[l for l in text.split('\n') if ' KO' in l],last=text.split('\n')[-4:]); p.shot('summary-'+tag)
    if missing==0 and real!=lines: p.problem(f'{tag}: knockouts in the rows {real}, on the lines {lines}')
    if missing<0: p.problem(f'{tag}: more knockouts on the lines than in the rows {real} {lines}')
    if (missing>0)!=swift: p.problem(f'{tag}: {missing} knockouts without a line, and the sentence about Swift spells is {"there" if swift else "missing"}')
    for a in silent:
        r=S.get(a) or next((v for k,v in S.items() if k.startswith(a)),None)
        if r is None: p.problem(f'{tag}: no row for {a}')
        elif r['damage'] or r['kos']: p.problem(f'{tag}: {a} never cast and has {r}')
        elif r['own']: tell(p.name,f'LOOK {tag}: {a} never cast and has self-damage',row=r)
        if r and a in (n.get('high') or ''): p.problem(f'{tag}: {a} never cast and is named: {n.get("high")}')
    json.dump(dict(tag=tag,log=text,rows=full,node=L,downs=downs),open(f'{p.d}/summary-{tag}.json','w')); return S,text
def replayed(p,tag,text):
    """The replay's own log at its end."""
    p.click('btn.post.watch_replay'); end,_=watch_through(p,'replay-'+tag,240); log=js(p,"window.__artificers_ui.snapshot().nodes['panel.replay.cast_log']?.value") or ''; tip=json.dumps(js(p,"window.__artificers_ui.snapshot().nodes['panel.replay.cast_log']") or {}); a,b=text.split('\n'),[l for l in log.split('\n') if l]; odd=[l for l in b if l not in a]
    tell(p.name,'REPLAY '+tag,end=end,lines=len(b),summary_lines=len(a),odd=odd[:5],kos=logged(log),kos_of_these=logged('\n'.join(a[-len(b):])),swift='no line here' in tip); 'Verified' in str(end) or p.problem(f'{tag}: the replay ends {end}'); odd and p.problem(f'{tag}: the replay has other lines: {odd[:2]}'); p.shot('replay-log-'+tag); out(p)
