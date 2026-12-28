"""One match in turns and one Live Trial between three people who cast, on a desk and a phone, with a watcher, a reload and the replay. Do all pages tell the same story?"""
from a48 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); SIT=(mara,nina,theo); ready(*ALL)
for p in ALL: p.send(op='downloads')
mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(640,360)))); ada.click('station.hub.crafting')
def watching():
    'btn.craft.cancel' in ada.nodes() and ada.click('btn.craft.cancel'); ada.until(lambda h,u:'btn.party.watch' in u,40) or ada.problem('is not offered to watch'); 'btn.party.watch' in ada.nodes() and ada.click('btn.party.watch'); on(ada,'match_hud',40,'ada-watches')
def compare(tag):
    s={p.name:state(p) for p in SIT}; e={p.name:p.nodes().get('readout.post.winner',{}).get('value') for p in ALL}; L={p.name:p.nodes().get('list.post.stats',{}).get('value') for p in SIT}; tell('story',tag+': DO ALL AGREE',winner=e,stats=L,states=s); len(set(e.values()))==1 and len(set(L.values()))==1 or mara.problem(tag+': the pages tell different stories')
def finish(tag):
    for p in (nina,theo):
        if 'post_match' not in p.look()[0]['modals'] and 'btn.hud.pause' in p.nodes(): give_up(p,tag+'-gives-up')
    [p.until(lambda h,u:'post_match' in h['modals'] and 'Artificer' in (u.get('readout.post.winner') or {'value':''})['value'],80) or p.problem(tag+': no real result') for p in ALL]; time.sleep(1); [p.shot(tag+'-summary') for p in ALL]; compare(tag)
lobby(mara,SIT); choose(mara,'select.lobby.turn_timer','20s'); start(*SIT); time.sleep(2); watching(); t=time.time(); n=0; last=None
while time.time()-t<330 and n<12:
    over_=False
    for p in SIT:
        h=p.look()[0]
        if 'post_match' in h['modals']: over_=True; break
        if h['turn_phase']=='action' and h['whose_turn']=='Your Turn' and last!=(p.name,p.game().get('turn')):
            last=(p.name,p.game().get('turn')); before=[a.get('hp') for a in p.people()]; p.cast((2,5,0,6,3)[n%5],f'turn-{n}',power=.8,ms=4500,every=400); p.learn(before[1:]); n+=1; n==6 and (nina.send(op='reload',timeout_ms=60000),on(nina,'match_hud',40,'nina-reloads-in-turns'))
    if over_: break
    time.sleep(.3)
finish('turns'); path,code_=export(mara,'turns'); mara.click('btn.post.watch_replay'); watch_through(mara,'turns at once'); out(mara); back((nina,theo,ada)); path and (reopen_file(mara,path,'turns from the file'),out(mara)); [os.remove(os.path.join(mara.d,'files',f)) for f in (os.listdir(mara.d+'/files') if os.path.isdir(mara.d+'/files') else [])]
ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.play_style','Live Trial'); mara.click('btn.lobby.add_bot'); mara.send(op='wait',ms=900); start(*SIT); time.sleep(2); watching(); t=time.time(); n=0
while time.time()-t<130 and not any('post_match' in p.look()[0]['modals'] for p in SIT):
    for p in SIT:
        m=mine(p)
        if m and not m.get('knocked_out') and p.aim(.25): p.cast((0,2,5)[n%3],f'live-{n}',power=.8,live=True,ms=1200,every=300)
        n+=1
    if n in (12,13,14): nina.send(op='reload',timeout_ms=60000); on(nina,'match_hud',40,'nina-reloads-in-the-trial')
finish('live'); mara.click('btn.post.watch_replay'); watch_through(mara,'live at once'); done(*ALL)
