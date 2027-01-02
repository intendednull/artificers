"""Shared by the stories of one browser with several tabs: `theo` is another tab of Mara's browser, `ada` another of Nina's."""
from a52 import *
SEE="""(() => { const s = window.__artificers_ui?.snapshot?.(), g = window.__artificers_game?.state?.(); if (!s) return null; const t = Object.entries(s.nodes).filter(([k]) => /^(toast|err|overlay)/.test(k)).map(([k, n]) => [n.label, n.value, n.error_text].filter(Boolean).join(' | '));
return {screen: s.active_screen.replace('screen.', ''), modals: (s.open_modals ?? []).map(m => m.replace('modal.', '')), says: t, bar: s.nodes['hud.banner.turn']?.value ?? null, seats: g?.running ? g.your_seats : null, tick: g?.tick, hashes: g?.hashes, back: g?.catching_up, out: !!g?.outcome, hidden: document.hidden}; })()"""
def sees(p): return js(p,SEE) or {}
def tab(p,path='/',tag='',seconds=7):
    """Opens this tab, and writes down everything it says in the first seconds."""
    t=time.time(); p.send(op='open',path=path,timeout_ms=90000); line=[]; first=True
    while time.time()-t<60:
        s=sees(p); k=json.dumps({a:b for a,b in s.items() if a not in('tick','hashes')},ensure_ascii=False)
        if not line or line[-1][1]!=k: line.append((round(time.time()-t,1),k)); len(line)<5 and p.shot(f'{tag}-{len(line)}')
        if first: t0=time.time(); first=False
        if time.time()-t0>seconds: break
        time.sleep(.15)
    offers={k:d['label'] for k,d in p.nodes().items() if k.startswith(('btn.','station.')) and 'disabled' not in d['flags']}; tell(p.name,'OPENS '+tag,line=line[:9],offers=offers); return sees(p)
def sits(p): s=sees(p); return bool(s.get('seats')) and 'Watching' not in (s.get('bar') or '') and s['screen']=='match_hud'
def front(p,tag): p.send(op='front'); p.send(op='wait',ms=700); s=sees(p); p.shot(tag); tell(p.name,'IN FRONT '+tag,**s); return s
def must(p,yes,tag):
    r=p.until(lambda h,u:sits(p)==yes,25) if yes else True; ok=sits(p)==yes; tell(p.name,f'{tag}: sits in the match',it=sits(p),should=yes); ok or p.problem(f'{tag}: {"is not" if yes else "is"} in the seat'); return ok
def portal(p,tag):
    """What somebody finds who looks for a way back."""
    lab(p); p.click('station.hub.simulator'); p.send(op='wait',ms=700); u=p.nodes(); tell(p.name,'THE PORTAL '+tag,offers={k:(d['label'],d['value'],d['flags']) for k,d in u.items() if k.startswith(('btn.','panel.','badge.','toast'))}); p.shot('portal-'+tag); return u
def same(a,b,tag):
    """The same world on both sides: wait for hashes that both have."""
    time.sleep(1); agree(tag,a,b)
