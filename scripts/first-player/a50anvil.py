"""Three notices at once at the Runic Anvil, at a few window sizes, frame by frame: do they cover something, do they flash?"""
from a50 import *
mara,theo=Player('host'),Player('theo'); ready50(mara,theo); do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(theo,'Theo'); SAY="(() => { const a = (x) => window.__artificers_ui.act(x); return [%s]; })()"
FULL='You have 128 saved books, and that is all the space there is. Remove one of them to make room.'
THREE=f"a(JSON.stringify('LateReturn')), a({{ReplayImportFailed: 'Not a valid replay code (expected arrp1.… container)'}}), a({{Profile: {{Notice: '{FULL}'}}}})"
ALLN="(() => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return {screen: s.active_screen, modals: s.open_modals, view: [innerWidth, innerHeight], n: Object.fromEntries(Object.entries(s.nodes).filter(([, n]) => n.bounds).map(([k, n]) => [k, {l: n.label, b: [n.bounds.x, n.bounds.y, n.bounds.w, n.bounds.h].map(Math.round)}]))}; })()"
def hit(a,b): return min(a[0]+a[2],b[0]+b[2])-max(a[0],b[0])>1 and min(a[1]+a[3],b[1]+b[3])-max(a[1],b[1])>1
def notices(p,tag,what,count):
    def raise_(): r=js(p,SAY%what); tell(p.name,'raises '+tag,answer=r); p.film(tag,2200,100); 
    flash(p,tag,raise_); p.send(op='wait',ms=5500); js(p,SAY%what); p.send(op='wait',ms=350); s=js(p,ALLN); p.shot(tag); t={k:v for k,v in s['n'].items() if k.startswith('toast.')}; over_=[(a,b) for a,x in t.items() for b,y in s['n'].items() if a!=b and hit(x['b'],y['b']) and not b.startswith(('screen','panel.craft','canvas'))]; out_=[k for k,x in t.items() if x['b'][1]+x['b'][3]>s['view'][1] or x['b'][0]+x['b'][2]>s['view'][0]]
    tell(p.name,'NOTICES '+tag,view=s['view'],notices=t,cover=over_,outside=out_); (len(t)!=count) and p.problem(f'{tag}: {len(t)} notices'); over_ and p.problem(f'{tag}: lie over {over_[:4]}'); p.send(op='wait',ms=6000); left=[k for k in p.nodes() if k.startswith('toast.')]; left and p.problem(f'{tag}: still there {left}')
mara.click('station.hub.crafting'); mara.send(op='wait',ms=1500)
def own():
    """As a player gets them: a link that cannot be opened here, and a shared spell."""
    tell('host','what the Anvil offers',nodes=[k for k in mara.nodes() if k.startswith('btn.')]); js(mara,"(location.hash='#spell=1.nonsense',1)"); 'btn.craft.export' in mara.nodes() and mara.click('btn.craft.export'); mara.send(op='wait',ms=500); mara.shot('own-notices'); tell('host','own notices',n={k:d['label'] for k,d in mara.nodes().items() if 'toast' in k}); mara.send(op='key',key='Escape'); mara.send(op='wait',ms=3000)
    'btn.craft.cancel' in mara.nodes() or (mara.click('station.hub.crafting'),mara.send(op='wait',ms=1200))
do(own)
for w,h in ((1280,720),(1024,600),(1920,1080),(800,600)): mara.send(op='viewport',w=w,h=h); mara.send(op='wait',ms=900); do(notices,mara,f'three-{w}x{h}',THREE,3)
mara.send(op='viewport',w=1280,h=720); mara.send(op='wait',ms=800); do(notices,mara,'one',f"a({{Profile: {{Notice: '{FULL}'}}}})",1)
def full():
    for _ in range(7): 'btn.craft.add_book' in mara.nodes() and mara.click('btn.craft.add_book'); mara.send(op='wait',ms=400)
    notices(mara,'three-many-books',THREE,3); 'btn.craft.cancel' in mara.nodes() and mara.click('btn.craft.cancel'); mara.send(op='wait',ms=900); mara.shot('left'); home(mara) if 'home' in globals() else None
do(full); done(mara,theo)
