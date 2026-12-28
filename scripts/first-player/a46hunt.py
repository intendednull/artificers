"""The second Live mode with three seats and a watcher: Mara and Theo at desktops, Nina on a phone of 667x375, Ada watches on one of 640x360."""
from a46 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); SEAT=[]; ALL=(mara,nina,theo); PAGES=(mara,nina,theo,ada)
for p in PAGES: note(p)
mara.send(op='reload',timeout_ms=60000); code=room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None)),()); first_visit(ada,'Ada','/#p='+code,(640,360)); ada.H=360; ada.click('station.hub.crafting')
mara.click('station.hub.simulator','btn.party.open') if 'btn.party.play' not in mara.nodes() else None; mara.click('btn.party.play'); [p.until(lambda h,u:'lobby_room' in h['screen'],60) for p in ALL]; lobby_words(mara,'party room')
mara.click('select.lobby.play_style'); mara.send(op='wait',ms=500); mara.shot('the-choice-desktop'); choose(mara,'select.lobby.play_style',MODE); mara.shot('lobby-desktop'); nina.shot('lobby-667'); tell('nina','what a guest reads in the lobby',style=nina.nodes().get('select.lobby.play_style'),rules=nina.nodes().get('btn.lobby.toggle_rules'))
choose(mara,'select.lobby.map','Gallows Bridges'); choose(mara,'select.lobby.sudden_death','Off'); start(*ALL); T=time.time(); [p.shot('begins') for p in ALL]; tell('story','the trial begins',names=names(mara),cards=cards(mara))
def par(*f):
    t=[Thread(target=x) for x in f]; [x.start() for x in t]; [x.join() for x in t]
def watch():
    ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,30) or ada.problem('is not offered to watch'); ada.click('btn.party.watch'); ada.until(lambda h,u:'match_hud' in h['screen'],40) or ada.problem('sees no match'); ada.shot('watches')
def fall(p,ms=60000):
    a=p.send(op='knock_out',ms=ms,timeout_ms=ms+20000); a.get('ok') or over(p) or p.problem('is not knocked out: '+str(a.get('error'))[:160]); return a.get('ok')
par(watch,lambda:fall(theo),lambda:fall(nina)); time.sleep(5)
SEATS={'Mara':mara,'Nina':nina,'Theo':theo}; who=names(mara); seat=lambda i:SEATS.get(next((k for k in SEATS if k in who[i]),'')); IDX={p:next((i for i,n in enumerate(who) if k in n),0) for k,p in SEATS.items()}
def same(tag):
    v={p.name:dict(cards=cards(p),banner=(p.nodes().get('hud.banner.turn') or {}).get('value')) for p in PAGES}; tell('story',tag+': who leads, on every page',**v); time.sleep(5.5); w=cards(ada)   # the watcher is five seconds behind
    c=[cards(p) for p in ALL]; any(x!=c[0] for x in c) and mara.problem(tag+': the pages differ '+str(c)[:200]); tell('story',tag+': the watcher a little later',ada=w,host=c[0]); w!=c[0] and ada.problem(tag+': the watcher sees something else')
same('two are behind'); [p.shot('a-crown') for p in PAGES]; crown(mara) or mara.problem('nobody wears a crown at '+str(lives(mara)))
def attack(p,victim,stop):
    n=0
    while not stop[0] and time.time()-T<900:
        g=p.game(); them=p.people(g); me=mine(p,g); vic=mine(victim)
        if not me or me.get('knocked_out') or not vic or vic.get('knocked_out'): p.send(op='wait',ms=300); continue
        p.send(op='click',id='btn.hud.spell.0'); lift=(0,.08,.16,.04)[n%4]; n+=1; dx=vic['pos'][0]-me['pos'][0]; cell=(vic['pos'][0],vic['pos'][1]-4-lift*abs(dx))
        if p.touch: a=math.atan2(cell[1]-(me['pos'][1]-7),dx); p.send(op='drag',**{'from':[333,157],'to':[333-math.cos(a)*115,157-math.sin(a)*115],'steps':4,'step_ms':20,'hold_end_ms':60})
        else: q=p.on_screen(g,cell); W,H=g['view']['size']; p.send(op='click_at',x=round(min(max(q[0],8),W-8)),y=round(min(max(q[1],90),H-120)),hold_ms=60)
        p.send(op='wait',ms=1100)
