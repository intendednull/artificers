"""Playing directly, without a server. Theo hosts at a desk, Nina joins on a phone with another version; Ada hosts on a phone. What does each window say when it goes wrong?"""
from a47 import *
nina,theo,ada=Player('nina',touch=True),Player('theo'),Player('ada',touch=True); mara=Player('host'); ALL=(mara,nina,theo,ada); ready(nina,theo,ada)
first_visit(theo,'Theo'); first_visit(nina,'Nina','/',(640,360)); first_visit(ada,'Ada','/',(640,360)); nina.H=ada.H=360
def sizes(p,tag,text):
    for w,h,c in ((640,360,0),(640,360,59),(667,375,44)): p.send(op='viewport',w=w,h=h); p.send(op='cutouts',side=c,bottom=21 if c else 0); p.send(op='wait',ms=400); expect(p,f'{tag}-{w}-{c}',text,4)
    p.send(op='viewport',w=640,h=360); p.send(op='cutouts',side=0)
def hosts(p):
    p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=600); p.click('btn.create.p2p_host'); p.until(lambda h,u:'btn.p2p.generate_invite' in u,20) or p.problem('no host window'); return invite(p)
def invite(p):
    p.click('btn.p2p.generate_invite'); r=p.until(lambda h,u:'p2p=' in (u.get('readout.p2p.invite_link') or {'value':''})['value'] or 'p2p=' in str(js(p,"window.__artificers_ui.snapshot().nodes['readout.p2p.invite_link']?.value")),25); r or p.problem('no invite'); return js(p,"(() => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return s.nodes['readout.p2p.invite_link']?.value; })()")
VAL="(() => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return s.nodes['%s']?.value; })()"
def paste(p,button,text): js(p,f'(localStorage.setItem("__clip",{json.dumps(text)}),1)'); p.click(button); p.send(op='wait',ms=900)
def joins(p): p.click('station.hub.simulator','btn.title.join_room'); p.send(op='wait',ms=500); p.click('btn.join.p2p_join'); p.until(lambda h,u:'btn.p2p.generate_answer' in u,15) or p.problem('no join window')
def answer(p,inv):
    paste(p,'btn.p2p.paste_invite',inv); p.click('btn.p2p.generate_answer'); t=time.time(); a=None
    while time.time()-t<30 and not a: a=js(p,VAL%'readout.p2p.answer_code'); time.sleep(.3)
    a or p.problem('no answer'); return a
def run(f):
    try: f()
    except Exception as e: tell('story','PROBLEM broke off '+f.__name__+repr(e)[:300]); theo.problems.append('broke off '+f.__name__+repr(e)[:200]); traceback.print_exc()
def words_on_phones():
    joins(nina); nina.shot('join-window'); nina.click('btn.p2p.generate_answer'); sizes(nina,'no-invite','Paste the host'); paste(nina,'btn.p2p.paste_invite','definitely no invite'); nina.click('btn.p2p.generate_answer'); sizes(nina,'bad-invite','malformed or expired'); cancel(nina)
    i=hosts(ada); ada.shot('host-window'); ada.click('btn.p2p.accept_answer'); sizes(ada,'no-answer',"Paste the guest"); paste(ada,'btn.p2p.paste_answer','arp1-answer-garbage'); ada.click('btn.p2p.accept_answer'); sizes(ada,'bad-answer','malformed or expired')
def other_version(tag='other-version'):
    """The two pages reach each other, and the guest's is older."""
    i=hosts(theo); theo.shot(tag+'-invite'); old(nina,'rtc'); reload(nina); joins(nina); a=answer(nina,i); nina.shot(tag+'-answer'); paste(theo,'btn.p2p.paste_answer',a); theo.click('btn.p2p.accept_answer'); expect(nina,tag,'different versions',60); sizes(nina,tag,'different versions'); nina.send(op='wait',ms=8000); nina.shot(tag+'-later'); tell('nina','eight seconds later',words=js(nina,WORDS)); theo.shot(tag+'-the-host'); tell('theo','what the host reads meanwhile',words=js(theo,WORDS),badge=(theo.nodes().get('badge.p2p.handshake_state') or {}).get('value'),nodes=[k for k in theo.nodes() if 'p2p' in k or 'lobby.team' in k])
def again_with_the_same():
    """Both reload, as the page tells them, and it works."""
    new(nina); reload(nina); reload(theo); theo.send(op='wait',ms=800); tell('theo','the host after the reload',screen=theo.look()[0]['screen'],words=js(theo,WORDS)); theo.shot('host-reloaded'); 'title' in theo.look()[0]['screen'] or theo.click('btn.lobby.leave'); i=hosts(theo); joins(nina); a=answer(nina,i); paste(theo,'btn.p2p.paste_answer',a); theo.click('btn.p2p.accept_answer'); on(nina,'lobby_room',60,'joined-after-both-reload')
def nobody_answers():
    """An invite whose host has gone: the guest waits, and then?"""
    cancel(ada); i=hosts(ada) if 'title' in ada.look()[0]['screen'] else invite(ada); ada.send(op='close'); joins(nina) if 'title' in nina.look()[0]['screen'] else (nina.click('btn.lobby.leave'),nina.until(lambda h,u:'title' in h['screen'],20),joins(nina)); answer(nina,i); t=time.time(); expect(nina,'nobody-there','Could not connect',150); tell('nina','that took',seconds=round(time.time()-t)); sizes(nina,'nobody-there','Could not connect')
for f in (words_on_phones,other_version,again_with_the_same,nobody_answers): run(f)
done(*ALL)
