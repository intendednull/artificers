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
    if seat.send(op='wait',until={'node_enabled':'btn.hud.pass'},timeout_ms=60000)['ok']:
        seat.send(op='look'); seat.shot('before-pass')
        seat.send(op='click',id='btn.hud.pass')
        for i in range(3):
            seat.send(op='wait',ms=700); seat.send(op='look'); seat.shot(f'after-pass-{i}')
            print(name,i,seat.ui()[1].get('hud.phase'),seat.ui()[1].get('hud.timer'))
    print(name, seat.ui()[0]['screen'])
    seat.post(op='quit')
