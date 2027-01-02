"""One browser, several tabs, a match in turns: a second tab, by the address, by the link of the room and of the party; play on; close the first; go on in the second; reload both; browser closed and opened; a watcher in the second tab."""
from a53 import *
mara,two,nina=Player('host'),Player('theo'),Player('nina',touch=True); ALL=(mara,two,nina); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); code=party(mara,((nina,'Nina',(800,360)),)); lobby(mara,(mara,nina)); choose(mara,'select.lobby.turn_timer','30s'); choose(mara,'select.lobby.sudden_death','Off'); mara.click('btn.lobby.copy_link'); mara.send(op='wait',ms=500); link=js(mara,'window.__copied') or ''; room='/'+link.split('/',3)[-1]; tell('story','the links',room=re.sub(r'[A-Z0-9]{6,}','…',room)); start(mara,nina); auto(nina,'pass'); time.sleep(2)
def plays(p,tag):
    """A turn of one's own, with a cast that the friend sees."""
    a=nina.game().get('cast_seq'); p.my_turn(60) or p.problem(tag+': never has a turn'); p.cast(0,tag,ms=2500,every=400); time.sleep(2); b=nina.game().get('cast_seq'); tell(p.name,'PLAYS '+tag,seen_by_friend=[a,b]); a!=b or p.problem(tag+': the friend saw no cast')
def second():
    for how,path in (('the address','/'),('the link of the room',room),('the link of the party','/#p='+code)):
        t=how.split()[-1]+('' if how!='the address' else ''); s=tab(two,path,'second-by-'+t); must(two,False,'second tab by '+how); portal(two,t) if how=='the address' else None; front(mara,'first-after-'+t); must(mara,True,'first tab after '+how); plays(mara,'first-plays-'+t); two.send(op='shut'); time.sleep(1)
def go_on():
    tab(two,'/','second-again',4); mara.send(op='shut'); time.sleep(1); front(two,'the-first-is-closed'); time.sleep(8); front(two,'eight-seconds-later'); portal(two,'the first is closed'); s=sees(two); tell('theo','DOES ANYTHING LEAD BACK?',now=s); two.send(op='reload',timeout_ms=60000); must(two,True,'the second after a reload'); two.shot('second-in-the-seat'); plays(two,'second-plays'); same(two,nina,'second')
def both_reload():
    tab(mara,'/','first-opened-again',5); must(mara,False,'the first, opened again'); front(two,'second-still'); must(two,True,'the second while the first loads')
    def r(p,s): time.sleep(s); p.send(op='reload',timeout_ms=60000)
    both((r,two,0),(r,mara,.05)); time.sleep(4); a=front(mara,'both-reloaded-first'); b=front(two,'both-reloaded-second'); n=[sits(p) for p in (mara,two)]; tell('story','BOTH RELOADED',first=n[0],second=n[1]); sum(n)==1 or mara.problem(f'after both reload, {sum(n)} tabs sit in the match'); p=mara if n[0] else two; p.send(op='front'); plays(p,'after-both-reloads')
def closed():
    for p in (mara,two): p.send(op='shut')
    time.sleep(6); nina.shot('friend-while-the-browser-is-closed'); tell('nina','the friend sees',**sees(nina)); tab(mara,'/','browser-opened-again',6); must(mara,True,'the browser opened again'); plays(mara,'after-the-browser-was-closed'); same(mara,nina,'closed')
def watcher():
    tab(two,'/','tab-to-watch',5); u=two.nodes(); w='btn.party.watch' in u; tell('theo','CAN WATCH?',offered=w,party={k:(d['label'],d['value']) for k,d in u.items() if 'party' in k})
    if not w: two.click('station.hub.simulator') if 'station.hub.simulator' in u else None; two.send(op='wait',ms=600); w='btn.party.watch' in two.nodes()
    if w: two.click('btn.party.watch'); time.sleep(5); front(two,'watches'); two.send(op='reload',timeout_ms=60000); time.sleep(4); front(two,'watcher-reloaded'); must(two,False,'the watcher after a reload')
    front(mara,'first-beside-a-watcher'); must(mara,True,'the player beside the watcher'); mara.send(op='reload',timeout_ms=60000); must(mara,True,'the player after a reload, beside the watcher'); plays(mara,'beside-the-watcher')
def dots():
    nina.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'); mara.send(op='front'); mara.until(lambda h,u:'post_match' in h['modals'],40); mara.send(op='wait',ms=900); mara.click('btn.post.export_replay'); mara.send(op='wait',ms=900); mara.shot('export'); tell('host','THE CODE',value=(mara.nodes().get('readout.share.code') or {}).get('value'),off=(mara.nodes().get('btn.post.export_replay') or {}).get('flags')); front(two,'second-tab-at-the-end')
do(second); do(go_on); do(both_reload); do(closed); do(watcher); do(dots); done(*ALL)
