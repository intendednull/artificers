from journey import *
p=Player('nina',True)
p.send(op='eval',js="""(()=>{const f=window.fetch;window.fetch=(url,...args)=>window.noRoom && String(url).includes('/api/rooms')?Promise.reject(new TypeError('Failed to fetch')): f.call(window,url,...args)})()""",onload=True)
first_visit(p,'Nina','/',(640,360))
def expose(button):
    for x,y in [(410,218),(452,190),(300,177),(135,215)]:
        b=p.nodes().get(button,{}).get('bounds','none')
        if ',' in b and float(b.split(',')[3])>24:return True
        p.send(op='drag',**{'from':[x,y],'to':[x,80],'steps':10,'step_ms':25})
        p.send(op='wait',ms=500)
    return ',' in p.nodes().get(button,{}).get('bounds','none')
def test(size):
    w=str(size[0])
    def reset_party():
        reload(p);sizes(p,size)
        p.click('station.hub.simulator','btn.party.open');p.send(op='wait',ms=750)
    reset_party()
    p.type('input.party.name','');p.click('btn.party.create');p.send(op='wait',ms=500);record(p,'name-'+w)
    reset_party()
    p.type('input.party.name','');p.type('input.party.code','AA')
    record(p,'before-scroll-'+w)
    if expose('btn.party.join'):
        record(p,'scrolled-'+w);p.click('btn.party.join');p.send(op='wait',ms=500);record(p,'both-'+w)
    else:p.problem('join unreachable at '+w)
    reset_party()
    p.type('input.party.name','Nina');p.type('input.party.code','QQQQQQQQQQQQQ')
    if expose('btn.party.join'):
        p.click('btn.party.join');p.send(op='wait',ms=2500);record(p,'missing-'+w)
    reload(p);sizes(p,size)
    p.click('station.hub.simulator','btn.title.create_room');p.send(op='wait',ms=650);p.type('input.create.player_name','Nina')
    js(p,'window.noRoom=true')
    p.click('btn.create.confirm')
    if not p.until(lambda h,u:'btn.create.retry' in u,20):p.problem('no retry '+w)
    p.send(op='wait',ms=400);record(p,'offline-'+w)
    if 'btn.create.p2p_host' in p.nodes():
        p.click('btn.create.p2p_host');p.send(op='wait',ms=1200);p.shot('host-'+w)
for size in (small,medium):test(size)
done(p)
