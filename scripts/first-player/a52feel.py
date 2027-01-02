"""Does anything feel dead? Windows a person opens and uses at once, the lobby with bots added and removed fast, Pause, the Anvil; on a desk and on a phone. Every page notes which buttons rest when a window opens and how long."""
from a52 import *
OPENED="""(() => { const O = window.__opened = []; let where = '', open = null; setInterval(() => { let s; try { s = window.__artificers_ui.snapshot(); } catch (e) { return; } if (!s) return; const now = performance.now(), w = s.active_screen + ' ' + (s.open_modals ?? []).join();
if (w !== where) { open = {to: w, from: where, at: now, rest: {}}; where = w; for (const [k, n] of Object.entries(s.nodes)) if (k.startsWith('btn.') && !n.enabled) open.rest[k] = null; O.push(open); } else if (open && now - open.at < 2500) for (const k of Object.keys(open.rest)) if (open.rest[k] === null && s.nodes[k]?.enabled) open.rest[k] = Math.round(now - open.at); }, 25); })()"""
mara,nina=Player('host'),Player('nina',touch=True); ALL=(mara,nina); ready52(*ALL); [p.send(op='eval',js=OPENED,onload=True) for p in ALL]; do=step(mara); mara.send(op='reload',timeout_ms=60000); party(mara,((nina,'Nina',(667,375)),))
def rested(p,tag):
    o=js(p,'window.__opened.splice(0)') or []; r=[(e['from'].split('.')[-1],e['to'].split('.')[-1],{k:v for k,v in e['rest'].items() if v is not None}) for e in o]; tell(p.name,'WINDOWS '+tag,opened=len(r),rested=[x for x in r if x[2]]); dead(p,tag)
def kicks(p): return sorted(int(k.split('.')[-1]) for k in p.nodes() if 'btn.lobby.kick.' in k)
def bots(p,tag):
    """Four bots in, four out, at the pace of a hand that knows what it wants."""
    for gap in (400,250):
        a=kicks(p); p.send(op='rapid',id='btn.lobby.add_bot',times=3,gap=gap,held=min(130,gap//2),timeout_ms=30000); b=kicks(p); tell(p.name,f'ADD x3 every {gap} ms {tag}',before=len(a),after=len(b)); p.shot(f'{tag}-added-{gap}')
        if not b: continue
        first=b[len(a)] if len(b)>len(a) else b[-1]; n=len(b)-len(a); p.send(op='rapid',id=f'btn.lobby.kick.{first}',times=n,gap=gap,held=min(130,gap//2),timeout_ms=30000); c=kicks(p); tell(p.name,f'KICK x{n} on one row every {gap} ms {tag}',before=len(b),after=len(c),gone=len(b)-len(c)); p.shot(f'{tag}-kicked-{gap}')
        while len(kicks(p))>len(a): p.click(f'btn.lobby.kick.{kicks(p)[-1]}'); p.send(op='wait',ms=900)
    dead(p,tag+' bots')
def room(boss,other,tag):
    for p in ALL: lab(p)
    time.sleep(3); [lab(p) for p in ALL]; [js(p,'(window.__opened.splice(0),1)') for p in ALL]; lobby(boss,ALL); bots(boss,tag); R='btn.lobby.toggle_ready'
    a=(boss.nodes().get(R) or {}).get('value'); boss.send(op='rapid',id=R,times=4,gap=400,timeout_ms=30000); tell(boss.name,'READY x4 '+tag,before=a,after=(boss.nodes().get(R) or {}).get('value')); rested(boss,tag); rested(other,tag+' guest')
def pause():
    start(*ALL); time.sleep(3)
    for p in ALL:
        for b in ('btn.pause.resume','btn.pause.settings','btn.pause.controls'):
            p.click('btn.hud.pause'); b in p.nodes() and p.click(b); p.send(op='wait',ms=500); tell(p.name,'PAUSE then '+b,modals=p.look()[0]['modals']); [p.send(op='key',key='Escape') or p.send(op='wait',ms=400) for _ in range(3) if p.look()[0]['modals'] not in ('none','')]
        rested(p,'pause')
    forfeit_=lambda p:(p.click('btn.hud.pause','btn.pause.forfeit'),p.click('btn.forfeit.confirm')); forfeit_(nina); mara.until(lambda h,u:'post_match' in h['modals'],40); nina.until(lambda h,u:'post_match' in h['modals'],40); time.sleep(1); [p.shot('end') for p in ALL]; [rested(p,'the end') for p in ALL]; [lab(p) for p in ALL]
def windows():
    for p in ALL:
        lab(p); p.click('station.hub.simulator','btn.title.create_room','btn.create.cancel'); lab(p); p.click('station.hub.simulator','btn.title.join_room','btn.join.cancel'); lab(p); p.click('station.hub.simulator','btn.party.open','btn.party.close'); lab(p); rested(p,'windows of the Lab')
def anvil():
    for p in ALL:
        p.click('station.hub.crafting'); p.send(op='wait',ms=1200); u=p.nodes(); tell(p.name,'the Anvil has',buttons=[k for k in u if k.startswith('btn.craft')]); [p.click(k) for k in sorted(u) if re.match(r'(btn|tab)\.craft\.(slot|spell)\.\d',k)][:7]
        for b in ('btn.craft.clear','btn.craft.clear_spell','btn.craft.undo','btn.craft.undo_swap','btn.craft.try_swap','btn.swap.put_back','btn.craft.export','btn.share.close'):
            if b in p.nodes() and 'disabled' not in p.nodes()[b]['flags']: p.click(b); p.send(op='wait',ms=300); tell(p.name,'pressed '+b,modals=p.look()[0]['modals'])
        p.shot('anvil'); rested(p,'the Anvil'); p.send(op='key',key='Escape'); p.send(op='wait',ms=500); lab(p)
do(windows); do(room,mara,nina,'desk'); do(pause); do(room,nina,mara,'phone'); do(anvil); done(*ALL)
