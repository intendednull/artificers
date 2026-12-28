"""A first look at the second evening: four ideas, the first naive version of each, and what the Workshop and Practice say about it."""
from second import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True)
def workshop(p,name,size,idea): first_visit(p,name,'/',size); b=Builder(p,idea); b.tap('station.hub.crafting'); p.send(op='wait',ms=900); return b
def compare_and_practice(b):
    p=b.p
    if 'btn.craft.combos' in p.nodes(): b.tap('btn.craft.combos'); p.send(op='wait',ms=900); b.state('opens Try combos')
    u=p.nodes(); b.say('sees in Try combos',nodes={k:(d['label']+' | '+d['value'])[:140] for k,d in u.items() if 'combo' in k})
    if 'btn.combo.mine' in u: b.tap('btn.combo.mine'); p.send(op='wait',ms=1200); u=p.nodes(); b.say('presses My spell',nodes={k:(d['label']+' | '+d['value'])[:160] for k,d in u.items() if 'combo' in k}); p.film(b.idea+'-compare',4000,300); p.shot(b.idea+'-compare')
    if 'btn.combo.back' in p.nodes(): b.tap('btn.combo.back')
    b.tap('btn.craft.save_back'); p.send(op='wait',ms=1500); b.say('saved',screen=p.look()[0]['screen'],modals=p.look()[0]['modals']); p.shot(b.idea+'-saved')
    p.send(op='open',path='/'); p.send(op='wait',ms=1500); b.tap('station.hub.simulator'); p.send(op='wait',ms=600); p.shot(b.idea+'-simulator')
    if 'btn.title.sandbox' not in p.nodes(): return p.problem('no Practice there')
    b.tap('btn.title.sandbox'); p.until(lambda h,u:'match_hud' in h['screen'],40); p.send(op='wait',ms=2500); u=p.nodes(); b.say('is in Practice',nodes={k:(d['label']+' | '+d['value'])[:90] for k,d in u.items() if 'sandbox' in k or 'spell.0' in k or 'practice' in k}); p.shot(b.idea+'-practice')
    for k,lift in enumerate((.15,.35)):
        before=[a.get('hp') for a in p.people()]; p.cast(0,f'{b.idea}-practice-{k}',lift=lift,power=.7,ms=5000,every=250); b.say('casts in Practice',before=before,after=[a.get('hp') for a in p.people()]); p.shot(f'{b.idea}-practice-cast-{k}')
def acid(p):
    b=workshop(p,'Mara',None,'acid'); b.state('opens the Workshop')
    # Her own idea goes in place of a spell she doesn't use, in the book she plays: all 100 points are spent there.
    b.tap('tab.craft.book.0','tab.craft.spell.3'); b.state('takes spell 4 of Ignis'); b.tap('btn.craft.clear_spell'); b.state('clears it')
    b.add('ball'); b.add('element','Acid'); b.add('explosive'); b.test('first'); b.add('power_up'); b.add('size_up'); b.test('stronger'); compare_and_practice(b)
def trap(p):
    b=workshop(p,'Nina',(800,360),'trap'); b.tap('btn.craft.add_book'); b.state('a new book'); b.tap('filter.craft.category.trigger'); b.state('looks at the triggers')
    b.add('proximity'); b.test('ball-near'); b.tap('filter.craft.category.all') if 'filter.craft.category.all' in p.nodes() else None
    b.add('explosive'); b.add('gas'); b.test('with-gas'); compare_and_practice(b)
def push(p):
    b=workshop(p,'Theo',None,'push'); b.tap('btn.craft.add_book'); b.state('a new book'); b.add('force_up'); b.test('force'); b.add('explosive'); b.add('force_up'); b.test('blast'); compare_and_practice(b)
def rain(p):
    b=workshop(p,'Ada',(844,390),'rain'); b.tap('btn.craft.add_book'); b.state('a new book'); b.add('airburst'); b.add('split'); b.test('split'); b.add('liquid','Acid'); b.test('liquid'); compare_and_practice(b)
people((acid,mara),(trap,nina),(push,theo),(rain,ada))
