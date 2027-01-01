"""Try swap at the Runic Anvil, as somebody does who sees the button for the first time: on a desk and on a phone."""
from a51 import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); ready51(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(nina,'Nina','/',(667,375)); nina.H=375
OPT="(() => { let o = window.__artificers_ui.options('%s'); return (typeof o === 'string' ? JSON.parse(o) : o)?.map(x => x.label); })()"
def rail(p): return [d['label'] for k,d in sorted(p.nodes().items()) if k.startswith('slot.craft.rune.') and d['label'] not in ('(empty)','')]
def pts(p): return {k:(d['label']+' | '+d['value'])[:140] for k,d in p.nodes().items() if 'budget' in k or 'points' in k or 'pts' in d['value'] or k in ('readout.combo.rule','err.craft.budget')}
def see(p,tag):
    u=p.nodes(); g=lambda k:(u.get(k) or {}); tell(p.name,'SWAP '+tag,rune=g('select.combo.rune').get('value'),becomes=g('select.combo.lesson').get('value'),A=g('btn.combo.a').get('value') or g('btn.combo.a').get('label'),B=g('btn.combo.b').get('value') or g('btn.combo.b').get('label'),rule=g('readout.combo.rule'),keep=g('btn.combo.use').get('flags'),error=g('err.craft.budget'),box={k:d['label']+' | '+d['value'] for k,d in u.items() if 'testbox' in k}); p.shot('swap-'+tag)
def anvil(p): 'btn.craft.try_swap' in p.nodes() or (p.click('station.hub.crafting'),p.send(op='wait',ms=1500)); p.click('tab.craft.book.0') if 'tab.craft.book.0' in p.nodes() else None; p.click('tab.craft.spell.0'); p.send(op='wait',ms=600)
def run(p):
    anvil(p); p.shot('anvil'); was=rail(p); tell(p.name,'the spell',runes=was,points=pts(p),buttons=[k+' '+d['label'] for k,d in p.nodes().items() if k.startswith('btn.craft')])
    p.click('btn.craft.try_swap'); p.send(op='wait',ms=900); see(p,'opens'); tell(p.name,'what can be swapped',runes=js(p,OPT%'select.combo.rune'),into=js(p,OPT%'select.combo.lesson')); u=p.nodes(); W,H=size(p); off=[k for k,d in u.items() if k.startswith(('btn.combo','select.combo','readout.combo')) and ',' in d['bounds'] and (lambda b:b[0]<0 or b[1]<0 or b[0]+b[2]>W+1 or b[1]+b[3]>H+1)(list(map(int,d['bounds'].split(','))))]; off and p.problem('not whole on the screen '+str(off))
    for side in 'ab': p.film('fires-'+side,3500,250,dict(op='click',id='btn.combo.'+side)); see(p,'fired-'+side)
    for _ in range(2): p.click('btn.combo.next'); p.send(op='wait',ms=700)
    see(p,'two-further'); p.film('the-third',2500,250); p.click('btn.combo.back'); p.send(op='wait',ms=700); rail(p)==was or p.problem(f'Put back leaves {rail(p)} instead of {was}'); p.shot('put-back')
    # Another rune, and one that is too dear.
    p.click('btn.craft.try_swap'); p.send(op='wait',ms=700); runes=js(p,OPT%'select.combo.rune') or []
    len(runes)>1 and (p.send(op='select',id='select.combo.rune',option=runes[0]),p.send(op='wait',ms=700),see(p,'another-rune')); dear=None
    for o in js(p,OPT%'select.combo.lesson') or []:
        p.send(op='select',id='select.combo.lesson',option=o); p.send(op='wait',ms=250)
        if 'disabled' in (p.nodes().get('btn.combo.use') or {'flags':''})['flags']: dear=o; break
    tell(p.name,'the first one that is too dear',option=dear); see(p,'too-dear')
    if dear:
        p.send(op='click',id='btn.combo.use',force=True); p.send(op='wait',ms=600); see(p,'too-dear-pressed'); p.film('too-dear-fires',2500,300,dict(op='click',id='btn.combo.b')); p.touch or (p.send(op='key',key='KeyK'),p.send(op='wait',ms=500),see(p,'too-dear-key-k'))
    p.click('btn.combo.back'); p.send(op='wait',ms=700); rail(p)==was or p.problem(f'after the dear one {rail(p)}')
    # Keep, undo, keep again, save, reload.
    def keep(tag): p.click('btn.craft.try_swap'); p.send(op='wait',ms=700); name=(p.nodes().get('select.combo.lesson') or {}).get('value'); p.click('btn.combo.use'); p.send(op='wait',ms=800); r=rail(p); tell(p.name,'KEPT '+tag,into=name,runes=r,undo=(p.nodes().get('btn.craft.clear_spell') or {}).get('label'),points=pts(p)); p.shot('kept-'+tag); r!=was or p.problem(tag+': Keep B changes nothing'); return r
    new=keep('first'); p.click('btn.craft.clear_spell'); p.send(op='wait',ms=700); p.shot('undone'); rail(p)==was or p.problem(f'Undo swap leaves {rail(p)}'); tell(p.name,'after the undo',button=(p.nodes().get('btn.craft.clear_spell') or {}).get('label'))
    # Kept but not saved: a reload forgets it, or asks?
    keep('not-saved'); p.send(op='reload',timeout_ms=60000); p.send(op='wait',ms=1500); hello(p,'Nina'); anvil(p); tell(p.name,'after a reload without Save',runes=rail(p),books=[d['label'] for k,d in p.nodes().items() if 'tab.craft.book' in k],modals=p.look()[0]['modals']); p.shot('reload-without-save')
    if rail(p)==was: new=keep('second')
    p.click('btn.craft.save_back'); p.send(op='wait',ms=1500); p.shot('saved'); p.send(op='reload',timeout_ms=60000); p.send(op='wait',ms=1500); p.click('station.hub.crafting'); p.send(op='wait',ms=1500); p.click('tab.craft.spell.0'); p.send(op='wait',ms=600); r=rail(p); tell(p.name,'after Save and a reload',runes=r,books=[(d['label'],d['flags']) for k,d in p.nodes().items() if 'tab.craft.book' in k]); p.shot('saved-and-reloaded'); r==new or p.problem(f'the saved spell is {r}, not {new}')
    # Leaves with a comparison open, without keeping.
    p.click('btn.craft.try_swap'); p.send(op='wait',ms=700); p.click('btn.combo.next'); p.send(op='key',key='Escape') if not p.touch else p.click('btn.combo.back'); p.send(op='wait',ms=600); p.click('btn.craft.cancel'); p.send(op='wait',ms=900); h=p.look()[0]; tell(p.name,'leaves without keeping',screen=h['screen'],modals=h['modals']); 'title' in h['screen'] and h['modals'] in ('none','') or p.problem('leaving asks about changes that nobody made'); p.shot('left')
both((do,run,mara),(do,run,nina)); done(*ALL)
