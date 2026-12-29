from journey import *
host,nina,theo=Player('host'),Player('nina',True),Player('theo')
pages=(host,nina,theo);init(*pages)
party(host,((nina,'Nina',(640,360)),(theo,'Theo',None)));sizes(nina,small)
lobby(host,pages);choose(host,'select.lobby.play_style',MODE);choose(host,'select.lobby.map','Gallows Bridges');start(*pages)
def lose(p):
    for i in range(3):
        if over(p):break
        p.send(op='knock_out',ms=32000,timeout_ms=43000)
        if over(p):break
        p.shot('out-'+str(i))
        if i<2:time.sleep(11)
def observe():
    for i in range(42):
        if over(host):break
        host.send(op='film',name=f'wait-{i:02d}',ms=6000,every=360,timeout_ms=45000)
run_parallel(observe,lambda:lose(theo),lambda:lose(nina))
run_parallel(*[lambda p=p:check_end(p,'summary',MODE) for p in pages])
if over(host):host.click('btn.post.watch_replay');replay(host,'waiting')
done(*pages)
