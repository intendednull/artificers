"""The second evening once more, on the version with the five helps. Do they really help?

The second evening of four friends. Each builds a spell from an idea, tries it, takes it into a match, changes it, and plays again."""
from second import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada)
SLOT={'host':3,'nina':0,'theo':0,'ada':0}; AIM={'host':None,'nina':-62,'theo':None,'ada':70}; B={}; GATE={k:0 for k in SLOT}
def workshop(p,name,size,idea): first_visit(p,name,'/',size); b=B[p.name]=Builder(p,idea); b.tap('station.hub.crafting'); p.send(op='wait',ms=900); return b
def choose(b,option):
    """The choice under the rail, for somebody who has noticed it."""
    a=b.p.send(op='select',id='select.craft.mat_param',option=option); b.taps+=2; b.state('chooses '+option+('' if a.get('ok') else ' FAILS'))
def over(b): return 'err.craft.budget' in b.p.nodes()
def cut(b):
    """Over budget: the tabs show the points. To the dearest one that isn't mine, and take back what can be taken back."""
    if not over(b): return
    p=b.p; n=b.taps; mine=SLOT[p.name]; h,u=b.state('OVER BUDGET'); cost={i:int((u[f'tab.craft.spell.{i}']['value'].split() or ['0'])[0]) for i in range(7) if u.get(f'tab.craft.spell.{i}',{}).get('value','—')[:1].isdigit()}
    b.say('what the tabs show',nodes=cost,errors=[d['label'] for k,d in u.items() if k.startswith('err.')])
    if len(cost)<7: p.problem('not every tab shows its points')
    for tab in sorted((i for i in cost if i!=mine),key=lambda i:-cost[i]):
        if not over(b): break
        b.tap(f'tab.craft.spell.{tab}'); h,u=b.state(f'opens spell {tab+1} with {cost[tab]} pts')
        for slot in range(9,-1,-1):
            k=f'slot.craft.rune.{slot}'
            if (u.get(k) or {}).get('label') not in ('Size','Power','Range','Duration','Force'): continue
            b.tap(k); p.send(op='wait',ms=500)
            while over(b) and 'disabled' not in (p.nodes().get('btn.craft.tune_down') or {'flags':'disabled'})['flags'] and k in p.nodes() and p.nodes()[k]['label']==u[k]['label']: b.tap('btn.craft.tune_down'); p.send(op='wait',ms=500)
            b.state(f'takes {u[k]["label"]} back in spell {tab+1}')
            if not over(b): break
    b.say('IS WITHIN THE BUDGET' if not over(b) else 'STILL OVER BUDGET',steps=b.taps-n); b.tap(f'tab.craft.spell.{mine}'); b.state('the points are gone from the tabs')
    if any(p.nodes()[f'tab.craft.spell.{i}']['value']!='—' for i in range(7)): p.problem('points stay on the tabs')
def practice(b,tag,casts=3):
    """From the Workshop to Practice, some casts at the dummy, and back to the Workshop."""
    p=b.p; b.tap('btn.craft.save_back'); p.send(op='wait',ms=1500); b.tap('station.hub.simulator','btn.title.sandbox'); p.until(lambda h,u:'match_hud' in h['screen'],40); p.send(op='wait',ms=2500); b.say(tag+' is in Practice')
    for k,lift in enumerate((.55,.75,.4)[:casts]):
        before=[(a.get('hp'),a.get('pos')) for a in p.people()]; p.cast(SLOT[p.name],f'{b.idea}-{tag}-practice-{k}',lift=lift,deg=AIM[p.name],power=.6 if AIM[p.name] is None else .5,ms=6000,every=300)
        b.say(f'{tag} cast {k+1} in Practice',before=before,after=[(a.get('hp'),a.get('pos')) for a in p.people()]); p.shot(f'{b.idea}-{tag}-practice-{k}')
    b.tap('btn.sandbox.craft'); p.until(lambda h,u:'spellcraft' in h['screen'],20); b.state(tag+' back in the Workshop')
