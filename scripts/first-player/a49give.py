"""Giving up in turns, then a reload: while the others play on, at the moment it ends, just after, and a while after. Every page writes down what it shows and when, so nothing between two looks is missed."""
from a49 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
GAVE='You gave up'; LONG=int(os.environ.get('LONG49','150')); ROUNDS=os.environ.get('ROUNDS49','going,together,before').split(',')
party(mara,((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375))))
def real(e): return e['winner'] and not e['winner'].startswith(GAVE)
def short(R): return [dict(ms=e['ms'],w=e['winner'],high=e['high'],rows=len(e['rows'].split(';')) if e['rows'] else 0,log=e['log'],bar=e['bar'],spells=e['spells'],modal=e['modals'],screen=e['screen']) for e in R]
def judge(p,tag,over_at,limit=45):
    """What the reloaded page showed, from its first picture on."""
    p.until(lambda h,u:'post_match' in h['modals'] and (u.get('readout.post.winner') or {'value':''})['value']!=GAVE,limit) or p.problem(tag+': stays without a word'); over_at and p.until(lambda h,u:real(dict(winner=(u.get('readout.post.winner') or {'value':''})['value'])),limit); p.shot(tag+'-in-the-end'); R=rec(p); bad=[]
    hud=next((e for e in R if 'match_hud' in e['screen']),None); first=next((e for e in R if e['winner']),None)
    if not first: bad.append('no summary')
    else:
        gap=first['ms']-(hud or first)['ms']
        if gap>1000: bad.append(f'the summary comes {gap} ms after the match appears')
    for e in R:
        if e['winner']==GAVE and (e['rows'] or e['log'] is not None or e['high']!='Catching up...'): bad.append('only gave up, and yet: '+str((e['high'],e['rows'],e['log'])))
        if e['winner']==GOES_ON and not e['rows']: bad.append('goes on, without numbers')
        if over_at and e['winner']==GOES_ON and e['at']>over_at+500: bad.append(f'says "goes on" {e["at"]-over_at} ms after the end')
        if e['spells'] and hud and e['at']>=hud['at']: bad.append('shows the spell bar')
    bad=list(dict.fromkeys(bad)); tell(p.name,'RELOADED '+tag,over_before_load_ms=over_at and js(p,'window.__t0')-over_at,line=short(R)[:14],bad=bad); bad and p.problem(tag+': '+'; '.join(bad)); return R
def forfeit(p): p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=400); p.click('btn.forfeit.confirm')
def end_time():
    """The moment at which the winner's page has the result."""
    theo.until(lambda h,u:'post_match' in h['modals'],60) or theo.problem('no end'); return next(e['at'] for e in rec(theo) if e['at']>START and real(e))
def begin_turns():
    global START
    lobby(mara,ALL); choose(mara,'select.lobby.turn_timer','15s'); choose(mara,'select.lobby.sudden_death','Off'); START=int(time.time()*1000); start(*ALL); time.sleep(2)
def play(seconds):
    t=time.time(); n=0
    while time.time()-t<seconds:
        for p in (theo,ada):
            h=p.look()[0]
            if h['turn_phase']=='action' and h['whose_turn']=='Your Turn': n<4 and p.cast((0,5)[n%2],f'plays-{n}',power=.9,ms=1500,every=700,deg=60); n+=1; time.sleep(2)
        time.sleep(1)
def finish():
    ends={p.name:(p.until(lambda h,u:real(dict(winner=(u.get('readout.post.winner') or {'value':''})['value'])),45) or [0,{}])[1].get('readout.post.winner',{}).get('value') for p in ALL}; tell('story','THE END ON ALL PAGES',**ends); len(set(ends.values()))==1 or mara.problem('the pages name different ends '+str(ends)); [p.shot('the-real-end') for p in ALL]; tell('story','the numbers agree?',rows={p.name:(p.nodes().get('list.post.stats') or {}).get('value') for p in ALL}); back(ALL)
def going():
    """A long match goes on while both who gave up reload, twice."""
    begin_turns(); goes_on(nina,'nina-gives-up',give_up(nina,'nina-gives-up')); play(LONG); mara.my_turn(60); forfeit(mara); time.sleep(1.5)
    reload(nina,'nina-film',7000); reload(mara,'host-film',7000); judge(nina,'nina-while-it-goes-on',0); judge(mara,'host-while-it-goes-on',0); keep_watching(nina,'nina',False); reload(nina); judge(nina,'nina-again',0)
    # They press Keep watching before the page has caught up: the summary does not come back by itself.
    reload(mara); t=time.time()
    while time.time()-t<20 and 'btn.post.rematch' not in mara.nodes(): time.sleep(.05)
    mara.click('btn.post.rematch'); time.sleep(6); R=rec(mara); tell('host','WATCHES ON AT ONCE',line=short(R)[:10],modals=mara.look()[0]['modals']); mara.shot('host-watches-on-at-once'); 'post_match' in mara.look()[0]['modals'] and mara.problem('the summary comes back by itself')
    forfeit(ada); o=end_time(); time.sleep(.3); [p.until(lambda h,u:'post_match' in h['modals'],40) for p in ALL]; reload(ada); judge(ada,'ada-just-after-her-own-giving-up',o); finish()
def together():
    """The match ends while the page loads. The host has the summary open, Nina watches."""
    begin_turns(); give_up(nina,'nina-gives-up'); play(LONG*2//3); mara.my_turn(60); forfeit(mara); time.sleep(1); keep_watching(nina,'nina',False); ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400)
    def late(p,s): time.sleep(s); reload(p)
    both((late,nina,0),(late,mara,.8),(late,ada,2.6),(ada_ends,.5)); o=end_time(); tell('story','it ended',at=o,loads={p.name:js(p,'window.__t0')-o for p in (nina,mara,ada)}); judge(nina,'nina-ends-while-loading',o); judge(mara,'host-ends-while-loading',o); judge(ada,'ada-after-the-end',o); finish()
def ada_ends(s): time.sleep(s); ada.click('btn.forfeit.confirm')
def before():
    """The end comes just after the page is back, while it still catches up; and another page loads one second after the end."""
    begin_turns(); give_up(nina,'nina-gives-up'); play(LONG); mara.my_turn(60); forfeit(mara); time.sleep(1); ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400); reload(nina); ada.click('btn.forfeit.confirm'); o=end_time(); time.sleep(1); reload(mara,'host-one-second-after',6000); tell('story','it ended',at=o,loads={p.name:js(p,'window.__t0')-o for p in (nina,mara)}); judge(nina,'nina-end-just-after-the-reload',o); judge(mara,'host-one-second-after',o); time.sleep(8); reload(nina); judge(nina,'nina-ten-seconds-after',o); finish()
for r in ROUNDS: do(globals()[r]); r!=ROUNDS[-1] and [do(home,p) for p in ALL]
done(*ALL)
