"""Somebody comes back: old profiles, then sixty books, on a phone and on a desktop."""
from player import *
import glob
desk,phone=Player('host'),Player('nina',touch=True); ROW='tab.codex.book.'
def rows(s,u=None): u=u or s.nodes(); return [(u[k]['label'],u[k]['value']) for k in sorted((k for k in u if k.startswith(ROW)),key=lambda k:int(k[len(ROW):]))]
def in_hub(s):
    s.send(op='open',path='/'); hello(s,'Rune')
def bring(s,path):
    """Settings, Profile, Import, and take the file's creations."""
    s.click('station.hub.simulator','btn.hub.menu','badge.title.profile_preview'); a=s.send(op='file',id='btn.profile.import',path=path)
    if not a.get('ok'): return s.problem('import '+path+': '+a.get('error','')[:150])
    got=s.until(lambda h,u:'btn.profile.replace' in u or any(k.startswith('err.') for k in u),15); s.shot('import-'+os.path.basename(path)[:-11])
    if not got or 'btn.profile.replace' not in got[1]: return s.problem('no preview for '+path)
    tell(s.name,'preview',says=got[1].get('readout.profile.summary',{}),help=got[1].get('readout.profile.help',{}))
    s.click('btn.profile.replace','btn.profile.confirm_replace'); s.send(op='wait',ms=1500); s.click('btn.settings.close')
def my_books(s,tag):
    s.click('station.hub.crafting'); s.shot('workshop-'+tag); t=s.taps; s.click('btn.craft.books'); u=s.nodes(); l=rows(s,u); s.shot('books-'+tag)
    tell(s.name,'books '+tag,count=u.get('readout.codex.count',{}).get('label'),names=[a for a,_ in l][:8],total=len(l),edited=sum('edited' in b for _,b in l)); return l
for s,turned in ((desk,None),(phone,(800,360))):
    if turned: first_visit(s,'Rune','/',turned)
    else: in_hub(s)
    for f in sorted(glob.glob('played/tests/profiles/*.artificers'),key=lambda f:'back-from' in f):
        tag=os.path.basename(f)[:-11]; bring(s,f); before=my_books(s,tag); s.click('btn.codex.close','btn.craft.cancel'); s.send(op='wait',ms=1500)
        in_hub(s); after=my_books(s,tag+'-reloaded')
        if before!=after: s.problem(f'{tag}: the list differs after a reload')
        s.click('btn.codex.close','btn.craft.cancel')
    # The last profile has 62 books. Find one far down, work on it, take it into a match.
    l=my_books(s,'sixty')
    if len(l)<20: s.problem('sixty books are not there'); continue
    far=len(l)-6; start_taps=s.taps; t=time.time()
    for n in range(40):
        u=s.nodes(); b=u.get(ROW+str(far),{}).get('bounds','none')
        if b!='none' and int(b.split(',')[1])<(330 if turned else 640): break
        seen=[k for k in u if k.startswith(ROW) and u[k]['bounds']!='none']; s.send(op='scroll',at=seen[len(seen)//2],dy=200)
    tell(s.name,f'found book {far} of {len(l)}',swipes=n,seconds=round(time.time()-t,1)); s.shot('sixty-far')
    s.click(ROW+str(far)); s.type('input.codex.name','Moth Lantern'); s.click('btn.codex.copy'); s.shot('sixty-copy'); s.click('btn.codex.up'); s.click('btn.codex.remove'); s.shot('sixty-removed'); s.click('btn.codex.undo'); s.shot('sixty-undone')
    now=rows(s); tell(s.name,'after copy, up, remove, undo',near=[a for a,_ in now][max(0,far-2):far+4],taps=s.taps-start_taps)
    s.click('btn.codex.close','btn.craft.save_back','station.hub.simulator','btn.title.quick_duel'); s.until(lambda h,u:'lobby_room' in h['screen']); u=s.nodes(); tell(s.name,'the lobby takes',book=u.get('select.lobby.spellbook.0',{}).get('value')); s.shot('lobby')
    s.click('select.lobby.spellbook.0'); s.shot('lobby-picker')
    # A backup of all of them: what does the page say, and what after a second press?
    in_hub(s); s.click('station.hub.simulator','btn.hub.menu','badge.title.profile_preview'); s.shot('profile-sixty')
    for n in (1,2,3):
        s.click('btn.profile.export'); s.send(op='wait',ms=2500); u=s.nodes(); s.shot(f'export-{n}'); tell(s.name,f'backup, press {n}',says={k:(v['label']+' | '+v['value'])[:200] for k,v in u.items() if 'readout.profile' in k or 'toast' in k or 'err.' in k or k=='btn.profile.export'})
done(desk,phone)
