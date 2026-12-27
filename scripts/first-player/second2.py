"""Over budget: the points on the tabs, on a desktop and three phones. Liquid offers its choice, and At Peak has its apostrophe."""
from second import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo',touch=True),Player('ada',touch=True)
def one(name,size):
    def f(p):
        first_visit(p,name,'/',size); b=Builder(p,'tabs'); b.tap('station.hub.crafting'); p.send(op='wait',ms=900); b.tap('tab.craft.book.0','tab.craft.spell.3'); b.state('full book')
        b.add('explosive'); tabs=lambda: [(k[-1],d['label'],d['value'],d['bounds']) for k,d in sorted(p.nodes().items()) if k.startswith('tab.craft.spell.')]
        b.say('tabs over budget',nodes=tabs()); b.add('bounce'); b.say('tabs with an idle rune',nodes=tabs())
        b.tap('tab.craft.spell.1','btn.craft.clear_spell'); b.state('empties spell 2'); b.say('tabs after that',nodes=tabs())
        b.tap('btn.craft.add_book'); b.state('new book')
        c='card.craft.rune.liquid'; b.find('liquid',c); b.tap(c); p.send(op='wait',ms=500); b.tap('btn.craft.add_rune'); p.send(op='wait',ms=900); h=p.look()[0]; b.say('Liquid is added',nodes=dict(open=h.get('open_select'))); p.shot('liquid-choice')
        if h.get('open_select')!='select.craft.mat_param': p.problem('Liquid opened no choice')
        p.send(op='select',id='select.craft.mat_param',option='Acid'); b.state('takes Acid')
        c='card.craft.rune.airburst'; b.find('airburst',c); b.tap(c); p.send(op='wait',ms=600); p.shot('at-peak'); p.send(op='key',key='Escape')
    return f
people((one('Mara',None),mara),(one('Nina',(667,375)),nina),(one('Theo',(800,360)),theo),(one('Ada',(844,390)),ada))
