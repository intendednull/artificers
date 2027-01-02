"""The first minutes of somebody new: signs in the Lab, the throw, the painted stone. Pictures, and what is checked."""
from player import *
device=sys.argv[2]; p=Player('visitor',device!='desktop')
def wait(ms=250): p.send(op='wait',ms=ms)
def shot(tag,ms=250): wait(ms); p.shot(tag); return p.ui()[1]
def hint(): return p.game().get('cast_hint')
def expect(what,ok,**more):
    tell('visitor','ok '+what if ok else 'NOT '+what,**more)
    if not ok: p.problem(what)
def signs(): return {k:(v['label'],v['flags'],v['bounds']) for k,v in p.nodes().items() if k in('btn.hub.practice','btn.hub.combos')}
def spelled(i): return 'selected' in signs().get(i,('','',''))[1]
def turn(limit=70): return p.my_turn(limit)
def throw(power,tag,ms=1400): log=p.cast(0,tag,lift=.5,power=power,ms=ms,every=200); wait(300); return log
def page(path='/'):
    p.send(op='open',path=path)
    if device=='small': p.send(op='cutouts',side=44,bottom=21)
try:
    page(); hello(p,'Mica'); wait(1500)
    if device=='small': p.send(op='cutouts',side=44,bottom=21)
    shot('lab',800); expect('both signs are spelled out',spelled('btn.hub.practice') and spelled('btn.hub.combos'),signs=signs())
    if not p.touch:
        p.send(op='hold',keys=['KeyA'],ms=1500); shot('lab-at-the-anvil',500)
    p.click('btn.hub.combos'); wait(1200); shot('combos'); expect('the examples are open','btn.combo.use' in p.nodes())
    p.click('btn.combo.back'); wait(300); shot('after-back'); p.click('btn.craft.cancel'); wait(900)
    shot('lab-one-used'); expect('one sign is an icon',spelled('btn.hub.practice') and not spelled('btn.hub.combos') and len(signs())==2,signs=signs())
    p.click('btn.hub.practice'); wait(2500); shot('practice'); expect('Practice is open','match_hud' in p.ui()[0]['screen'])
    p.click('btn.practice.return_lab'); wait(1800); shot('lab-both-used'); expect('both are icons',len(signs())==2 and not spelled('btn.hub.practice'),signs=signs())
    p.click('station.hub.crafting'); wait(900); 
    for _ in range(4):
        if p.nodes()['btn.craft.add_book']['bounds'].count(',')==3: break
        p.send(op='scroll',at='tab.craft.book.0' if p.nodes()['tab.craft.book.0']['bounds'].count(',')==3 else 'tab.craft.book.4',dy=90)   # the list of books on a low phone
    p.click('btn.craft.add_book'); wait(600)
    if p.touch: p.send(op='scroll',at='slot.craft.rune.0',dy=-200)
    wait(300); shot('new-book')
    u=p.nodes(); expect('a new book suggests one rune','btn.craft.suggest' in u,node=u.get('btn.craft.suggest'))
    p.click('btn.craft.suggest'); wait(700); u=shot('new-book-taken'); expect('it is gone, and can be undone','btn.craft.suggest' not in u and 'Undo' in json.dumps(u.get('btn.craft.clear_spell',u.get('select.craft.more',{}))),undo=u.get('btn.craft.clear_spell'))
    p.click('btn.craft.cancel'); wait(300)
    if 'btn.discard.confirm' in p.nodes(): p.click('btn.discard.confirm')
    wait(900)
    p.click('station.hub.simulator'); wait(300); p.click('btn.title.quick_duel'); wait(600)
    if 'btn.lobby.start_match' in p.nodes():
        if 'disabled' in p.nodes()['btn.lobby.start_match']['flags']: p.click('btn.lobby.toggle_ready')
        p.click('btn.lobby.start_match')
    turn(); shot('turn-1-how',500); tell('visitor','hint',hint=hint())
    p.cast(0,'weak',power=.3,ms=1400,every=200,deg=66); wait(300); turn(); wait(500)
    shot('turn-2-farther',200); h=hint(); expect('the card says how to throw farther','farther' in json.dumps(h),hint=h)
    p.click('btn.hud.spell.2'); g=p.game(); a,b,_,_=p.aim(); q=1 if b[0]>a[0] else -1
    if not p.touch: p.send(op='hover',x=round(a[0]+q*200),y=round(a[1]-330))
    wait(300); shot('open-throw',0); p.film('glimpse',3600,120)
    p.click('btn.hud.touch.pass','btn.hud.touch.pass') if p.touch else p.send(op='wait',ms=100)
    if not p.touch: p.until(lambda h,u:h['whose_turn']!='Your Turn' or h['turn_phase']!='action',30)
    wait(900); turn(); p.click('btn.hud.spell.1'); wait(500); shot('paint',200); h=hint(); expect('the card says drag to paint','Drag to paint' in json.dumps(h),hint=h)
    p.film('paint-card',1700,200)
    g=p.game(); a,b,_,_=p.aim(); W,H=g['view']['size']; s=1 if b[0]>a[0] else -1
    x,y=a[0]+s*max(90,W*.2),a[1]-20   # clear of the stick
    p.film('stroke',2600,200,dict(op='drag',**{'from':[round(x),round(y)],'to':[round(x+s*110),round(y-45)],'steps':10,'step_ms':60}))
    turn(); p.click('btn.hud.spell.1'); wait(500); shot('paint-known',200); h=hint(); expect('no painting card after a stroke','Drag to paint' not in json.dumps(h),hint=h)
    throw(.95,'long',2400); turn(); wait(500); shot('after-long',200); h=hint(); expect('no card after a long throw','farther' not in json.dumps(h),hint=h)
    p.film('no-glimpse',3600,240)
    turn(); p.click('btn.hud.utility'); g=p.game(); a,b,_,_=p.aim(); q=1 if b[0]>a[0] else -1
    if not p.touch: p.send(op='hover',x=round(a[0]+q*160),y=round(a[1]-20))
    shot('gust-aim',300); p.film('gust',1800,120,dict(op='drag',**{'from':[round(p.game()['view']['size'][0]*.5),150],'to':[round(p.game()['view']['size'][0]*.5-q*90),160],'steps':5,'step_ms':40}) if p.touch else dict(op='click_at',x=round(a[0]+q*160),y=round(a[1]-20),hold_ms=80))
    u=p.nodes(); tell('visitor','after the gust',utility=u.get('btn.hud.utility'),spell=u.get('btn.hud.spell.0'))
    if p.touch:
        turn(); p.click('btn.hud.touch.pass'); u=shot('tap-again',500); expect('Pass asks for a second tap','Tap again' in json.dumps(u['btn.hud.touch.pass']))
        wait(2200); p.send(op='click',id='btn.hud.touch.pass'); p.send(op='click',id='btn.hud.touch.pass')
        u=shot('passed',50); expect('it says Passed','Passed' in json.dumps(u.get('hud.toast.callout',{})),callout=u.get('hud.toast.callout'))
    p.click('btn.hud.pause'); p.click('btn.pause.forfeit')
    if 'btn.forfeit.confirm' in p.nodes(): p.click('btn.forfeit.confirm')
    p.until(lambda h,u:'btn.post.main_menu' in u,15); wait(900); p.click('btn.post.main_menu'); wait(900)
    p.send(op='reload',timeout_ms=120000); wait(1500)
    shot('next-day'); expect('the icons stay',len(signs())==2 and not spelled('btn.hub.practice'),signs=signs())
    # Somebody who played before there were signs.
    p.send(op='eval',js="for (const k of Object.keys(localStorage)) if (/sign_|first_visit|matches|threw_far|has_painted/.test(k)) localStorage.removeItem(k); localStorage.setItem('artificers.has_cast.v1','1'); 1")
    p.send(op='reload',timeout_ms=120000); wait(1500); shot('returning'); expect('a returning player sees no signs',not signs(),signs=signs())
except Exception as err:
    import traceback; traceback.print_exc(); p.problem(str(err)); shot('stuck')
done(p)
