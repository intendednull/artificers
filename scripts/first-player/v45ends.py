"""Endings of a Live Trial: a reload just as it ends, a return after more than three minutes, and leaving."""
from hang import *
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); mara.H=720
room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None)))
def reload(p): Thread(target=lambda:p.send(op='reload',timeout_ms=60000)).start()
def reads(p,tag,limit=30):
    t=time.time(); last=None
    while time.time()-t<limit:
        h,u,_=p.look(); now_=(h['screen'],h['modals'],tuple(d['label']+' '+d['value'] for k,d in u.items() if 'toast' in k or 'winner' in k or 'highlight' in k or k=='hud.banner.turn'))
        if now_!=last: tell(p.name,tag+': reads',after_s=round(time.time()-t,1),screen=now_[0],modals=now_[1],texts=now_[2]); p.shot(f'{tag}-{round(time.time()-t)}s'); last=now_
        p.send(op='wait',ms=250)
def others(p): g=p.game(); return dict(lives=g.get('lives'),people=[(a.get('hp'),bool(a.get('knocked_out')),bool(a.get('you'))) for a in p.people(g)],roster={k:d['label']+' '+d['value'] for k,d in p.nodes().items() if k.startswith('hud.artificer.')})
def leave(p): p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=500); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm')
# 1: Theo leaves. Then Nina's page reloads, and Mara gives up while it does.
begin(mara,ALL,'Gallows Bridges',live=True); time.sleep(25); leave(theo); time.sleep(2); tell('host','after Theo has left',**others(mara)); mara.shot('theo-has-left'); theo.shot('theo-left')
before=len(nina.acks()); nina.post(op='reload',timeout_ms=60000); time.sleep(.6); leave(mara); tell('host','has given up while Nina reloads'); nina.answer(90); reads(nina,'reload as it ends',20); mara.until(lambda h,u:'post_match' in h['modals'],30); summary(mara,'ended'); back(ALL)
# 2: Nina comes back after more than three minutes.
begin(mara,ALL,'Gallows Bridges',live=True); t=time.time(); time.sleep(max(0,205-(time.time()-t))); tell('host','before Nina reloads late',**others(mara)); nina.post(op='reload',timeout_ms=60000); T=time.time(); gone=None; seen=[]
while time.time()-T<40:
    o=others(mara); key=json.dumps(o['lives'])+json.dumps(o['roster'])
    if not seen or seen[-1][1]!=key: seen.append((round(time.time()-T,1),key)); tell('host','the others see',after_s=seen[-1][0],**o); mara.shot(f'late-{round(time.time()-T)}s')
    time.sleep(.5)
nina.answer(90); reads(nina,'too late',8); leave(theo); mara.until(lambda h,u:'post_match' in h['modals'],40) or mara.problem('the trial does not end'); summary(mara,'late'); done(*ALL)
