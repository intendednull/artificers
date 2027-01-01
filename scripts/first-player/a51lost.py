"""The browser takes the picture away in the middle of a match. What does a person read, second by second? With a picture that comes back, and one that doesn't."""
from a51 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); SIT=(mara,nina,theo); ready51(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
LOSE="(() => { const x = document.getElementById('artificers').getContext('webgl2').getExtension('WEBGL_lose_context'); x.loseContext(); if (%s) setTimeout(() => x.restoreContext(), %s); return 1; })()"
SAYS="(() => { const o = document.querySelector('[data-qa=\"overlay.shell.context_lost\"]'); let s = null; try { s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); } catch (e) {} return {lost: o && getComputedStyle(o).display !== 'none' ? o.innerText.replace(/\\s+/g, ' ').trim() : null, screen: s?.active_screen ?? null, modals: s?.open_modals ?? null, bar: s?.nodes?.['hud.banner.turn']?.value ?? null}; })()"
def lose(p,tag,back=1500,ms=16000):
    p.send(op='pictures',name=tag,ms=ms,every=350,js=LOSE%('true' if back else 'false',back or 0),says=SAYS,timeout_ms=ms*3+30000); l=json.load(open(f'{p.d}/film/{tag}/log.json')); line=[]
    for e in l:
        s=e['says']; k=json.dumps(s and {**s,'bar':''.join(c for c in (s['bar'] or '') if not c.isdigit())},ensure_ascii=False)
        if not line or line[-1][1]!=k: line.append((e['at'],k))
    tell(p.name,'LOST PICTURE '+tag,line=line); return l
def reload_button(p): p.send(op='eval',js="(document.querySelector('[data-qa=\"overlay.shell.context_lost\"] button').click(),1)"); time.sleep(5)
party(mara,((nina,'Nina',(667,375)),(theo,'Theo',None),(ada,'Ada',(640,360)))); ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.turn_timer','Unlimited'); start(*SIT); time.sleep(2); do(watches,ada,'ada-watches')
def turns():
    both((do,lose,nina,'turns-phone'),(do,lose,theo,'turns-desk-forever',0,15000)); [p.until(lambda h,u:'match_hud' in h['screen'],30) for p in (nina,)] ; nina.shot('turns-back'); reload_button(theo); theo.until(lambda h,u:'match_hud' in h['screen'],40) or theo.problem('Reload does not lead back'); theo.shot('turns-reload-pressed'); lose(ada,'watcher'); tell('host','what the others read meanwhile',bar=(mara.nodes().get('hud.banner.turn') or {}).get('value')); mara.shot('the-others')
def live():
    all_give_up(mara,(nina,theo)); [lab(p) for p in ALL]; ada.click('station.hub.crafting'); lobby(mara,SIT); choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.sudden_death','Off'); start(*SIT); time.sleep(6); both((do,lose,nina,'live-phone'),(do,lose,theo,'live-desk')); [p.until(lambda h,u:'match_hud' in h['screen'],40) or p.problem('is not back in the trial') for p in (nina,theo)]; [p.shot('live-back') for p in SIT]; lose(nina,'live-phone-again',1500,14000)
def labs(): lose(ada,'anvil-open') if 'craft' in ada.look()[0]['screen'] else None
do(turns); do(live); do(labs); done(*ALL)
