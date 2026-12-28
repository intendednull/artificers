"""Shared by the stories of the browser update after v0.45.0."""
from hang import *
CLIP="""(() => { window.__copied = null; const c = navigator.clipboard || {}; const put = (t) => { window.__copied = String(t); return Promise.resolve(); };
try { Object.defineProperty(navigator, 'clipboard', {configurable: true, value: {writeText: put, readText: () => Promise.resolve(localStorage.getItem('__clip') || window.__copied || '')}}); } catch (e) {} })()"""
BOOK=('ball.explosive.size_up','ball.on_impact.gas.element-Acid','line.dig.range_up.range_up')
def state(p):
    g=p.game(); return dict(tick=g.get('tick'),outcome=g.get('outcome'),lives=g.get('lives'),people=[(a.get('hp'),tuple(a.get('pos') or ()),bool(a.get('knocked_out'))) for a in p.people(g)],hash=g.get('state_hash'))
def status(p): return ((p.nodes().get('readout.replay.status') or {}).get('label'),(p.nodes().get('readout.replay.status') or {}).get('value'))
def post(p): return {k:(d['label']+' | '+d['value']+' | '+d['flags'])[:700] for k,d in p.nodes().items() if 'post' in k}
def watch_through(p,tag,limit=150):
    """From start to finish, at four times the speed after a first look. Does it end where the match did?"""
    p.until(lambda h,u:'readout.replay.status' in u,20) or p.problem(tag+': no viewer opens'); first=status(p); p.shot(tag+'-opens'); p.send(op='wait',ms=2500); second=status(p); s2=state(p)
    if first[1]==second[1]: p.problem(tag+': the clock does not move')
    for _ in range(4):
        if '4' in ((p.nodes().get('btn.replay.speed') or {}).get('value') or ''): break
        p.click('btn.replay.speed')
    t=time.time(); half=False
    while time.time()-t<limit:
        s=status(p)[1] or ''
        if any(w in s for w in ('Verified','Finished','Incomplete','Different')): break
        if not half and time.time()-t>8: p.shot(tag+'-in-the-middle'); half=True
        p.send(op='wait',ms=400)
    else: p.problem(tag+': never reaches the end')
    end=status(p); p.shot(tag+'-the-end'); log=None
    if 'btn.replay.toggle_log' in p.nodes(): p.click('btn.replay.toggle_log'); p.send(op='wait',ms=600); log=(p.nodes().get('panel.replay.cast_log') or {}).get('value'); p.shot(tag+'-cast-log')
    tell(p.name,tag+': watched',first=first,later=second,end=end,seconds=round(time.time()-t),state_early=s2,state_end=state(p),log=(log or '')[-400:]); return end,log
def out(p):
    if 'btn.replay.exit' in p.nodes(): p.click('btn.replay.exit')
    p.until(lambda h,u:'title' in h['screen'],20) or p.problem('is not back in the Lab')
def export(p,tag):
    """The file and the code, from the summary."""
    if 'disabled' in (p.nodes().get('btn.post.export_replay') or {'flags':'disabled'})['flags']: return p.problem(tag+': Export is off') or (None,None)
    p.click('btn.post.export_replay'); p.send(op='wait',ms=1200); u=p.nodes(); tell(p.name,tag+': the share window',modals=p.look()[0]['modals'],nodes={k:(d['label']+' | '+d['value'])[:260] for k,d in u.items() if 'share' in k or 'toast' in k}); p.shot(tag+'-share')
    code=None
    if 'btn.share.copy' in u: p.click('btn.share.copy'); p.send(op='wait',ms=700); code=js(p,'window.__copied'); tell(p.name,tag+': copied',chars=len(code or ''),begins=(code or '')[:24],toast=[d['label'] for k,d in p.nodes().items() if 'toast' in k])
    p.click('btn.share.replay_file'); t=time.time(); f=None
    while time.time()-t<15 and not f: f=next((x for x in sorted(os.listdir(p.d+'/files')) if x.endswith('.artreplay')),None) if os.path.isdir(p.d+'/files') else None; time.sleep(.3)
    path=os.path.join(p.d,'files',f) if f else None; tell(p.name,tag+': the file',name=f,bytes=os.path.getsize(path) if path else None,head=open(path,'rb').read(6).hex() if path else None); f or p.problem(tag+': no file is saved'); 'btn.share.close' in p.nodes() and p.click('btn.share.close'); return path,code
def reopen_file(p,path,tag):
    p.click('station.hub.simulator','btn.title.replay_import'); p.send(op='wait',ms=700); p.shot(tag+'-import'); a=p.send(op='file',id='btn.import.replay_file',path=path,accept='.artreplay'); a.get('ok') or p.problem(tag+': '+str(a.get('error'))[:200]); return watch_through(p,tag)
def reopen_code(p,code,tag):
    p.click('station.hub.simulator','btn.title.replay_import'); p.send(op='wait',ms=700); js(p,'localStorage.setItem("__clip", window.__copied || "")'); p.click('btn.import.paste'); p.send(op='wait',ms=1200); u=p.nodes(); tell(p.name,tag+': pasted',chars=len((u.get('input.import.code') or {}).get('value') or ''),errors=[d['label'] for k,d in u.items() if k.startswith('err.')]); p.click('btn.import.confirm'); return watch_through(p,tag)
