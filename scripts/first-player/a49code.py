"""Import Code on phones, through every door, and its longest message: a shelf of 128 books that takes no more."""
from a49 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); ready49(*ALL); do=step(theo); SAW=[]
ALLN="(() => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); return {top: s.open_modals[s.open_modals.length - 1], n: Object.fromEntries(Object.entries(s.nodes).filter(([k, n]) => n.bounds).map(([k, n]) => [k, {t: n.error_text ?? n.label, b: [n.bounds.x, n.bounds.y, n.bounds.w, n.bounds.h].map(Math.round)}]))}; })()"
def inside(p,tag,text):
    was=(640,360) if p.touch else (1280,720)
    for w,h,c in ((640,360,59),(667,375,44),(640,360,0)) if p.touch else ((1024,600,0),(1920,1080,0),(1280,720,0)):
        p.send(op='viewport',w=w,h=h); p.touch and p.send(op='cutouts',side=c,bottom=21 if c else 0); p.send(op='wait',ms=700); p.shot(f'{tag}-{w}-{c}'); s=js(p,ALLN); N=s['n']; m=(N.get(s['top']) or {}).get('b'); E={k:v for k,v in N.items() if k.startswith('err.')}; bad=[]
        if not any(text in v['t'] for v in E.values()): bad.append('does not say '+text)
        if not m: bad.append('no window')
        else:
            M=[k for k in N if k.startswith(('err.','btn.p2p','btn.create','btn.join','btn.import','input.create','input.join','input.p2p','input.import','select.create','readout.p2p','badge.p2p'))]
            for k in M:
                b=N[k]['b']
                if b[0]<m[0] or b[0]+b[2]>m[0]+m[2] or b[1]<m[1] or b[1]+b[3]>m[1]+m[3]: bad.append(f'{k} {b} sticks out of {m}')
                if not k.startswith('err.'): bad+=[f'{e} and {k} lie over each other' for e,v in E.items() if cross(v['b'],b) and not p.touch]
            if m[0]<0 or m[1]<0 or m[0]+m[2]>w or m[1]+m[3]>h: bad.append(f'the window {m} is not whole on the screen')
        SAW.append(tag); tell(p.name,f'WIDE {tag} {w}x{h}',window=m,errors={k:[v['t'],v['b']] for k,v in E.items()},bad=bad); bad and p.problem(f'{tag} {w}: '+'; '.join(bad[:4]))
    p.touch and p.send(op='cutouts',side=0)
def rooms(p):
    p.click('station.hub.simulator','btn.title.create_room'); p.send(op='wait',ms=700); js(p,'(window.__down=true,1)'); p.click('btn.create.confirm'); p.until(lambda h,u:'btn.create.retry' in u,60); inside(p,'create-no-server','Could not reach the relay'); p.type('input.create.player_name',''); p.click('btn.create.confirm'); p.send(op='wait',ms=500); inside(p,'create-two','Enter a display name'); p.type('input.create.player_name',p.name); js(p,'(window.__down=false,1)'); p.click('btn.create.cancel'); home(p)
def swipe_to(p,node,frm):
    for _ in range(10):
        if ',' in (p.nodes().get(node) or {'bounds':'none'})['bounds']: return True
        p.send(op='drag',**{'from':frm,'to':[frm[0],max(20,frm[1]-110)],'steps':8,'step_ms':25}); p.send(op='wait',ms=400)
    p.shot('never-finds-'+node.replace('.','-')); tell(p.name,'finds no '+node); return False
def wrong(p,code,tag,text): p.send(op='wait',ms=700); p.type('input.import.code',code); p.click('btn.import.confirm'); p.send(op='wait',ms=1200); inside(p,tag,text); 'btn.import.cancel' in p.nodes() and p.click('btn.import.cancel'); p.send(op='wait',ms=500)
def phone():
    p=nina; first_visit(p,'Nina','/',(640,360)); p.H=360
    p.click('station.hub.simulator','btn.title.replay_import'); wrong(p,'arrp1.AAAA','phone-replay','Invalid replay'); reload(p)
    p.click('station.hub.customize'); p.send(op='wait',ms=1200); u=p.nodes(); tell(p.name,'the Mirror offers',nodes=[k for k in u if 'wardrobe' in k][:40])
    if swipe_to(p,'btn.wardrobe.import',[500,250]): p.click('btn.wardrobe.import'); wrong(p,'not a code','phone-skin','Not a valid skin code')
    reload(p); p.click('station.hub.crafting'); p.send(op='wait',ms=1200)
    for x in ([270,320],[180,200],[390,300],[520,250]):
        if swipe_to(p,'btn.craft.paint_item',x): break
    p.click('btn.craft.paint_item'); p.send(op='wait',ms=1000); p.shot('the-little-anvil')
    if swipe_to(p,'btn.anvil.import',[320,250]): p.click('btn.anvil.import'); wrong(p,'not a code','phone-item','Not a valid item icon code')
def shelf():
    p=theo; first_visit(p,'Theo'); p.click('station.hub.crafting'); p.send(op='wait',ms=1200); p.click('btn.craft.export'); p.send(op='wait',ms=900); 'btn.share.copy' in p.nodes() and p.click('btn.share.copy'); p.send(op='wait',ms=600); code=js(p,'window.__copied'); tell(p.name,'a good code',chars=len(code or '')); 'btn.share.close' in p.nodes() and p.click('btn.share.close'); n=0
    while n<135 and 'btn.craft.add_book' in p.nodes() and 'disabled' not in p.nodes()['btn.craft.add_book']['flags']: p.send(op='click',id='btn.craft.add_book'); n+=1
    u=p.nodes(); p.shot('the-full-shelf'); tell(p.name,'the shelf',added=n,books=(u.get('btn.craft.books') or {}).get('value'),toasts=[d['label'] for k,d in u.items() if 'toast' in k or k.startswith('err')]); p.click('btn.craft.import'); wrong(p,code,'full-shelf','You have 128 saved books')
both((do,phone),(do,shelf)); done(nina,theo)
