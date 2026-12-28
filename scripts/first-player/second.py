"""Shared by the stories of the second evening: somebody who knows the basics turns an idea into a spell of their own."""
from player import *
from threading import Thread
import traceback
class Builder:
    """One person in the Workshop. Counts taps, and writes down what the Workshop says after each."""
    def __init__(s,p,idea): s.p=p; s.idea=idea; s.taps=0; s.t=time.time(); s.n=0
    def say(s,what,**more): tell(s.p.name,f'{s.idea}: {what}',taps=s.taps,seconds=round(time.time()-s.t),**more)
    def tap(s,*ids):
        for i in ids: s.p.click(i); s.taps+=1
    def state(s,what):
        """What stands on the screen after a step."""
        s.p.send(op='wait',ms=700); h,u,_=s.p.look(); v=lambda k:(u.get(k) or {}).get('value')
        rail=[(d['label'],d['value']) for k,d in sorted(u.items()) if k.startswith('slot.craft.rune.') and d['label']!='(empty)']
        s.say(what,rail=rail,price=v('meter.craft.spell_budget'),left=v('meter.craft.book_budget'),says=(u.get('readout.craft.spell_stats') or {}).get('label'),wait=v('readout.craft.spell_stats'),note=(u.get('readout.craft.wait_note') or {}).get('label'),
              errors=[d['label']+' '+d['value'] for k,d in u.items() if k.startswith('err.') or 'toast' in k],open_select=h.get('open_select'),save=(u.get('btn.craft.save_back') or {}).get('flags'))
        s.n+=1; s.p.shot(f'{s.idea}-{s.n:02d}-{what[:24].replace(" ","-").replace("/","")}'); return h,u
    def add(s,card,choose=None):
        """Tap a card, read it, press Add. If a choice opens, take one."""
        c='card.craft.rune.'+card
        s.find(card,c)
        s.tap(c); s.p.send(op='wait',ms=500); s.p.shot(f'{s.idea}-card-{card}'); 
        if 'btn.craft.add_rune' in s.p.nodes(): s.tap('btn.craft.add_rune')
        else: s.say(f'{card} offers no Add')
        s.p.send(op='wait',ms=500); h=s.p.look()[0]
        if h.get('open_select')=='select.craft.mat_param':
            if choose: s.p.send(op='select',id='select.craft.mat_param',option=choose); s.taps+=1
            else: s.p.send(op='key',key='Escape')
        return s.state('adds '+card+(' '+choose if choose else ''))
    def find(s,card,c):
        n=0
        """Swipes through the list until the card is there."""
        seen=lambda u:(u.get(c) or {}).get('bounds','none')!='none'
        for n in range(16):
            u=s.p.nodes()
            if seen(u): break
            cards=[k for k,v in u.items() if k.startswith('card.craft.rune.') and v['bounds']!='none']
            if not cards: return s.p.problem('no cards at all')
            s.p.send(op='scroll',at=cards[len(cards)//2],dy=-3000 if n==0 else 150); s.taps+=1; s.p.send(op='wait',ms=300)
        else: s.p.problem('never finds '+card)
        if n: s.say(f'swiped for {card}',times=n)
    def test(s,name,ms=5000,every=250):
        """Watches the little practice picture."""
        if 'btn.craft.testbox_reset' in s.p.nodes(): s.tap('btn.craft.testbox_reset')
        u=s.p.nodes().get('canvas.craft.testbox',{}); b=[int(x) for x in u.get('bounds','').split(',')] if ',' in u.get('bounds','') else None
        do=dict(op='click_at',x=b[0]+round(b[2]*.72),y=b[1]+round(b[3]*.55)) if b else None
        s.p.film(f'{s.idea}-{name}',ms,every,do); s.taps+=1; s.say('has fired in the little picture',readout=(s.p.nodes().get('canvas.craft.testbox') or {}).get('value')); s.p.shot(f'{s.idea}-fired-{name}')
def people(*parts):
    """Everybody at once, each on a page of their own."""
    def run(f,p):
        try: f(p)
        except Exception as e: p.problem('broke off: '+repr(e)); traceback.print_exc()
    t=[Thread(target=run,args=a) for a in parts]; [x.start() for x in t]; [x.join() for x in t]; done(*[p for _,p in parts])
