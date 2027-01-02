"""The Anvil with quick hands, without a party: does any button rest that a person wants right away?"""
from a52 import *
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); ready52(*ALL); from a52feelsrc import OPENED; [p.send(op='eval',js=OPENED,onload=True) for p in ALL]; do=step(mara); mara.send(op='reload',timeout_ms=60000); first_visit(nina,'Nina','/',(568,320))
def forge(p):
    lab(p); p.click('station.hub.crafting'); p.send(op='wait',ms=1200); js(p,'(window.__opened.splice(0),window.__dead.splice(0),1)')
    for i in range(7): p.click(f'tab.craft.spell.{i}')
    tell(p.name,'slots',at=(p.nodes().get('readout.craft.spell') or {}).get('value')); p.click('tab.craft.spell.0'); p.send(op='wait',ms=400); a=rail_(p)
    p.click('btn.craft.clear_spell'); b=rail_(p); p.click('btn.craft.clear_spell'); c=rail_(p); tell(p.name,'CLEAR AND UNDO',before=a,cleared=b,undone=c); c==a or p.problem(f'Undo right after Clear: {c}')
    p.click('btn.craft.try_swap','btn.combo.next','btn.combo.next','btn.combo.back'); p.click('btn.craft.try_swap','btn.combo.use','btn.craft.clear_spell'); tell(p.name,'SWAPPED AND UNDONE',same=rail_(p)==a); rail_(p)==a or p.problem('Undo swap does nothing')
    p.click('btn.craft.export'); 'btn.share.close' in p.nodes() and p.click('btn.share.close'); p.shot('anvil'); lab_=p.nodes(); p.click('btn.craft.cancel'); p.send(op='wait',ms=700); h=p.look()[0]; tell(p.name,'LEFT THE ANVIL',screen=h['screen'],modals=h['modals'])
    o=js(p,'window.__opened') or []; tell(p.name,'WINDOWS the Anvil',opened=len(o),rested=[(e['to'],{k:v for k,v in e['rest'].items() if v is not None}) for e in o if any(v is not None for v in e['rest'].values())]); dead(p,'the Anvil')
def rail_(p): p.send(op='wait',ms=250); return [d['label'] for k,d in sorted(p.nodes().items()) if k.startswith('slot.craft.rune.')]
[do(forge,p) for p in ALL]; done(*ALL)
