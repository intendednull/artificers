"""Two people at one desk, and two with one phone: every turn another book. Does the dock always show the spells of whoever has the turn?"""
from a50 import *
mara,nina=Player('host'),Player('nina',touch=True); ready50(mara,nina); do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(nina,'Nina','/',(667,375)); nina.H=375; mara.H=720
OPT="(() => { let o = window.__artificers_ui.options('%s'); if (typeof o === 'string') o = JSON.parse(o); return o; })()"
def seats_of(p): return [d['label'] for k,d in p.nodes().items() if 'lobby.team.' in k]
def room_(p):
    p.look(); p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],30); p.send(op='wait',ms=900); p.shot('quick-duel')
    for _ in range(4):
        if 'btn.lobby.kick.1' in p.nodes(): p.click('btn.lobby.kick.1'); p.send(op='wait',ms=700)
        l=p.nodes()['btn.lobby.add_bot']['label']; p.click('btn.lobby.add_bot'); p.send(op='wait',ms=700)
        if 'Local' in l: break
    for seat,want in ((0,'Glacier'),(1,'Volta')):
        k=f'select.lobby.spellbook.{seat}'; o=[x['label'] for x in js(p,OPT%k) or []]; w=next((x for x in o if want in x),o[seat*3%max(1,len(o))] if o else want); a=p.send(op='select',id=k,option=w); tell(p.name,'book of seat '+str(seat),options=o,takes=w,ok=a.get('ok'),error=a.get('error'),now=(p.nodes().get(k) or {}).get('value')); p.send(op='wait',ms=600)
    choose(p,'select.lobby.turn_timer','Unlimited'); p.shot('lobby'); tell(p.name,'who sits there',seats=seats_of(p)); start(p)
def play(p):
    room_(p); books={}; n=0; t=time.time(); last=None
    while time.time()-t<480 and n<(12 if p.touch else 14) and not over(p):
        h,u,_=p.look(); g=p.game()
        if h['turn_phase']!='action' or last==g.get('turn'): time.sleep(.2); continue
        last=g.get('turn'); a=g.get('active_seat'); o=g.get('observed') or {}; labels=[(u.get(f'btn.hud.spell.{i}') or {}).get('label') for i in range(7)]; c=cooling(p)
        now=dict(labels=labels,swift=(u.get('btn.hud.utility') or {}).get('label'),runes=[s.get('delivery') for s in o.get('spells',[])],caption=(u.get('hud.selected_spell') or {}).get('value')); first=books.setdefault(a,now); ok=first['labels']==labels and first['swift']==now['swift'] and first['runes']==now['runes']
        tell(p.name,f'TURN {n}',seat=a,banner=(u.get('hud.banner.turn') or {}).get('value'),cooling=c,same_book=ok,**now); ok or p.problem(f'turn {n}: the dock shows another book {labels}'); truth(p,f'turn-{n}')
        for s in (3,1): p.send(op='click',id=f'btn.hud.spell.{s}',force=True); p.send(op='wait',ms=200)
        truth(p,f'chosen-{n}')
        if n in (3,6): hold(p,(c or [4])[0],f'turn-{n}')
        if n==5: turned(p,*((390,844) if p.touch else (1024,600)),'turned')
        s=next((s for s in (6,5,4,2,3,0) if s not in c),0); quick(p,s,n); n+=1
        for _ in range(40):
            if p.game().get('turn')!=last: break
            time.sleep(.3)
        else: p.send(op='key',key='Enter') if not p.touch else ('btn.hud.touch_pass' in p.nodes() and p.click('btn.hud.touch_pass','btn.hud.touch_pass'))
    len(books)==2 and books[list(books)[0]]['labels']!=books[list(books)[1]]['labels'] or p.problem('there are no two books'); bad(p,'end'); p.shot('end')
both((do,play,mara),(do,play,nina)); done(mara,nina)
