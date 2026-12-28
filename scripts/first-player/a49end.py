"""Giving up in turns, then a reload: while the others play on, at the moment it ends, just after, and a while after. Every page writes down what it shows and when, so nothing between two looks is missed."""
from a49 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
GAVE='You gave up'; LONG=int(os.environ.get('LONG49','150')); ROUNDS=['first','ends','again']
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
    bare=[e for e in R if hud and e['at']>=hud['at'] and 'match_hud' in e['screen'] and not e['winner'] and (not first or e['at']<first['at'])]
    if bare: bad.append(f"the match shows for {(first or R[-1])['ms']-bare[0]['ms']} ms before the summary")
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
KEYS="Object.fromEntries(Object.entries(localStorage).concat(Object.entries(sessionStorage)).filter(([k]) => /seat/.test(k)).map(([k, v]) => [k, v.length]))"
def still_plays(p,tag):
    """They gave up in the match before, not in this one: after a reload they play on."""
    k=js(p,KEYS); reload(p); p.until(lambda h,u:'match_hud' in h['screen'] and 'btn.hud.spell.0' in u and (u.get('hud.banner.turn') or {'value':'Catching'})['value'][:8]!='Catching',60) or p.problem(tag+': does not play on'); time.sleep(2); R=rec(p); said=[e['winner'] for e in R if e['winner']]; p.shot(tag); tell(p.name,'STILL PLAYS '+tag,said=said,keys_before=k,keys=js(p,KEYS),me=mine(p),line=short(R)[:6]); said and p.problem(f'{tag}: reads {said}')
def ada_ends(s): time.sleep(s); ada.click('btn.forfeit.confirm')
def dark(p,tag):
    """Replay and Export belong to a match that is over. Here it still runs."""
    u=p.nodes(); f={k:(u.get(k) or {'flags':'missing'})['flags'] for k in ('btn.post.watch_replay','btn.post.export_replay')}; p.shot(tag); tell(p.name,'REPLAY BUTTONS '+tag,**{k[9:]:v for k,v in f.items()}); any('disabled' not in v for v in f.values()) and p.problem(f'{tag}: can be pressed while the match goes on: {f}')
def first():
    """A short match, so that this page has a replay."""
    begin_turns(); give_up(nina,'nina-first'); dark(nina,'first-match'); [p.my_turn(60) and forfeit(p) for p in (mara,ada)]; end_time(); u=nina.until(lambda h,u:real(dict(winner=(u.get('readout.post.winner') or {'value':''})['value'])),40); 'disabled' in nina.nodes()['btn.post.watch_replay']['flags'] and nina.problem('no replay after the end'); finish()
def late(p,s): time.sleep(s); reload(p)
def ends():
    """The match ends while two pages load: three seconds before the end, and one."""
    begin_turns(); still_plays(nina,'gave-up-the-match-before'); goes_on(nina,'nina-gives-up',give_up(nina,'nina-gives-up')); tell('nina','the page keeps',keys=js(nina,KEYS)); dark(nina,'second-match'); play(LONG); mara.my_turn(60); forfeit(mara); time.sleep(1.5); dark(mara,'second-match'); reload(nina); judge(nina,'nina-while-it-goes-on',0); dark(nina,'after-a-reload'); ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400)
    both((late,nina,0),(late,mara,.8),(ada_ends,1)); o=end_time(); tell('story','it ended',at=o,loads={p.name:js(p,'window.__t0')-o for p in (nina,mara)}); judge(nina,'nina-ends-while-loading',o); judge(mara,'host-ends-while-loading',o); finish()
def again():
    """The same once more with other gaps, and the end during the catching up."""
    begin_turns(); give_up(nina,'nina-gives-up'); dark(nina,'third-match'); play(LONG*2//3); mara.my_turn(60); forfeit(mara); time.sleep(1.5); ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400); both((late,mara,0),(late,nina,2.2),(ada_ends,2.6)); o=end_time(); tell('story','it ended',at=o,loads={p.name:js(p,'window.__t0')-o for p in (nina,mara)}); judge(nina,'nina-ends-again',o); judge(mara,'host-ends-again',o); finish()
def live(seconds):
    global START
    lobby(mara,ALL); choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.sudden_death','Off'); START=int(time.time()*1000); start(*ALL); time.sleep(seconds)
def live_on():
    """Live: Nina gives up and reloads twice while the others play on. Then the trial ends while she and Mara load."""
    live(25); goes_on(nina,'live-nina',give_up(nina,'live-nina')); dark(nina,'live-first'); reload(nina,'live-film',7000); judge(nina,'live-while-it-goes-on',0); dark(nina,'live-after-the-reload'); forfeit(mara); time.sleep(1.5); goes_on(mara,'live-mara',summary_of(mara,'live-mara',5)); reload(mara); judge(mara,'live-mara-while-it-goes-on',0); ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400); both((late,nina,0),(late,mara,1.2),(ada_ends,1.4)); o=end_time(); tell('story','it ended',at=o,loads={p.name:js(p,'window.__t0')-o for p in (nina,mara)}); judge(nina,'live-nina-ends-while-loading',o); judge(mara,'live-mara-ends-while-loading',o); finish()
def live_next():
    """The next trial: whoever gave up before plays on after a reload. Then the end before the page asks."""
    live(12); still_plays(nina,'live-gave-up-the-match-before'); give_up(nina,'live-nina-2'); dark(nina,'live-second'); forfeit(mara); time.sleep(1.5); ada.click('btn.hud.pause','btn.pause.forfeit'); ada.send(op='wait',ms=400); both((late,nina,0),(late,mara,0),(ada_ends,.1)); o=end_time(); tell('story','it ended',at=o,loads={p.name:js(p,'window.__t0')-o for p in (nina,mara)}); judge(nina,'live-nina-over-at-once',o); judge(mara,'live-mara-over-at-once',o); finish()
if os.environ.get('LIVE49')=='1': ROUNDS=['live_on','live_next']
for r in ROUNDS: do(globals()[r]); r!=ROUNDS[-1] and [do(home,p) for p in ALL]
done(*ALL)