def home(p):
    """Save & Back leads to where one came from: here to Practice."""
    if 'btn.practice.return_lab' in p.nodes(): p.click('btn.practice.return_lab'); p.until(lambda h,u:'station.hub.crafting' in u,20)
def acid(b,v):
    if v==1:
        b.tap('tab.craft.book.0','tab.craft.spell.3','btn.craft.clear_spell'); b.state('clears spell 4 of Ignis'); b.add('ball'); b.add('element','Acid'); b.add('explosive'); b.test('v1')
    else:   # "It digs a hole and most of the acid is in there." A burst that spills more.
        b.tap('slot.craft.rune.2'); b.state('selects Explode'); b.tap('btn.craft.clear_spell'); b.add('ball'); b.add('on_impact'); b.add('liquid','Acid'); b.add('explosive'); b.test('v2')
def trap(b,v):
    if v==1: b.tap('btn.craft.add_book'); b.state('a new book'); b.add('when_near'); b.add('explosive'); b.test('v1a'); b.add('gas'); b.test('v1',ms=14000,every=500)
    else: b.add('element','Acid'); b.test('v2a'); b.add('duration_up'); b.test('v2',ms=14000,every=500)
def push(b,v):
    if v==1: b.tap('btn.craft.add_book'); b.state('a new book'); b.add('force_up'); b.test('v1a'); b.add('explosive'); b.add('force_up'); b.test('v1')
    else: b.add('force_up'); b.add('force_up'); b.add('force_up'); b.test('v2')
def rain(b,v):
    if v==1: b.tap('btn.craft.add_book'); b.state('a new book'); b.add('airburst'); b.add('split'); b.test('v1a'); b.add('liquid','Acid'); b.test('v1')
    else: b.add('size_up'); b.test('v2')
def compare(b):
    """Which is better, the old one or the new one?"""
    p=b.p; b.tap('btn.craft.combos'); p.send(op='wait',ms=800); u=p.nodes(); b.say('My spell in Try combos',nodes={'btn.combo.mine':(u.get('btn.combo.mine') or {}).get('flags')}); b.tap('btn.combo.mine'); p.send(op='wait',ms=1000); u=p.nodes()
    b.say('compares old and new',nodes={k:(u[k]['label']+' | '+u[k]['value'])[:260] for k in ('btn.combo.a','btn.combo.b','readout.combo.rule','btn.combo.use') if k in u}); p.shot(b.idea+'-compare')
    if not u.get('btn.combo.a',{}).get('label','').startswith(('Saved','Ready-made')): p.problem('A is not the version from before')
    for k in 'ab': b.tap('btn.combo.'+k); p.film(f'{b.idea}-compare-{k}',6000,400); p.shot(f'{b.idea}-compare-fired-{k}')
    b.tap('btn.combo.use'); p.send(op='wait',ms=700); b.state('goes on with the new one')
WORK={'host':(mara,'Mara',None,'acid',acid),'nina':(nina,'Nina',(800,360),'trap',trap),'theo':(theo,'Theo',None,'push',push),'ada':(ada,'Ada',(844,390),'rain',rain)}
def at_once(f):
    def run(k):
        try: f(k)
        except Exception as e: WORK[k][0].problem('broke off: '+repr(e)); traceback.print_exc()
    t=[Thread(target=run,args=(k,)) for k in WORK]; [x.start() for x in t]; [x.join() for x in t]
def build(v):
    def one(k):
        p,name,size,idea,f=WORK[k]; b=workshop(p,name,size,idea) if v==1 else B[k]
        if v>1: b.tap('station.hub.crafting'); p.send(op='wait',ms=900); k==('host') and b.tap('tab.craft.spell.3'); b.state('comes back to change it')
        t,n=time.time(),b.taps; f(b,v); cut(b); b.say(f'VERSION {v} IS BUILT',steps=b.taps-n,took=round(time.time()-t)); v>1 and compare(b); practice(b,f'v{v}'); b.tap('btn.craft.save_back'); p.send(op='wait',ms=1500); home(p)
    return one
