from journey import *
def match(mode,arena,bots,turns=False):
    desk=arena=='The Powder Mill'
    host,nina,ada=Player('host'),Player('nina',True),Player('theo') if desk else Player('ada',True)
    pages=(host,nina,ada);init(*pages)
    party(host,((nina,'NinaMoonlight123',(667,375)),(ada,'Ada',None if desk else (640,360))))
    if not desk:sizes(ada,small)
    sizes(nina,medium);ada.click('station.hub.crafting')
    lobby(host,(host,nina))
    choose(host,'select.lobby.map',arena)
    if turns: choose(host,'select.lobby.turn_timer','15s')
    else: choose(host,'select.lobby.play_style',mode)
    for i in range(bots):
        host.click('btn.lobby.add_bot');host.send(op='wait',ms=700)
    host.shot('lobby');start(host,nina)
    begun=time.time();nina.shot('before-reload');watch(ada)
    tell('story','started',mode=mode,names=names(host),lives=lives(host))
    def camera():
        for i in range(70):
            if over(ada) or time.time()-begun>480:break
            ada.send(op='film',name=f'watch-{i:02d}',ms=7000,every=360 if desk else 230,timeout_ms=45000)
    def guest():
        time.sleep(6);save(nina,'before')
        if not over(nina):
            reload(nina,'reload',3000);sizes(nina,medium);on(nina,'match_hud',40,'returned')
        for i in range(40):
            if time.time()-begun>350 or over(nina):break
            if turns:
                h=nina.look()[0]
                if h.get('turn_phase')=='action' and h.get('whose_turn')=='Your Turn':
                    nina.shot('turn-'+str(i));nina.cast(2,'cast',power=.85,ms=2300,every=350)
                else:time.sleep(2)
            else:
                if i in [0,2,4]:
                    if 'btn.hud.watchers' in nina.nodes():nina.send(op='click',id='btn.hud.watchers')
                    record(nina,'trial-'+str(i))
                nina.cast([2,0,5][i%3],'shot',live=True,ms=1100,every=350);time.sleep(1)
    def play():
        last=None
        for i in range(160):
            if time.time()-begun>370 or over(host):break
            if turns:
                h=host.look()[0]
                if h.get('turn_phase')=='action' and h.get('whose_turn')=='Your Turn' and last!=host.game().get('turn'):
                    last=host.game().get('turn');host.cast([2,5,0][i%3],'turn',power=.85,ms=2100,every=350)
                else:time.sleep(1.6)
            else:
                host.cast([2,0,5,3][i%4],'shot',live=True,ms=1500,every=360);time.sleep(.9)
            if turns and time.time()-begun>85 and 'btn.hud.pause' in host.nodes():
                host.click('btn.hud.pause','btn.pause.forfeit','btn.forfeit.confirm');break
    run_parallel(camera,guest,play)
    run_parallel(*[lambda p=p:check_end(p,'summary',mode) for p in pages])
    if len({p.stats for p in pages if hasattr(p,'stats')})>1:host.problem('scores disagree')
    def watch_again(p):
        if over(p) and 'enabled' in p.nodes().get('btn.post.watch_replay',{}).get('flags',''):
            p.click('btn.post.watch_replay')
            replay(p,'own-replay',True)
    if over(host):
        if desk:
            run_parallel(lambda:watch_again(host),lambda:watch_again(ada),lambda:watch_again(nina))
        elif mode==MODE:run_parallel(lambda:replay_three(host),lambda:watch_again(ada),lambda:watch_again(nina))
        else:run_parallel(lambda:watch_again(host),lambda:watch_again(ada),lambda:watch_again(nina))
    done(*pages)
