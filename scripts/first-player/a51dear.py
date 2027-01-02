"""Try swap with a rune that costs more than the book has left: what does one read, does B still fire, can it be kept?"""
from a51 import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); ready51(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(nina,'Nina','/',(667,375)); nina.H=375
OPT="(() => { let o = window.__artificers_ui.options('%s'); return (typeof o === 'string' ? JSON.parse(o) : o)?.map(x => x.label); })()"
def rail(p): return [d['label'] for k,d in sorted(p.nodes().items()) if k.startswith('slot.craft.rune.') and d['label'] not in ('(empty)','')]
def pts(p): return {k:(d['label']+' | '+d['value'])[:140] for k,d in p.nodes().items() if 'budget' in k or 'points' in k or 'pts' in d['value'] or k in ('readout.combo.rule','err.craft.budget')}
def see(p,tag):
    u=p.nodes(); g=lambda k:(u.get(k) or {}); tell(p.name,'SWAP '+tag,rune=g('select.combo.rune').get('value'),becomes=g('select.combo.lesson').get('value'),A=g('btn.combo.a').get('value') or g('btn.combo.a').get('label'),B=g('btn.combo.b').get('value') or g('btn.combo.b').get('label'),rule=g('readout.combo.rule'),keep=g('btn.combo.use').get('flags'),error=g('err.craft.budget'),box={k:d['label']+' | '+d['value'] for k,d in u.items() if 'testbox' in k}); p.shot('swap-'+tag)
def anvil(p): 'btn.craft.try_swap' in p.nodes() or (p.click('station.hub.crafting'),p.send(op='wait',ms=1500)); p.click('tab.craft.book.0') if 'tab.craft.book.0' in p.nodes() else None; p.click('tab.craft.spell.0'); p.send(op='wait',ms=600)
def run(p):
    anvil(p); was=rail(p); p.click('btn.craft.try_swap'); p.send(op='wait',ms=700); dear=None
    for o in js(p,OPT%'select.combo.lesson') or []:
        if o not in ('Seek','Explode','Volcano','Pull','Shatter','Warp','Split'): continue
        p.send(op='select',id='select.combo.lesson',option=o); p.send(op='wait',ms=400); u=p.nodes(); tell(p.name,'costs',option=o,rule=u['readout.combo.rule']['value'],keep=u['btn.combo.use']['flags'])
        if 'disabled' in u['btn.combo.use']['flags']: dear=o; break
    dear or p.problem('nothing is too dear'); see(p,'too-dear'); p.film('too-dear-fires',3000,300,dict(op='click',id='btn.combo.b')); p.send(op='click',id='btn.combo.use',force=True); p.send(op='wait',ms=600); see(p,'pressed'); p.touch or (p.send(op='key',key='KeyK'),p.send(op='wait',ms=500),see(p,'key-k'))
    p.click('btn.combo.next'); p.send(op='wait',ms=500); see(p,'the-next-one'); p.click('btn.combo.back'); p.send(op='wait',ms=700); rail(p)==was or p.problem(f'afterwards the spell is {rail(p)}'); u=p.nodes(); tell(p.name,'put back',undo=(u.get('btn.craft.clear_spell') or {}).get('label'),points=pts(p)); p.shot('put-back'); p.click('btn.craft.cancel'); p.send(op='wait',ms=900); h=p.look()[0]; 'title' in h['screen'] and h['modals'] in ('none','') or p.problem('leaving asks '+h['modals'])
both((do,run,mara),(do,run,nina)); done(*ALL)