def turn_of():
    for p in ALL:
        h,u,_=p.look()
        if 'post_match' in h['modals']: return 'over',None
        if h['turn_phase']=='action' and h['whose_turn']=='Your Turn': return p,u
    return None,None
def match(v):
    """Own spell whenever it's ready, otherwise another. Who sees what their spell did?"""
    t=time.time(); own={k:[0,0,0] for k in WORK}   # turns, casts of the own spell, damage right after
    while time.time()-t<480:
        p,u=turn_of()
        if p=='over': break
        if p is None: time.sleep(.5); continue
        k=p.name; own[k][0]+=1; s=SLOT[k]; mine=(u.get(f'btn.hud.spell.{s}') or {}).get('value')=='ready'; before=[(a.get('hp'),a.get('pos')) for a in p.people()]
        if mine: own[k][1]+=1; p.cast(s,f'm{v}-{k}-own-{own[k][1]}',deg=AIM[k] if k!='nina' else -55,power=.85 if AIM[k] is None else .6,ms=6000,every=300)
        else: p.cast(next((i for i in (1,2,4,5,6,0) if (u.get(f'btn.hud.spell.{i}') or {}).get('value')=='ready' and i!=s),0),f'm{v}-{k}-t{own[k][0]}',power=.85,ms=2500,every=500)
        after=[(a.get('hp'),a.get('pos')) for a in p.people()]; lost=[(x[0] or 0)-(y[0] or 0) for x,y in zip(before,after)]
        if mine: own[k][2]+=sum(lost); tell(k,f'match {v}: own spell',turn=own[k][0],lost=lost,moved=[(y[1][0]-x[1][0],y[1][1]-x[1][1]) for x,y in zip(before,after) if x[1] and y[1]]); p.shot(f'm{v}-own-{own[k][1]}')
        p.learn([a[0] for a in before[1:]])
    tell('story',f'match {v} over',seconds=round(time.time()-t),own=own)
    if turn_of()[0]!='over':
        for p in ALL[1:]:
            if 'post_match' not in p.look()[0]['modals'] and 'btn.hud.pause' in p.nodes(): p.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm'); p.send(op='wait',ms=1200)
    mara.until(lambda h,u:'post_match' in h['modals'],30)
    for p in ALL: h,u,_=p.look(); tell(p.name,f'match {v}: what the summary says',nodes={k:(d['label']+' | '+d['value'])[:900] for k,d in u.items() if 'post' in k and not k.startswith('btn')}); p.shot(f'm{v}-summary')
    for p in (nina,ada):   # is the list of casts further down?
        p.send(op='scroll',at='list.post.stats',dy=160); p.send(op='wait',ms=500); p.shot(f'm{v}-summary-swiped')
def join(code):
    for p in ALL[1:]: p.send(op='open',path='/#p='+code); hello(p,WORK[p.name][1]); p.shot('in-the-party')
def together_in_a_room(v):
    if v==1: mara.click('station.hub.simulator','btn.party.open'); mara.type('input.party.name','Mara'); mara.click('btn.party.create'); B['code']=mara.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']; join(B['code']); mara.until(lambda h,u:'4/8' in u.get('badge.party.status',{'value':''})['value'],60)
    else: mara.click('station.hub.simulator','btn.party.open'); mara.send(op='wait',ms=800)
    mara.click('btn.party.play')
    for p in ALL: p.until(lambda h,u:'lobby_room' in h['screen'],40)
    if any('lobby_room' not in p.look()[0]['screen'] for p in ALL): [p.shot('not-in-the-room') for p in ALL]; mara.problem('not everybody is in the room: stopping'); done(*ALL)
    tell('story',f'room {v}',books=[(p.nodes().get(f'select.lobby.spellbook.{i}') or {}).get('value') for i,p in enumerate(ALL)]); start(*ALL)
for v in (1,2):
    at_once(build(v)); together_in_a_room(v); match(v)
    for p in ALL: p.click('btn.post.main_menu'); p.send(op='wait',ms=1500)
at_once(lambda k:(B[k].tap('station.hub.crafting'),WORK[k][0].send(op='wait',ms=900),B[k].state('the next morning')))
done(*ALL)
