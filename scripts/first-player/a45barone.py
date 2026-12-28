"""The phone's top bar while down, while choosing, with a place chosen and while catching up. The page notes every change of the bar itself."""
from a45 import *
A,B=(667,375,44),(640,360,59)
if os.environ.get('BAR45')=='swap': A,B=B,A
NOTE="""(() => { const W = window.__bar = []; let last = '', told = false;
const KEYS = /^(hud\\.banner|hud\\.timer|hud\\.round|hud\\.wind|hud\\.net|btn\\.hud\\.pause|btn\\.feedback|btn\\.hud\\.leave|hud\\.toast|toast)/;
setInterval(() => { const ui = window.__artificers_ui; if (!ui) return; let s; try { if (!told) { const c = +(localStorage.getItem('__cut') || 0); ui.cmd({safe_area: {top: 0, right: c, bottom: c ? 21 : 0, left: c}}); told = true; } s = ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); } catch (e) { return; }
const n = {}; for (const [k, v] of Object.entries(s?.nodes ?? {})) if (KEYS.test(k) && v.bounds) n[k] = [v.value ?? v.label ?? '', v.bounds];
const g = window.__artificers_game?.state?.(); const key = JSON.stringify([s.screen, n]); if (key !== last && W.length < 4000) { last = key; W.push({t: Math.round(performance.now()), tick: g?.tick, w: innerWidth, h: innerHeight, cut: +(localStorage.getItem('__cut') || 0), screen: s.screen, n}); } }, 80); })()"""
mara,nina=Player('host'),Player('nina',touch=True); mara.H=720; BAD=set(); SEEN={}
def rect(b): return [b['x'],b['y'],b.get('w',b.get('width')),b.get('h',b.get('height'))] if isinstance(b,dict) else b
def size(z): js(nina,f'localStorage.setItem("__cut","{z[2]}")'); nina.send(op='viewport',w=z[0],h=z[1]); nina.send(op='cutouts',side=z[2],bottom=21 if z[2] else 0); nina.H=z[1]; nina.send(op='wait',ms=400); js(nina,'(window.__bar.length=0,1)')
def judge(tag):
    """Every state of the bar since the last time: inside the free part, one line, over nothing."""
    log=js(nina,'window.__bar') or []; words={}
    for e in log:
        n={k:(v[0],rect(v[1])) for k,v in e['n'].items()}; b=n.get('hud.banner.turn')
        if not b or 'match_hud' not in str(e['screen']): continue
        kind=''.join(c for c in b[0] if not c.isdigit()); bad=[]; T=[(k,r) for k,(_,r) in n.items() if r[1]<60 and not k.startswith(('toast','hud.toast'))]
        for i,(k,(x,y,w,h)) in enumerate(T):
            if x<e['cut']-1 or x+w>e['w']-e['cut']+1: bad.append(f'{k} outside {[x,y,w,h]}')
            for j,(X,Y,W,H) in T[:i]:
                if x<X+W-1 and X<x+w-1 and y<Y+H-1 and Y<y+h-1: bad.append(f'{k} over {j}')
        rows={round(r[1]) for k,r in T if k in ('hud.banner.turn','hud.timer.turn','hud.round.counter','hud.wind.vane')}
        if b[1][3]>22 or len(rows)>1: bad.append(f'more than one line {b[1]} {rows}')
        q=words.setdefault(kind,dict(times=0,example=b[0],widest=[],parts=[],sizes=[],bad=[])); q['times']+=1
        if not q['widest'] or b[1][2]>q['widest'][2]: q['widest']=b[1]; q['example']=b[0]; q['parts']=[f'{k} {v[0]} {v[1]}' for k,v in n.items() if k.startswith(('hud','btn'))]
        z=f"{e['w']}x{e['h']}/{e['cut']}"; z in q['sizes'] or q['sizes'].append(z)
        for m in bad:
            if m not in q['bad'] and len(q['bad'])<4: q['bad'].append(m)
    for k,q in words.items(): SEEN.setdefault(k,set()).update(q['sizes']); q['bad'] and nina.problem(f'{tag}: {k}: {q["bad"]}'[:300])
    tell('nina','THE BAR '+tag,noted=len(log),states=words); js(nina,'(window.__bar.length=0,1)'); return words
def tick(): return nina.game().get('tick')
def down(z,tag,choice):
    size(z); t=time.time(); a=nina.send(op='knock_out',ms=70000,timeout_ms=90000)
    if not a.get('ok'): nina.problem(tag+': is not knocked out '+str(a.get('error'))[:200]); return
    tell('nina',tag+': down',after_s=round(time.time()-t,1),tick=tick())
    if choice:
        for _ in range(60):   # wait for "tap to choose", then tap
            if 'to choose' in str(js(nina,'window.__artificers_ui.snapshot().nodes?.["hud.banner.turn"]?.value ?? ""')): break
            time.sleep(.05)
    nina.film(tag,9500 if not choice else 7000,350,dict(op='choose_place') if choice else None)
    judge(tag)
def reload_(z,tag):
    size(z); before=tick(); tell('nina',tag+': reloads',tick=before,trial_s=round((before or 0)/60)); a=nina.send(op='film_loading',reload=True,name=tag,ms=6000,timeout_ms=90000); a.get('ok') or nina.problem(tag+': '+str(a.get('error'))[:200])
    nina.until(lambda h,u:'match_hud' in h['screen'],25) or nina.problem(tag+': IS NOT BACK IN THE TRIAL')
    w=judge(tag); any('atching up' in k for k in w) or nina.problem(tag+': no "Catching up" noted'); h,u,_=nina.look(); tell('nina',tag+': afterwards',screen=h['screen'],tick=tick(),host_tick=mara.game().get('tick'),toasts=[d['label'] for k,d in u.items() if 'toast' in k]); nina.shot(tag+'-back')
nina.send(op='eval',js=NOTE,onload=True)
room(mara,((nina,'Nina',A[:2]),),()); begin(mara,(mara,nina),'Gallows Bridges',live=True)
down(A,'idle-'+str(A[0]),False); reload_(A,'reload-'+str(A[0])); down(B,'choice-'+str(B[0]),True); reload_(B,'reload-'+str(B[0])); down(A,'choice-'+str(A[0]),True)
tell('story','STATES SEEN',**{k.strip().replace(' ','_'):sorted(v) for k,v in SEEN.items()}); done(mara,nina)
