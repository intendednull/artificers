"""The first half hour. Mara hosts at a desktop and sends a link; Nina opens it on a phone held upright; Ada comes back on a phone with a
backup of an old profile and types the code; Theo finds the page alone on a desktop, plays, builds a spell by hand and is invited later.
Every step is a picture, so that somebody can read them as the person who sees each screen for the first time."""
from player import *
from threading import Thread
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
def together(*jobs):
    def safe(f):
        try: f()
        except Exception as e: tell('story',f'PROBLEM {f.__name__}: {type(e).__name__} {e}'[:300]); mara.problems.append(f'{f.__name__}: {e}'[:200])
    t=[Thread(target=safe,args=(j,)) for j in jobs]
    for x in t: x.start()
    for x in t: x.join()
def go(p,i,tag,wait=20000): p.click(i,wait=wait); p.send(op='wait',ms=900); p.shot(tag)
AIMS=[40,45,35,50,30,55]   # degrees: the lobby's tip first, then a bit more, a bit less, as somebody does who watches where it lands
def over(h): return 'post_match' in h['modals'] or 'match_hud' not in h['screen']
# --- arriving
def mara_opens():
    mara.shot('lab'); go(mara,'station.hub.simulator','simulator'); go(mara,'btn.party.open','party'); mara.type('input.party.name','Mara'); go(mara,'btn.party.create','party-made'); go(mara,'btn.party.copy_link','link-copied')
def nina_arrives():
    nina.send(op='open',path='/#p='+CODE); nina.film('upright',2500,300); nina.send(op='viewport',w=800,h=360); nina.film('turned',2500,250); nina.shot('welcome'); hello(nina,'Nina'); nina.film('in-the-lab',3500,300); nina.shot('lab')
def ada_returns():
    ada.send(op='viewport',w=844,h=390); ada.send(op='open',path='/'); ada.film('arrives',2500,250); hello(ada,'Ada'); ada.shot('lab')
    go(ada,'station.hub.simulator','simulator'); go(ada,'btn.hub.menu','menu'); go(ada,'badge.title.profile_preview','profile')
    a=ada.send(op='file',id='btn.profile.import',path='played/tests/profiles/three-slots-and-extras.artificers')
    if not a.get('ok'): ada.problem('import: '+a.get('error','')[:150])
    ada.until(lambda h,u:'btn.profile.replace' in u,15); ada.shot('backup-preview'); go(ada,'btn.profile.replace','backup-replace'); go(ada,'btn.profile.confirm_replace','backup-done'); go(ada,'btn.settings.close','back-in-lab')
    go(ada,'station.hub.crafting','old-books'); go(ada,'btn.craft.cancel','lab-again')
    go(ada,'station.hub.simulator','simulator-again'); go(ada,'btn.party.open','party'); ada.type('input.party.code',CODE); ada.shot('code-typed'); go(ada,'btn.party.join','joined'); ada.shot('with-friends')
# --- a match in turns: whoever's turn it is looks, aims by eye and casts
TRIED={}
def turns(people,limit,tag):
    end=time.time()+limit; n=0
    while time.time()<end:
        looks=[(p,p.look()[0]) for p in people]
        if any(over(h) for _,h in looks): return True
        p=next((q for q,h in looks if h['turn_phase']=='action' and h['whose_turn']=='Your Turn'),None)
        if p is None:
            q=people[n%len(people)]; q.film(f'{tag}-others-{n}',2500,300); n+=1; continue
        before=[a.get('hp') for a in p.people() if not a.get('you')]; p.shot(f'{tag}-turn-{n}'); k=TRIED.get((p.name,tag),0); TRIED[(p.name,tag)]=k+1
        if k==0 and tag!='last': p.cast(0,f'{tag}-cast-{n}',lift=0,ms=5000,every=250,power=1.0)   # "Aim straight at them", as the lobby says
        else: p.cast(0 if tag=='last' else [2,5,4,2][k%4],f'{tag}-cast-{n}',ms=5000,every=250,deg=AIMS[k%6],power=1.0)
        after=[a.get('hp') for a in p.people() if not a.get('you')]; tell(p.name,f'{tag} cast {k+1}',degrees=AIMS[k%6],others_before=before,others_after=after); p.shot(f'{tag}-after-{n}'); n+=1