def hunt(i,tag,filmed=True):
    """This one is ahead: the others throw darts while it hurts itself, until it is down."""
    v=seat(i); l=lives(mara); before=l; lead=crown(mara); stop=[False]; rivals=[p for p in ALL if p is not v and IDX[p]<len(l) and l[IDX[p]]>0]
    cam=next((p for p in (nina,mara) if p is not v and (p not in rivals or len(rivals)>1)),None) if filmed else None
    def roll():
        k=0
        while not stop[0] and k<14: cam.film(f'{tag}-{k}',6000,120); k+=1
    th=[Thread(target=attack,args=(p,v,stop)) for p in rivals if p is not cam]+([Thread(target=roll)] if cam else []); [x.start() for x in th]; ok=v.send(op='knock_out',ms=80000,timeout_ms=100000).get('ok')
    if filmed: ada.film(tag+'-ada',9000,120)   # the watcher is five seconds behind
    else: time.sleep(3)
    stop[0]=True; [x.join() for x in th]
    tell('story',tag,victim=who[i],down=ok,crown_before=lead,before=before,after=lives(mara) if not over(mara) else 'over'); return ok
hunt((crown(mara) or [0])[0],'first-hunt'); time.sleep(3); same('after the first hunt'); [p.shot('after-the-first-hunt') for p in PAGES]
at_=round(time.time()-T); tell('nina','reloads',trial_s=at_); nina.send(op='film_loading',reload=True,name='reload',ms=5000,timeout_ms=90000); nina.until(lambda h,u:'match_hud' in h['screen'],30) or nina.problem('is not back after a reload at '+str(at_)); time.sleep(2); same('after the reload'); nina.shot('after-the-reload')
for k in range(9):
    if over(mara) or time.time()-T>600: break
    l=lives(mara); 
    if not l or sum(x>0 for x in l)<2: time.sleep(2); continue
    c=crown(mara); i=c[0] if c else l.index(max(l)); hunt(i,f'hunt-{k+2}',filmed=k<2); time.sleep(4)
over(mara) or all_give_up(mara,ALL[1:]); time.sleep(7); tell('story','the trial took',seconds=round(time.time()-T))
for p in PAGES: tell(p.name,'LIVES THAT CHANGED HANDS',taken=taken(p),names=who); p.shot('end')
logs=[full(p,'end') for p in (mara,theo)]; full(nina,'end'); logs[0]==logs[1] or mara.problem('two pages have different cast logs')
nina.send(op='drag',**{'from':[333,232],'to':[333,94],'steps':8,'step_ms':30,'hold_end_ms':250}); nina.send(op='wait',ms=800); nina.shot('end-scrolled')
par(lambda:replays(mara,'desktop'),lambda:'disabled' in (nina.nodes().get('btn.post.watch_replay') or {'flags':'disabled'})['flags'] or replays(nina,'phone',('at once','file')),lambda:(theo.click('btn.post.rematch'),theo.until(lambda h,u:'lobby_room' in h['screen'],30),theo.send(op='wait',ms=1500),tell('theo','a new room keeps the mode',style=(theo.nodes().get('select.lobby.play_style') or {}).get('value'),rules=theo.nodes().get('btn.lobby.toggle_rules')),theo.shot('new-room')))
MODE in str((theo.nodes().get('select.lobby.play_style') or {}).get('value')) or theo.problem('the new room does not keep the mode'); done(*PAGES)
