from journey import *
p=Player('nina',True)
p.send(op='eval',js="""(()=>{const W=window.WebSocket;window.WebSocket=new Proxy(W,{construct(t,a){return new t(window.noRoom && String(a[0]).includes('/ws')&&!String(a[0]).includes('/ws/party')?'ws://127.0.0.1:59999/ws':a[0],...a.slice(1))}})})()""",onload=True)
first_visit(p,'Nina','/',(640,360));sizes(p,small)
def capture(tag):
    for size in (small,medium):
        sizes(p,size);record(p,tag+str(size[0]))
    sizes(p,small)
p.click('station.hub.simulator','btn.party.open');p.type('input.party.name','');p.type('input.party.code','AA');p.click('btn.party.join');capture('two-errors')
p.type('input.party.name','Nina');p.type('input.party.code','QQQQQQQQQQQQQ');p.click('btn.party.join');p.send(op='wait',ms=2200);capture('missing-party')
p.click('btn.party.close');p.send(op='wait',ms=500)
if 'btn.title.create_room' not in p.nodes():p.click('station.hub.simulator')
p.click('btn.title.create_room');p.send(op='wait',ms=550);js(p,'window.noRoom=true');p.click('btn.create.confirm')
if not p.until(lambda h,u:'btn.create.retry' in u,55):p.problem('no Retry')
capture('server-down')
if 'btn.create.p2p_host' in p.nodes():p.click('btn.create.p2p_host');p.send(op='wait',ms=1600);p.shot('p2p-host')
done(p)
