"""Things that wait: a bomb with a long fuse and a burning cloud, still there when the next turn begins. Each seat plays a bot."""
from player import *
import threading
desk,phone=Player('host'),Player('nina',touch=True)
BOMB,FLAMES='ball.sticky.duration_up.duration_up.short_fuse.ball.explosive.size_up','ball.on_impact.gas.element-Fire.duration_up.duration_up'
def play(p,turned):
    first_visit(p,'Ilse','/',turned) if turned else hello(p,'Ilse')
    own_book(p,[BOMB,FLAMES,'ball.explosive'])
    p.click('station.hub.simulator','btn.title.quick_duel'); p.until(lambda h,u:'lobby_room' in h['screen'],30); tell(p.name,'plays with',book=p.nodes().get('select.lobby.spellbook.0',{}).get('value'))
    start(p)
    for n,(slot,name) in enumerate(((0,'bomb'),(1,'flames'),(2,'ball'),(0,'bomb-again'),(1,'flames-again'))):
        got=p.my_turn(90)
        if not got or 'post_match' in got[0]['modals']: break
        p.film(f'waits-{n}',3500,200); before=[a.get('hp') for a in p.people() if not a.get('you')]; p.cast(slot,f'{name}-{n}',power=.55); p.film(f'later-{n}',5000,250); p.learn(before)
    p.shot('end')
t=[threading.Thread(target=play,args=a) for a in ((desk,None),(phone,(844,390)))]; [x.start() for x in t]; [x.join() for x in t]; done(desk,phone)
