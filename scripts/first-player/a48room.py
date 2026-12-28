"""A server that sends a room's state only when it changed: does everybody still see every change, soon? A map of Mara's own has to be fetched, and friends come late: into the lobby, after the start, back again."""
from a48 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); mara.send(op='reload',timeout_ms=60000); mara.look()
BOARD="""(() => { let s = window.__artificers_ui?.snapshot(); if (typeof s === 'string') s = JSON.parse(s); const n = s?.nodes ?? {}, o = {}; for (const [k, v] of Object.entries(n)) if (/^(select\\.lobby|btn\\.lobby\\.team|badge\\.lobby\\.(ready|map|peer)|panel\\.lobby|list\\.lobby|btn\\.lobby\\.start)/.test(k)) o[k] = [v.label, v.value ?? null, !!v.selected, !!v.enabled]; return {screen: s?.active_screen, o}; })()"""
def rules(p): 'select.lobby.turn_timer' in p.nodes() or ('btn.lobby.toggle_rules' in p.nodes() and p.click('btn.lobby.toggle_rules'))
def sees(p,what,f,limit=20):
    t=time.time()
    while time.time()-t<limit:
        b=js(p,BOARD) or {'o':{}}
        try:
            if f(b['o']): tell(p.name,'SEES '+what,after=round(time.time()-t,2)); return True
        except (KeyError,TypeError): pass
        time.sleep(.05)
    p.problem('never sees '+what); tell(p.name,'instead',board=js(p,BOARD)); p.shot('never-'+what.replace(' ','-')[:40])
def all_see(people,what,f): t=[Thread(target=sees,args=(p,what,f)) for p in people]; [x.start() for x in t]; [x.join() for x in t]
# A map of her own.
mara.send(op='key',key='Escape'); mara.send(op='wait',ms=500); mara.click('station.hub.worlds')
mara.until(lambda h,u:'btn.canvas.library' in u,20) or mara.problem('no World Canvas'); mara.click('btn.canvas.library'); mara.send(op='wait',ms=900); mara.shot('library'); mara.click('btn.canvas.library.item.12','btn.canvas.library.copy'); mara.send(op='wait',ms=900); mara.click('btn.canvas.save'); mara.send(op='wait',ms=1500); mara.shot('map-saved'); mara.click('btn.canvas.exit'); mara.until(lambda h,u:'title' in h['screen'],20)
code=party(mara,((nina,'Nina',(640,360)),(theo,'Theo',None),(ada,'Ada',(667,375)))); ada.click('station.hub.crafting'); lobby(mara,(mara,nina,theo)); own=(mara.nodes().get('select.lobby.map') or {}).get('value'); tell('host','the room begins with',map=own); [rules(p) for p in (mara,nina,theo)]
if 'Custom' not in str(own): mara.send(op='click',id='select.lobby.map'); mara.send(op='wait',ms=500); mara.shot('maps-offered'); mara.send(op='key',key='Escape'); choose(mara,'select.lobby.map','Custom 1: Copy of Helix Laboratory')
own=(mara.nodes().get('select.lobby.map') or {}).get('value') or ''; name=own.split(': ')[-1]; all_see((nina,theo),'the own map',lambda o:name in str(o['select.lobby.map'][1])+str(o['select.lobby.map'][0])+str(o.get('panel.lobby.arena'))); all_see((nina,theo),'that the map has arrived',lambda o:'badge.lobby.map_syncing' not in o)
for k,v in (('select.lobby.turn_timer','15s'),('select.lobby.play_style','Live Trial'),('select.lobby.play_style','Turn-Based'),('select.lobby.sudden_death','Off'),('select.lobby.map','Gallows Bridges'),('select.lobby.map',own)):
    mara.post(op='select',id=k,option=v); all_see((nina,theo),f'{k} {v}',lambda o:v.lower().split(': ')[-1] in str(o[k][1]).lower()); mara.answer(30)
nina.post(op='click',id='btn.lobby.toggle_ready'); all_see((mara,theo),'Nina ready',lambda o:sum(v[2] for q,v in o.items() if 'lobby.ready' in q)==1); nina.answer(20); nina.post(op='click',id='btn.lobby.toggle_ready'); all_see((mara,theo),'Nina not ready',lambda o:sum(v[2] for q,v in o.items() if 'lobby.ready' in q)==0); nina.answer(20)
mara.post(op='click',id='btn.lobby.add_bot'); all_see((nina,theo),'a bot',lambda o:any('Bot' in v[0] for q,v in o.items() if 'lobby.team' in q)); mara.answer(20)
mara.send(op='wait',ms=25000); [p.shot('after-25-quiet-seconds') for p in (mara,nina,theo)]   # nothing happens for a while: is everybody still there?
tell('story','after 25 quiet seconds',boards={p.name:seat_names(p) for p in (mara,nina,theo)})
# Theo reloads, Ada comes late into the lobby: does she get the map and the state as it is?
theo.send(op='reload',timeout_ms=60000); on(theo,'lobby_room',30,'theo-back-in-the-lobby'); sees(theo,'the map again',lambda o:name in str(o)); 'btn.craft.cancel' in ada.nodes() and ada.click('btn.craft.cancel'); ada.send(op='wait',ms=1500); u=ada.nodes(); tell('ada','is offered',nodes=[k+' '+u[k]['label'] for k in u if 'party' in k]); late='btn.party.follow_now' in u and (ada.click('btn.party.follow_now') or True); on(ada,'lobby_room',25,'ada-late-in-the-lobby'); sees(ada,'the map as latecomer',lambda o:name in str(o) and 'badge.lobby.map_syncing' not in o); all_see((mara,nina,theo),'Ada',lambda o:any('Ada' in v[0] for q,v in o.items() if 'lobby.team' in q)); [p.shot('lobby-with-all') for p in ALL]
ada.click('btn.lobby.leave'); all_see((mara,nina,theo),'that Ada left',lambda o:not any('Ada' in v[0] for q,v in o.items() if 'lobby.team' in q)); choose(mara,'select.lobby.play_style','Live Trial')
start(mara,nina,theo); time.sleep(5); [tell(p.name,'the match on the own map',level=p.game().get('level_title'),people=len(p.people()),level_hash=p.game().get('level_hash')) for p in (mara,nina,theo)]; [p.shot('own-map') for p in (mara,nina,theo)]
ada.until(lambda h,u:'btn.party.watch' in u,40) or ada.problem('is not offered to watch'); 'btn.party.watch' in ada.nodes() and ada.click('btn.party.watch'); on(ada,'match_hud',40,'ada-watches-the-own-map'); time.sleep(7); tell('ada','watches',level=ada.game().get('level_title'),people=len(ada.people())); ada.shot('watches-the-own-map')
nina.send(op='reload',timeout_ms=60000); on(nina,'match_hud',40,'nina-back-on-the-own-map'); time.sleep(3); tell('nina','back',me=mine(nina)); [give_up(p,'gives-up') for p in (nina,theo)]; e=[summary_of(p,'the-end',60)[0] for p in (mara,nina,theo,ada)]; tell('story','THE END',pages=e)
mara.click('btn.post.rematch'); on(mara,'lobby_room',30,'new-room'); [p.until(lambda h,u:'btn.post.rematch' in u and 'enabled' in u['btn.post.rematch']['flags'],15) and p.click('btn.post.rematch') for p in (nina,theo)]; [on(p,'lobby_room',40,'follows-to-the-new-room') for p in (nina,theo)]; sees(nina,'the own map in the new room',lambda o:name in str(o)); done(*ALL)
