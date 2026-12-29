"""Shared by the stories of v0.46.0. Each page notes by itself who wears a crown, how many lives there are and what the lobby complains about."""
from a45 import *
MODE='Crown Hunt'
NOTE46="""(() => { const L = window.__lives = [], E = window.__lobby = []; let last = '', was = '';
setInterval(() => { let s; try { s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); } catch (e) { return; } const n = s?.nodes ?? {};
const cards = []; for (let i = 0; i < 8; i++) { const c = n[`hud.artificer.${i}.lives`]; if (c) cards.push([c.value === 'Out' ? 0 : [...(c.value ?? '')].length, !!c.selected]); }
const b = n['hud.banner.turn']?.value ?? null; const tick = window.__artificers_game?.state?.()?.tick; const k = JSON.stringify([cards, b?.replace(/[0-9]+/g, '#')]);
if ((cards.length || b) && k !== last && L.length < 3000) { last = k; L.push({t: Math.round(performance.now()), tick, cards, b}); }
const st = n['btn.lobby.start_match']; const w = JSON.stringify([st ? !!st.enabled : null, n['select.lobby.map']?.value ?? null, Object.entries(n).filter(([k]) => k.startsWith('err.')).map(([k, v]) => v.error_text ?? v.label ?? v.value)]);
if (st && w !== was && E.length < 2000) { was = w; E.push([Math.round(performance.now()), ...JSON.parse(w)]); } if (!st) was = ''; }, 40); })()"""
def note(p): p.send(op='eval',js=NOTE46,onload=True); p.send(op='eval',js=CLIP,onload=True); p.send(op='downloads')
def cards(p):
    n=p.nodes(); return [(n[f'hud.artificer.{i}.lives']['value'],'selected' in n[f'hud.artificer.{i}.lives']['flags']) for i in range(8) if f'hud.artificer.{i}.lives' in n]
def lives(p): return [len(v) if v!='Out' else 0 for v,_ in cards(p)]
def crown(p): return [i for i,(_,c) in enumerate(cards(p)) if c]
def names(p): n=p.nodes(); return [n[f'hud.artificer.{i}.hp']['label'] for i in range(8) if f'hud.artificer.{i}.hp' in n]
def history(p): return js(p,'window.__lives') or []
def taken(p):
    """Every change of hands this page saw."""
    out_=[]; h=[e for e in history(p) if e['cards']]
    for a,b in zip(h,h[1:]):
        up=[i for i,(x,y) in enumerate(zip(a['cards'],b['cards'])) if y[0]>x[0]]
        if up and len(a['cards'])==len(b['cards']): out_.append(dict(tick=b['tick'],to=up,before=[c[0] for c in a['cards']],after=[c[0] for c in b['cards']],crown_before=[i for i,c in enumerate(a['cards']) if c[1]],crown_after=[i for i,c in enumerate(b['cards']) if c[1]]))
    return out_
def lobby_words(p,tag):
    e=js(p,'window.__lobby') or []; js(p,'(window.__lobby.length=0,1)'); bad=[x for x in e if any('map' in str(w).lower() for w in x[3])]; early=[x for x in e if x[1] and not x[2]]
    tell(p.name,tag+': what the lobby said',changes=e[:12]); bad and p.problem(tag+': asks for a map '+str(bad[:2])); early and p.problem(tag+': Start Match without a map '+str(early[:2]))
def full(p,tag):
    n=p.nodes(); g=lambda k:((n.get(k) or {}).get('label','')+' | '+(n.get(k) or {}).get('value',''))
    tell(p.name,tag+': THE SUMMARY',winner=g('readout.post.winner'),highlight=g('badge.post.highlight'),stats=g('list.post.stats'),buttons={k:n[k]['label']+' '+n[k]['flags'] for k in n if k.startswith('btn.post')}); tell(p.name,tag+': THE CAST LOG',log=g('panel.post.cast_log')[:6000]); return g('panel.post.cast_log')
def over(p): return 'post_match' in p.look()[0]['modals']
def replays(p,tag,ways=('at once','file','code')):
    path,code=export(p,tag); ends=[]
    if 'at once' in ways: p.click('btn.post.watch_replay'); ends.append(watch_through(p,tag+' at once')); out(p)
    else: p.click('btn.post.main_menu'); p.until(lambda h,u:'title' in h['screen'],20)
    if path and 'file' in ways: ends.append(reopen_file(p,path,tag+' from the file')); out(p)
    if code and 'code' in ways: ends.append(reopen_code(p,code,tag+' from the code')); out(p)
    if len({str(e) for e in ends})>1: p.problem(tag+': the replays end differently: '+str(ends)[:300])
