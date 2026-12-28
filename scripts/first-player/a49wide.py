"""The long errors at a desk, in every window that leads into a room or takes a code. Nothing may stick out of the window; at three sizes, and on a phone once."""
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
def codes(p):
    p.click('station.hub.crafting','btn.craft.paint_item'); p.send(op='wait',ms=900); p.click('btn.anvil.import'); p.send(op='wait',ms=700); p.type('input.import.code','not a code'); p.click('btn.import.confirm'); p.send(op='wait',ms=500); inside(p,'import-item','Not a valid item icon code'); p.click('btn.import.cancel'); p.send(op='wait',ms=500); reload(p)
    p.click('station.hub.crafting'); p.send(op='wait',ms=900); u=p.nodes(); tell(p.name,'the Anvil offers',nodes=[k for k in u if 'import' in k or 'book' in k]); k=next((x for x in ('btn.craft.import','btn.craft.import_code','btn.craft.books_import') if x in u),None)
    if k: p.click(k); p.send(op='wait',ms=700); p.type('input.import.code','bsb1.AAAAAAAA'); p.click('btn.import.confirm'); p.send(op='wait',ms=500); inside(p,'import-old-book','older 4-spell format'); p.click('btn.import.cancel')
    reload(p); p.click('station.hub.simulator','btn.title.replay_import'); p.send(op='wait',ms=700); p.click('btn.import.confirm'); p.send(op='wait',ms=500); inside(p,'import-replay','Paste a replay code'); p.type('input.import.code','arrp1.AAAA'); p.click('btn.import.confirm'); p.send(op='wait',ms=1500); inside(p,'import-bad-replay',''); p.click('btn.import.cancel'); home(p)
def one(p,name,size): first_visit(p,name,'/',size); p.H=size[1] if size else 720; do(rooms,p); do(codes,p)
def versions(h,g): i=p2p_host(h); old(g,'rtc'); reload(g); p2p_join(g); accept(h,answer(g,i)); both((expect,g,'guest','You and the host have different versions',60),(expect,h,'host','You and your guest have different versions',60)); inside(g,'p2p-guest','You and the host'); inside(h,'p2p-host','You and your guest'); h.click('btn.p2p.close'); home(g); new(g)
mara.send(op='reload',timeout_ms=60000); both((do,one,theo,'Theo',None),(do,one,nina,'Nina',(640,360))); mara.look(); do(versions,theo,mara); home(theo); do(versions,mara,theo); [do(home,p) for p in (mara,theo)]; tell('story','LOOKED AT',tags=sorted(set(SAW))); done(mara,nina,theo)
