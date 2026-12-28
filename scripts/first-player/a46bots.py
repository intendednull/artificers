"""A new player finds the second Live mode in Create Room on a phone, on both sizes, and plays it with bots to its own end."""
from a46 import *
mara,nina,ada=Player('host'),Player('nina',touch=True),Player('ada',touch=True)
for p in (mara,nina,ada): note(p)
mara.send(op='reload',timeout_ms=60000)
def find(p,name,size):
    if size: first_visit(p,name,'/',size); p.H=size[1]
    p.click('station.hub.simulator'); p.send(op='wait',ms=700); p.shot('simulator'); p.click('btn.title.create_room'); p.send(op='wait',ms=700); p.shot('create-room'); tell(p.name,'Create Room says at first',mode=p.nodes().get('select.create.mode'),line=p.nodes().get('readout.create.mode'))
    p.click('select.create.mode'); p.send(op='wait',ms=600); p.shot('the-modes'); a=p.send(op='select',id='select.create.mode',option=MODE); a.get('ok') or p.problem('cannot choose the mode: '+str(a.get('error'))[:200]); p.send(op='wait',ms=500); p.shot('mode-chosen'); tell(p.name,'and then',line=p.nodes().get('readout.create.mode'))
    p.click('btn.create.confirm'); p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('no room'); p.send(op='wait',ms=1500); lobby_words(p,'new room'); tell(p.name,'the room plays',style=(p.nodes().get('select.lobby.play_style') or {}).get('value'),rules=p.nodes().get('btn.lobby.toggle_rules')); p.shot('room')
    p.click('select.lobby.play_style'); p.send(op='wait',ms=600); p.shot('styles-in-the-room'); p.send(op='select',id='select.lobby.play_style',option=MODE); p.send(op='wait',ms=500)
def play(p,name,size,bots):
    find(p,name,size)
    for _ in range(bots): p.click('btn.lobby.add_bot'); p.send(op='wait',ms=900)
    p.shot('room-with-bots'); start(p); t=time.time(); n=0; tell(p.name,'the trial begins',names=names(p),cards=cards(p)); seen=0
    while time.time()-t<480 and not over(p):
        s=(0,2,5,6)[n%4]; g=p.game(); me=mine(p,g)
        if me and not me.get('knocked_out') and p.aim(.25):
            a=p.aim((.1,.25,.4)[n%3]); p.send(op='click',id=f'btn.hud.spell.{s}'); W,H=g['view']['size']; ang=a[2] if a else 0
            do=dict(op='drag',**{'from':[W*.5,H*.42],'to':[W*.5-math.cos(ang)*100,H*.42-math.sin(ang)*100],'steps':5,'step_ms':30}) if p.touch else dict(op='click_at',x=round(min(max(a[0][0]+math.cos(ang)*220,300),1200)),y=round(min(max(a[0][1]+math.sin(ang)*220,110),600)),hold_ms=60)
        else: do=None
        if p is mara: do and p.send(**do); p.send(op='wait',ms=2500)
        else: p.film(f'play-{n:02d}',3000,200,do)
        n+=1
    tell(p.name,'the trial is over',seconds=round(time.time()-t)); p.send(op='wait',ms=1500); tell(p.name,'LIVES THAT CHANGED HANDS',taken=taken(p)); tell(p.name,'the whole course',lives=[(e['tick'],''.join(str(c[0])+('*' if c[1] else '') + ' ' for c in e['cards'])) for e in history(p) if e['cards']][:120]); p.shot('summary'); full(p,'bots')
    if p.touch: p.send(op='drag',**{'from':[size[0]*.5,size[1]*.62],'to':[size[0]*.5,size[1]*.25],'steps':8,'step_ms':30,'hold_end_ms':250}); p.send(op='wait',ms=800); p.shot('summary-scrolled')
def one(a):
    p=a[0]
    try:
        play(*a)
        if p is nina: replays(p,'phone')
        else:
            p.click('btn.post.rematch'); p.until(lambda h,u:'lobby_room' in h['screen'],30) or p.problem('no new room'); p.send(op='wait',ms=1500); s=(p.nodes().get('select.lobby.play_style') or {}).get('value'); tell(p.name,'after New Room',style=s,rules=p.nodes().get('btn.lobby.toggle_rules')); p.shot('new-room'); MODE in str(s) or p.problem('the new room plays '+str(s))
    except Exception as e: p.problem('broke off: '+repr(e)[:300]); traceback.print_exc()
t=[Thread(target=one,args=(a,)) for a in ((nina,'Nina',(667,375),3),(ada,'Ada',(640,360),2))]; [x.start() for x in t]; [x.join() for x in t]; one((mara,'Mara',None,3)); done(mara,nina,ada)
