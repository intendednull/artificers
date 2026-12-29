from weather import *
def use(p,size,mode):
    p.H=size[1]
    first_visit(p,'Lin',turned=size[:2]);sizes(p,size)
    p.click('station.hub.simulator','btn.title.quick_duel')
    p.until(lambda h,u:'btn.lobby.start_match' in u,35)
    rules(p,mode,'Gallows Bridges')
    start(p);p.shot('match')
    began=time.time()
    seen=set();shot=0
    while time.time()-began<480:
        e=labels(p)
        if e.get('done'):break
        stage=band(e.get('a'))
        if stage not in seen:
            seen.add(stage);tell(p.name,'phone sees '+stage,**e);p.shot(stage)
            if stage in ('acid','oil','ember','highest'):
                p.film('dodge-'+stage,ms=2200,every=160,do=dict(op='drag',**{'from':[132,p.H-82],'to':[177,p.H-86],'steps':4,'step_ms':25,'hold_end_ms':520}))
        if stage=='dry' and shot<2 and e.get('l'):
            p.cast([2,5][shot],'return-fire',live=True,ms=2200,every=250)
            shot+=1
        time.sleep(.4)
    summary(p,'final')
    if over(p):p.click('btn.post.watch_replay');replay(p,'touch',True)
host,p,q=Player('host'),Player('nina',True),Player('ada',True)
setup(host,p,q)
parallel(lambda:use(p,small,MODE),lambda:use(q,medium,'Live Trial'))
done(host,p,q)
