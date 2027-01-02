"""Whole clicks just after a row has moved up: Promote in the party, Kick in the lobby, on a desk and on a phone; and an ordinary click once the pause is over."""
from a52 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True); ALL=(mara,nina,ada); WHO={'Mara':mara,'Nina':nina,'Ada':ada}; ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(800,360)),(ada,'Ada',(568,320))))
def window(p):
    if 'btn.party.leave' not in p.nodes(): lab(p); p.click('station.hub.simulator'); p.send(op='wait',ms=500); p.click('btn.party.open'); p.send(op='wait',ms=700)
def rows(p,what): u=p.nodes(); return {int(k.split('.')[-1]):d['label'].split(' ',1)[1] for k,d in u.items() if k.startswith(f'btn.party.{what}.')}
def members(p): return js(p,"window.__artificers_ui.snapshot().nodes['list.party.members']?.value")
def goes(p,i): time.sleep(2.5); p.click(i)
def promote():
    window(mara); r=rows(mara,'promote'); i=min(r); gone,up=r[i],r[sorted(r)[1]]; window(WHO[gone]); both((goes,WHO[gone],'btn.party.leave'),(do,lambda:press(mara,f'btn.party.promote.{i}','promote-clicked',taps=[0],look=1500))); m=members(mara); tell('host','AFTER ONE EARLY CLICK',moved_up=up,members=m); '[Leader] Mara' in (m or '') or mara.problem('the click meant for somebody else made '+up+' the leader')
    mara.click(f'btn.party.promote.{i}'); time.sleep(2); m=members(mara); tell('host','AFTER AN ORDINARY CLICK LATER',members=m); f'[Leader] {up}' in (m or '') or mara.problem('Promote does nothing after the pause'); mara.shot('promoted'); dead(mara,'promote')
def room(boss,others,tag,**k):
    for p in ALL: lab(p); p.click('station.hub.simulator','btn.party.open'); p.send(op='wait',ms=500); 'btn.party.leave' in p.nodes() and p.click('btn.party.leave'); p.send(op='wait',ms=900); lab(p)
    boss.click('station.hub.simulator','btn.title.create_room'); boss.send(op='wait',ms=600); boss.click('btn.create.confirm'); boss.until(lambda h,u:'lobby_room' in h['screen'],30); time.sleep(1); c=boss.nodes()['badge.lobby.room_code']['value']
    for p in others: join_window(p,c); p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('cannot join')
    time.sleep(1); S=lambda:[d['label'] for k_,d in sorted(boss.nodes().items()) if 'btn.lobby.team.' in k_]; a=S(); both((goes,others[0],'btn.lobby.leave'),(do,lambda:press(boss,'btn.lobby.kick.1',tag,watch='btn.lobby.team.1',**k))); time.sleep(1.5); b=S(); tell(boss.name,'THE ROOM '+tag,before=a,after=b,second=others[1].look()[0]['screen']); [p.shot(tag) for p in (boss,others[1])]
    len(b)==2 or boss.problem(f'{tag}: {a[1]} left, the press meant for them removed {a[2]} as well'); [lab(p) for p in ALL]
do(lambda:room(mara,(nina,ada),'lobby-desk-clicked',taps=[0],look=1500)); do(lambda:room(nina,(mara,ada),'lobby-phone-tapped',taps=[0],look=1500)); do(lambda:room(nina,(mara,ada),'lobby-phone-held',held=True,after=200)); done(*ALL)
