"""Playing directly with different versions, seen from both ends: a host at a desk and on a phone, an older protocol and another simulation, with and without a friend who is already in."""
from a49 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(theo); GUEST='You and the host have different versions. Both of you should reload the page and try again.'; HOST='You and your guest have different versions. Both of you should reload the page and try again.'
mara.send(op='reload',timeout_ms=60000); mara.look(); first_visit(theo,'Theo'); first_visit(nina,'Nina','/',(640,360)); first_visit(ada,'Ada','/',(640,360)); nina.H=ada.H=360
def look_at(p,tag,text):
    if not p.touch: return expect(p,tag,text,4)
    for w,h,c in ((640,360,59),(667,375,44),(640,360,0)): p.send(op='viewport',w=w,h=h); p.send(op='cutouts',side=c,bottom=21 if c else 0); p.send(op='wait',ms=500); expect(p,f'{tag}-{w}-{c}',text,4)
def meet(h,g,how,tag):
    """One host, one guest whose page is of another version."""
    i=invite(h) if 'btn.p2p.generate_invite' in h.nodes() else p2p_host(h); old(g,how); reload(g); p2p_join(g); a=answer(g,i); accept(h,a); both((expect,g,tag+'-guest',GUEST,60),(expect,h,tag+'-host',HOST,60)); look_at(g,tag+'-guest-reads',GUEST); look_at(h,tag+'-host-reads',HOST); time.sleep(20); [p.shot(tag+'-twenty-seconds-later') for p in (g,h)]; tell('story',tag+': TWENTY SECONDS LATER',guest=js(g,WORDS),host=js(h,WORDS),hellos=js(g,'window.__hellos'),room=seats(h),state=(h.nodes().get('badge.p2p.handshake_state') or {}).get('value'))
def again(h,g,tag):
    """Both do what the page says, and it works."""
    new(g); reload(g); reload(h); h.send(op='wait',ms=1000); tell(h.name,tag+': after the reload',screen=h.look()[0]['screen'],words=js(h,WORDS)); home(h); i=p2p_host(h); p2p_join(g); accept(h,answer(g,i)); on(g,'lobby_room',60,tag+'-in'); w=js(h,WORDS); tell(h.name,tag+': says no more of it',words=w); [k for k in (w or {}).get('words',{}) if k.startswith('err.p2p')] and h.problem(tag+': still an error '+str(w['words']))
do(meet,theo,nina,'rtc','older-protocol'); do(again,theo,nina,'after-both-reload')
def third():
    """Nina is in already. Now Mara's page is of another version. Is Nina undisturbed, and can the two play?"""
    'btn.p2p.close' in theo.nodes() and theo.click('btn.p2p.close'); theo.send(op='wait',ms=800); u=theo.nodes(); tell('theo','the lobby offers',nodes=[k for k in u if 'p2p' in k or 'invite' in k or 'lobby' in k]); theo.shot('lobby-with-one-guest'); b=next((k for k in ('btn.lobby.copy_link','btn.lobby.p2p_invite') if k in u),None)
    if 'btn.p2p.generate_invite' not in theo.nodes(): b and theo.click(b); theo.send(op='wait',ms=800)
    if 'btn.p2p.generate_invite' not in theo.nodes(): return theo.problem('SCRIPT no way to a second invite')
    meet(theo,mara,'rtc','second-guest'); tell('nina','UNDISTURBED?',screen=nina.look()[0]['screen'],names=seats(nina),words=js(nina,WORDS)); nina.shot('the-friend-who-is-in'); theo.click('btn.p2p.close'); theo.send(op='wait',ms=800); theo.shot('window-closed'); start(theo,nina); on(nina,'match_hud',40,'the-two-play'); time.sleep(3); tell('story','THE TWO PLAY',host=state(theo),guest=state(nina)); give_up(nina,'the-two-end'); theo.until(lambda h,u:'post_match' in h['modals'],40); theo.shot('the-two-end')
do(third); [do(home,p) for p in (theo,nina,mara)]; do(meet,ada,nina,'rtcsim','phone-host-other-simulation'); do(again,ada,nina,'phones-after-the-reload')
def nobody():
    """No connection at all still says so, on both sides, and nothing about versions."""
    home(ada); home(nina); i=p2p_host(theo) if 'title' in theo.look()[0]['screen'] else None; p2p_join(nina); a=answer(nina,i); nina.send(op='close'); accept(theo,a); expect(theo,'the-guest-is-gone','Could not connect',150)
do(nobody); done(*ALL)
