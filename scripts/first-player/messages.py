from journey import *
p=Player('nina',True)
p.send(op='eval',js="""(()=>{const f=window.fetch;window.fetch=(url,...args)=>window.noRoom && String(url).includes('/api/rooms')? Promise.reject(new TypeError('Failed to fetch')): f.call(window,url,...args)})()""",onload=True)
first_visit(p,'Nina','/',(640,360));sizes(p,small)
def capture(tag):
    for size in (small,medium):
        sizes(p,size);record(p,tag+str(size[0]))
    sizes(p,small)
p.click('station.hub.simulator','btn.party.open');p.send(op='wait',ms=900);p.type('input.party.name','');p.type('input.party.code','AA');p.click('btn.party.join');capture('two-errors')
p.type('input.party.name','Nina');p.type('input.party.code','QQQQQQQQQQQQQ');p.click('btn.party.join');p.send(op='wait',ms=2200);capture('missing-party')
p.click('btn.party.close');p.send(op='wait',ms=500)
if 'btn.title.create_room' not in p.nodes():p.click('station.hub.simulator')
p.click('btn.title.create_room');p.send(op='wait',ms=550);js(p,'window.noRoom=true');p.type('input.create.player_name','Nina');p.click('btn.create.confirm')
if not p.until(lambda h,u:'btn.create.retry' in u,55):p.problem('no Retry')
capture('server-down')
if 'btn.create.p2p_host' in p.nodes():p.click('btn.create.p2p_host');p.send(op='wait',ms=1600);p.shot('p2p-host')
done(p)
