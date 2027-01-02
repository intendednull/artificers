"""Practice on the smallest phone with cutouts: one picture, and a finger on the lower edge of the paint choice."""
from player import *
p=Player('visitor',True)
p.send(op='open',path='/'); hello(p,'Mica'); p.send(op='cutouts',side=44,bottom=21); p.send(op='wait',ms=1500)
p.click('btn.hub.practice'); p.until(lambda h,u:'match_hud' in h['screen'],20); p.send(op='wait',ms=1500); p.shot('practice')
u=p.nodes(); x,y,w,h=map(float,u['select.sandbox.paint_mat']['bounds'].split(','))
if 'btn.hud.touch.pass' in u: p.problem('Pass is still there')
p.send(op='click_at',x=round(x+w*.8),y=round(y+h-6)); p.send(op='wait',ms=600); p.shot('choosing'); tell('visitor','after a tap on the lower edge',ui=p.ui()[2][:400]); done(p)
