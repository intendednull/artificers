"""The Workshop's preview on low phones, with every kind of row above it. Nina has 800x360, Ada 667x375."""
from second import *
def low(size,idea):
    def go(p):
        first_visit(p,p.name.title(),'/',size)
        p.click('station.hub.crafting','btn.craft.add_book'); b=Builder(p,idea); where(b,'nothing selected')
        for card,choose in (('when_near',None),('explosive',None),('gas',None)): b.add(card,choose); where(b,card)
        b.test('trap',14000,500); where(b,'after the shot')
        b.add('element','Acid'); where(b,'element'); b.add('duration_up'); where(b,'duration_up')
    return go
def where(b,what):
    u=b.p.nodes(); b.say('WHERE: '+what,preview=(u.get('canvas.craft.testbox') or {}).get('bounds'),row=[k for k in u if k.startswith(('btn.craft.move_','btn.craft.tune_')) or k in ('btn.craft.shape','select.craft.mat_param')]); b.p.shot(f'{b.idea}-row-{what.replace(" ","-")}')
nina,ada=Player('nina',touch=True),Player('ada',touch=True)
people((low((800,360),'low'),nina),(low((667,375),'small'),ada))
