"""Zephyr: does somebody new find "fog, then dart"? The lobby card, the Workshop, and what comes of trying it in turns and Live."""
from five import *
mara,nina=Player('host'),Player('nina',touch=True)
def rivals(p): return [a.get('hp') for a in p.people() if not a.get('you')]
def own(p): return [(a.get('hp'),a.get('stain')) for a in p.people() if a.get('you')]
def person(p,name,size):
    try:
        first_visit(p,name,'/',size)
        # What the Workshop says about the two spells.
        p.click('station.hub.crafting'); p.send(op='wait',ms=700); p.click('tab.craft.book.4')
        for k in (0,3):
            p.click(f'tab.craft.spell.{k}'); p.send(op='wait',ms=2500); u=p.nodes(); tell(p.name,f'workshop spell {k+1}',stats={i:(u[i]['label'],u[i]['value']) for i in ('tab.craft.spell.%d'%k,'readout.craft.spell_stats','readout.craft.wait_note') if i in u}); p.shot(f'workshop-spell-{k+1}')
            p.send(op='hover',id=f'tab.craft.spell.{k}'); p.send(op='wait',ms=900); p.shot(f'workshop-tip-{k+1}')
        # By turns: fog on the first turn, the dart on the second, then the dart at the water.
        lobby(p,'Zephyr'); go(p)
        for n,(slot,what,deg) in enumerate(((0,'fog',None),(3,'dart-after-fog',None),(0,'fog-again',None),(0,'fog-3',None),(0,'fog-4',None),(3,'dart-at-water',-38))):
            m=mine(p)
            if not m: tell(p.name,'turns: over'); break
            v=m[1][f'btn.hud.spell.{slot}']['value']; b,o=rivals(p),own(p)
            if v!='ready': tell(p.name,what+' rests',value=v); slot=0
            if n==1: p.shot('before-the-dart')
            p.cast(slot,'turns-'+what,deg=deg,ms=4500,every=250); tell(p.name,'turns '+what,rival=[b,rivals(p)],own=[o,own(p)])
        # Live: both at the rival at once, as the card says; then a step back and slightly up.
        lobby(p,'Zephyr',live=True); go(p); p.send(op='wait',ms=1500)
        for n,(back,deg,gap) in enumerate(((0,None,0),(0,None,300),(350,10,0),(350,10,300),(0,10,0),(700,10,0))):
            if not p.until(lambda h,u:u.get('btn.hud.spell.3',{}).get('value')=='ready' and u.get('btn.hud.spell.0',{}).get('value')=='ready',45): tell(p.name,'live: never ready again'); break
            at=p.aim(0.)
            if not at: tell(p.name,'live: nobody to aim at'); p.send(op='wait',ms=4000); continue
            a,bb,angle,far=at; W,H=p.game()['view']['size']; right=bb[0]>a[0]
            aimed=angle if deg is None else math.radians(-deg if right else deg-180)
            def shoot(slot):
                p.send(op='click',id=f'btn.hud.spell.{slot}')
                if p.touch: x,y=W*.5,H*.42; p.send(op='drag',**{'from':[x,y],'to':[x-math.cos(aimed)*110,y-math.sin(aimed)*110],'steps':4,'step_ms':25})
                else: p.send(op='click_at',x=round(min(max(a[0]+math.cos(aimed)*260,60),W-60)),y=round(min(max(a[1]+math.sin(aimed)*260,90),H-120)),hold_ms=50)
            b,o=rivals(p),own(p); shoot(0)
            if back:
                if p.touch: p.send(op='hold',id='hold.hud.touch.'+('left' if right else 'right'),ms=back)
                else: p.send(op='key',key='KeyA' if right else 'KeyD',hold_ms=back)
            if gap: p.send(op='wait',ms=gap)
            shoot(3); p.film(f'live-{n+1}-back{back}-{"straight" if deg is None else "up"}',2500,150); tell(p.name,f'live try {n+1}',back=back,deg=deg,gap=gap,far=round(far),rival=[b,rivals(p)],own=[o,own(p)]); p.shot(f'live-{n+1}-after')
            if 'post_match' in p.look()[0]['modals']: break
    except Exception as e: p.problem('broke off: '+repr(e)); traceback.print_exc()
t=[Thread(target=person,args=a) for a in ((mara,'Mara',None),(nina,'Nina',(800,360)))]
[x.start() for x in t]; [x.join() for x in t]; done(mara,nina)
