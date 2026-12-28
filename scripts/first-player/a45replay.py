"""A Live Trial of three, to its end. Then its replay: at once, from the file, from the code, on a desktop and on a phone."""
from a45 import *
mara,nina,theo=Player('host'),Player('nina',touch=True),Player('theo'); ALL=(mara,nina,theo); mara.H=720
for p in ALL: p.send(op='eval',js=CLIP,onload=True); p.send(op='downloads')
mara.send(op='reload',timeout_ms=60000); room(mara,((nina,'Nina',(667,375)),(theo,'Theo',None)),BOOK); begin(mara,ALL,'Gallows Bridges',live=True); began=time.time(); mara.shot('trial-begins'); start_=state(mara)
def fire(p,slot):
    them=[a for a in p.people() if not a.get('you') and not a.get('knocked_out')]
    if them and mine(p): do=shoot(p,slot,(them[0]['pos'][0],them[0]['pos'][1]-8)); do and p.send(**do)
n=0
while time.time()-began<75: fire(ALL[n%3],n%3); n+=1; time.sleep(1.2)
tell('story','the trial so far',seconds=round(time.time()-began),state=state(mara)); [p.shot('before-the-end') for p in (mara,nina)]
for p in (nina,theo): p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=500); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm'); time.sleep(3)
mara.until(lambda h,u:'post_match' in h['modals'],60) or mara.problem('no summary'); final=state(mara); [p.shot('summary') for p in ALL]; tell('host','the match as played',begin=start_,end=final,post=post(mara)); nina.until(lambda h,u:'post_match' in h['modals'],30); tell('nina','the match as played',post=post(nina))
path,code=export(mara,'desktop'); mara.click('btn.post.watch_replay'); a=watch_through(mara,'at once'); out(mara)
if path: b=reopen_file(mara,path,'from the file'); out(mara); a[1]==b[1] or mara.problem('the file shows another cast log')
if code: c=reopen_code(mara,code,'from the code'); out(mara)
if 'btn.post.watch_replay' in nina.nodes():
    export(nina,'phone'); nina.click('btn.post.watch_replay'); watch_through(nina,'phone, at once'); out(nina); path and (reopen_file(nina,path,'phone, the file of the desktop'),out(nina))
else: nina.problem('no replay offered to the one who gave up')
done(*ALL)