def give_up(p,tag):
    if not over(p.look()[0]): go(p,'btn.hud.pause',tag+'-pause'); go(p,'btn.pause.forfeit',tag+'-forfeit'); p.click('btn.forfeit.confirm'); p.send(op='wait',ms=1500); p.shot(tag+'-gave-up')
def result(p,tag): p.until(lambda h,u:'post_match' in h['modals'],25); p.shot(tag+'-result')
# --- Theo, alone
def theo_alone():
    theo.send(op='open',path='/'); theo.film('arrives',2500,250); theo.shot('welcome'); hello(theo,'Theo'); theo.film('lab-first-seconds',3000,300)
    theo.send(op='key',key='KeyD',hold_ms=900); theo.send(op='wait',ms=1200); theo.shot('lab-walked')
    for s in ('customize','crafting','worlds'): theo.send(op='hover',id='station.hub.'+s); theo.send(op='wait',ms=500); theo.shot('lab-hover-'+s)
    go(theo,'station.hub.simulator','simulator'); go(theo,'btn.title.quick_duel','duel-lobby'); go(theo,'btn.lobby.toggle_ready','duel-ready'); theo.click('btn.lobby.start_match'); theo.film('duel-begins',3500,300)
    if not turns([theo],240,'duel'): give_up(theo,'duel')
    result(theo,'duel'); go(theo,'btn.post.main_menu','lab-after-duel'); builds(theo,'Ember Rain')
def builds(p,name):
    """A spell of one's own from an empty book: a Ball of acid that bursts into a cloud of lightning. Taps the cards one after another."""
    go(p,'station.hub.crafting','workshop'); go(p,'btn.craft.add_book','new-book'); taps=p.taps; t=time.time()
    find(p,'element'); pick(p,'Acid'); find(p,'on_impact'); find(p,'gas'); find(p,'element'); pick(p,'Electricity')
    tell(p.name,'built by hand',taps=p.taps-taps,seconds=round(time.time()-t,1),rail=[v['label']+' '+v['value'] for k,v in p.nodes().items() if k.startswith('slot.craft.rune')],card=p.nodes().get('readout.craft.spell_stats',{}))
    p.film('built-preview',4000,300); p.type('input.craft.spell_name',name); p.shot('named'); go(p,'btn.craft.save_back','saved')
