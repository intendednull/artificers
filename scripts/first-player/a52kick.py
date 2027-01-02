"""Kick in the lobby on the final commit: three bots out of one row at the pace of a quick hand, on a desk and a phone; and a player who leaves under the host's finger costs nobody else the seat."""
from a52 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True); ALL=(mara,nina,ada); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(nina,'Nina','/',(800,360)); first_visit(ada,'Ada','/',(568,320))
def who(p): return [d['label'] for k,d in sorted(p.nodes().items()) if 'btn.lobby.team.' in k]
def room(boss,others,tag):
    for p in ALL: lab(p)
    boss.click('station.hub.simulator','btn.title.create_room'); boss.send(op='wait',ms=600); boss.click('btn.create.confirm'); boss.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); c=boss.nodes()['badge.lobby.room_code']['value']
    for p in others: join_window(p,c); p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('cannot join')
    for n in range(2):
        for _ in range(3): boss.click('btn.lobby.add_bot'); boss.send(op='wait',ms=900)
        a=who(boss); boss.send(op='rapid',id='btn.lobby.kick.3',watch='btn.lobby.team.3',times=3,timeout_ms=30000); line=json.load(open(boss.d+'/eval.json')); b=who(boss); tell(boss.name,f'KICK three bots, each at once {tag}',line=line,before=a,after=b); boss.shot(f'{tag}-{n}'); lost=[e for e in line if e['gone_after'] is None or not e['on']]; (len(a)==6 and b==a[:3] and not lost) or boss.problem(f'{tag}: {len(a)-len(b)} of 3 gone, presses that did nothing or met a button that was off: {lost}')
        while len(who(boss))>3: boss.click(f'btn.lobby.kick.{len(who(boss))-1}'); boss.send(op='wait',ms=1700)
    for how,k in (('held',dict(held=True,after=200)),('clicked',dict(taps=[0],look=1500))):
        time.sleep(2); a=who(boss)
        def go(): time.sleep(2.5); others[0].click('btn.lobby.leave')
        both((go,),(do,lambda:press(boss,'btn.lobby.kick.1',f'{tag}-{how}',watch='btn.lobby.team.1',**k))); time.sleep(1.5); b=who(boss); tell(boss.name,f'LEFT UNDER THE FINGER {tag} {how}',before=a,after=b); len(b)==2 or boss.problem(f'{tag} {how}: {a} became {b}'); lab(others[0]); join_window(others[0],c); time.sleep(2); others=others[::-1]
    dead(boss,tag)
NOW="""(() => { const s = window.__artificers_ui.snapshot(), q = (b) => b && [b.x, b.y, b.w, b.h].map(Math.round); return {modals: s.open_modals, toasts: Object.entries(s.nodes).filter(([k]) => k.startsWith('toast')).map(([k, n]) => [k, n.label, q(n.bounds)]), foot: Object.entries(s.nodes).filter(([k]) => k.startsWith('btn.post')).map(([k, n]) => [k, n.enabled, q(n.bounds)])}; })()"""
def cross(a,b): return a and b and min(a[0]+a[2],b[0]+b[2])-max(a[0],b[0])>1 and min(a[1]+a[3],b[1]+b[3])-max(a[1],b[1])>1
def notice():
    """A notice that stands over the open summary: the export window is closed while it is still there."""
    for p in ALL: lab(p)
    mara.click('station.hub.simulator','btn.title.create_room'); mara.send(op='wait',ms=600); mara.click('btn.create.confirm'); mara.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); join_window(nina,mara.nodes()['badge.lobby.room_code']['value']); nina.until(lambda h,u:'lobby_room' in h['screen'],30); start(mara,nina); time.sleep(3); nina.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'); [p.until(lambda h,u:'post_match' in h['modals'],40) for p in (mara,nina)]; time.sleep(2)
    for p in (mara,nina):
        p.click('btn.post.export_replay'); p.send(op='wait',until={'node':'btn.share.copy'},timeout_ms=10000); p.shot('export'); p.send(op='click',id='btn.share.copy'); p.film('notice',3500,100,dict(op='click',id='btn.share.close')); p.click('btn.post.export_replay'); p.send(op='wait',until={'node':'btn.share.copy'},timeout_ms=10000); js(p,"(() => { const w = window.__notes = []; const t = setInterval(() => { const s = window.__artificers_ui.snapshot(), q = (b) => b && [b.x, b.y, b.w, b.h].map(Math.round); const n = Object.entries(s.nodes).filter(([k]) => k.startsWith('toast')).map(([k, n]) => [n.label, q(n.bounds)]); if (n.length) w.push([s.open_modals.at(-1), n, Object.entries(s.nodes).filter(([k]) => k.startsWith('btn.post')).map(([k, n]) => [k, q(n.bounds)])]); if (w.length > 400) clearInterval(t); }, 30); })()"); p.send(op='click',id='btn.share.copy'); p.send(op='click',id='btn.share.close'); time.sleep(3); w=js(p,'window.__notes') or []; on=[x for x in w if x[0]=='modal.post_match']; tell(p.name,'NOTICE WATCHED',seen=len(w),over_the_summary=len(on),first=on[:1],last=on[-1:],overlaps=sorted({(t[0],f[0]) for x in on for t in x[1] for f in x[2] if cross(t[1],f[1])})); seen=True; continue
        for n in range(5):
            j=js(p,NOW) or {}; on_top=(j.get('modals') or [''])[-1]=='modal.post_match'; hit=[(t[1],f[0]) for t in j.get('toasts',[]) for f in j.get('foot',[]) if cross(t[2],f[2])]; tell(p.name,'NOTICE',**j,over=hit); hit and p.problem('a notice lies on the foot '+str(hit))
            if on_top and j.get('toasts'): seen=True; p.shot(f'notice-{n}'); break
        seen or tell(p.name,'the notice was gone too early')
do(lambda:room(mara,(nina,ada),'desk')); do(lambda:room(nina,(mara,ada),'phone')); do(notice); done(*ALL)
