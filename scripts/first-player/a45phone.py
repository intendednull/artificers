"""The phone wins a Live Trial of over half a minute. Its replay: at once, from its own file, from the code."""
from a45 import *
mara,nina=Player('host'),Player('nina',touch=True); mara.H=720
nina.send(op='eval',js=CLIP,onload=True); nina.send(op='downloads')
room(mara,((nina,'Nina',(667,375)),),()); begin(mara,(mara,nina),'Gallows Bridges',live=True); t=time.time(); n=0
while time.time()-t<40: nina.send(op='click',id=f'btn.hud.spell.{(0,2,5)[n%3]}'); x,y=333,157; nina.send(op='drag',**{'from':[x,y],'to':[x+100,y+40],'steps':5,'step_ms':30,'hold_end_ms':150}); n+=1; time.sleep(3)
mara.click('btn.hud.pause','btn.pause.forfeit'); mara.send(op='wait',ms=500); 'btn.forfeit.confirm' in mara.nodes() and mara.click('btn.forfeit.confirm')
nina.until(lambda h,u:'post_match' in h['modals'],60) or nina.problem('no summary'); nina.send(op='wait',ms=1500); nina.shot('summary'); tell('nina','the match as played',state=state(nina),post=post(nina)); tell('host','who gave up',post=post(mara)); mara.shot('gave-up')
path,code=export(nina,'phone'); nina.click('btn.post.watch_replay'); a=watch_through(nina,'phone at once'); out(nina)
if path: b=reopen_file(nina,path,'phone from the file'); out(nina); a==b or nina.problem('the file ends differently')
if code: c=reopen_code(nina,code,'phone from the code'); out(nina); a==c or nina.problem('the code ends differently')
done(mara,nina)