def find(p,rune):
    """Looks for a card, reads what one tap says, then adds it as that says."""
    i='card.craft.rune.'+rune
    def list_of(): return [k for k,v in p.nodes().items() if k.startswith('card.craft.rune.') and v['bounds']!='none']
    if p.nodes().get(i,{}).get('bounds','none')=='none': c=list_of(); p.send(op='scroll',at=c[len(c)//2],dy=-3000); p.send(op='wait',ms=400)
    for n in range(14):
        b=p.nodes().get(i,{}).get('bounds','none')
        if b!='none': break
        c=list_of(); p.send(op='scroll',at=c[len(c)//2],dy=150); p.send(op='wait',ms=300)
    if n: tell(p.name,f'scrolled for {rune}',times=n); p.shot('found-'+rune)
    if rune in ('ball','element') and not TRIED.get((p.name,'tap',rune)): TRIED[(p.name,'tap',rune)]=1; go(p,i,'one-tap-'+rune)
    a=p.send(op='double',id=i); p.taps+=2; p.send(op='wait',ms=900); p.shot('added-'+rune)
    if not a.get('ok'): p.problem(f'cannot add {rune}: '+a.get('error','')[:160])
def pick(p,what):
    a=p.send(op='select',id='select.craft.mat_param',option=what); p.taps+=1; p.send(op='wait',ms=900); p.shot('picked-'+what)
    if not a.get('ok'): p.problem(f'cannot pick {what}: '+a.get('error','')[:160])
# --- Mara, Nina, Ada
def party():
    PARTY=(mara,nina,ada)
    mara.until(lambda h,u:'3/8' in u.get('badge.party.status',{'value':''})['value'],90) or mara.problem('three never met'); mara.shot('three-in-the-party')
    go(mara,'btn.party.play','lobby',wait=30000); nina.film('taken-along',3000,300)
    nina.until(lambda h,u:'lobby_room' in h['screen'],40); nina.shot('lobby')
    ada.shot('still-in-the-party-window'); u=ada.nodes(); tell('ada','left behind' if 'btn.party.play' in u else 'came along',button=u.get('btn.party.play',{}).get('label'))
    if 'btn.party.play' in u: go(ada,'btn.party.play','joins-by-hand')
    ada.until(lambda h,u:'lobby_room' in h['screen'],40); ada.shot('lobby')
    start(mara,nina,ada); nina.film('match-begins',3000,300)
    if not turns([mara,nina,ada],270,'party'): give_up(nina,'party'); give_up(ada,'party')
    for p in PARTY: result(p,'party')
    # The next match: a Live Trial with the same people.
    go(mara,'btn.post.rematch','next-lobby'); mara.send(op='select',id='select.lobby.play_style',option='Live Trial'); mara.send(op='wait',ms=700); mara.shot('live-chosen')
    for p in (nina,ada): p.film('from-result-to-lobby',2500,300); (p.nodes().get('btn.post.rematch') and p.click('btn.post.rematch')); p.until(lambda h,u:'lobby_room' in h['screen'],30); p.shot('live-lobby')
    start(mara,nina,ada)
    def fights(p):
        def play():
            end=time.time()+130; p.film('live-begins',3000,300)
            for n in range(40):
                h,u,_=p.look()
                if time.time()>end or over(h): break
                b=u.get('hud.banner.turn',{}).get('value','')
                if any(w in b for w in ('Knocked','Dropping','Choose')): tell(p.name,'down',line=b); p.film(f'live-down-{n}',4500,300); continue
                p.cast([0,2,4,5,6,1][n%6],f'live-{n}',live=True,ms=2600,every=200)
        play.__name__=p.name+'_fights'; return play
    together(*[fights(p) for p in PARTY])
    for p in (nina,ada): give_up(p,'live')
    for p in PARTY: result(p,'live')
    go(nina,'btn.post.main_menu','lab-after-live')
def reunion():
    """Theo gets the link while the others are in the Lab; Nina has built a spell too. One more match together with the own spells."""
    for p in (mara,ada): (p.nodes().get('btn.post.main_menu') and p.click('btn.post.main_menu')); p.until(lambda h,u:'title' in h['screen'],20)
    theo.send(op='open',path='/#p='+CODE); theo.film('invited',3000,300); theo.shot('asked'); hello(theo,'Theo'); theo.shot('in-the-party'); mara.shot('all-four')
    go(mara,'station.hub.simulator','simulator-2'); go(mara,'btn.party.play' if 'btn.party.play' in mara.nodes() else 'btn.party.open','party-2')
    if 'lobby_room' not in mara.look()[0]['screen']: go(mara,'btn.party.play','lobby-2')
    for p in (nina,theo,ada): p.until(lambda h,u:'lobby_room' in h['screen'],40) or p.problem('never came along'); p.shot('last-lobby')
    start(*ALL); turns([mara,nina,theo,ada],240,'last')
    for p in (nina,theo,ada): give_up(p,'last')
    for p in ALL: result(p,'last')
mara_opens(); CODE=mara.nodes()['readout.party.code']['value']; mara.film('waits-for-friends',1500,300)
def friends(): together(nina_arrives,ada_returns); party(); builds(nina,'Storm Jar')
together(friends,theo_alone); reunion(); done(*ALL)
