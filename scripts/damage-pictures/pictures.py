import sys
from seatlib import Seat

for name in sys.argv[2:]:
    seat = Seat(sys.argv[1]+'/'+name, name)
    def click(*ids):
        for key in ids:
            if seat.send(op='wait',until={'node_enabled':key},timeout_ms=25000)['ok']:
                seat.send(op='click',id=key)
    def shot(tag):
        seat.send(op='wait',ms=1500)
        seat.send(op='look')
        seat.shot(tag)
    click('station.hub.crafting','tab.craft.spell.4')
    shot('workshop')
    click("tab.craft.preset.4","tab.craft.spell.0")
    shot("charged-mist")
    click('btn.craft.cancel','station.hub.simulator','btn.title.quick_duel','btn.lobby.toggle_ready','btn.lobby.start_match')
    seat.send(op='wait',until={'node':'btn.hud.pause'},timeout_ms=30000)
    # A phone passes with two taps; a computer lets the time run out.
    P='btn.hud.touch.pass'
    if name!='host' and seat.send(op='wait',until={'node_enabled':P},timeout_ms=90000)['ok']:
        seat.send(op='look'); seat.shot('before-pass')
        seat.send(op='click',id=P); seat.send(op='click',id=P)
    seen=0
    for i in range(240):
        seat.send(op='look'); h,n,_=seat.ui()
        words=' | '.join(f"{k}={v['label']}/{v['value']}" for k,v in n.items() if k in ('hud.phase','hud.timer','hud.banner.turn'))
        print(name,i,words,flush=True)
        if 'turn_resolve' in words or 'chaos_resolution' in words:
            seat.shot(f'resolving-{seen}'); seen+=1
            if seen==4: break
        seat.send(op='wait',ms=300)
    print(name, seat.ui()[0]['screen'])
    seat.post(op='quit')
