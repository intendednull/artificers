"""The tight spots of the Workshop on three phones: the top row, the filters, the books. With a book of one's own, and then with the row of tuning buttons."""
from second import *
mara,nina=Player('host'),Player('nina',touch=True)
def f(p):
    first_visit(p,'Nina','/',(667,375)); b=Builder(p,'tight')
    for w,h in ((667,375),(579,375),(844,390),(640,360)):   # 579: what 44 px cutouts leave of 667
        p.send(op='viewport',w=w,h=h); p.send(op='open',path='/'); p.send(op='wait',ms=1500); b.tap('station.hub.crafting'); p.send(op='wait',ms=900); b.state(f'{w} as it opens')
        if w==667: b.tap('btn.craft.add_book')
        b.state(f'{w} own book'); u=p.nodes(); b.say(f'{w} buttons',nodes={k:d['bounds'] for k,d in u.items() if k.startswith(('filter.craft','tab.craft.book','btn.craft.add_book','btn.craft.books','btn.craft.duel'))})
        for k in ('filter.craft.category.delivery','filter.craft.category.trigger','filter.craft.category.enhancement'): b.tap(k); b.state(f'{w} {k.split(".")[-1]}')
        b.tap('btn.craft.save_back'); p.send(op='wait',ms=1000)
people((f,nina))
