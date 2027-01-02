"""The Picture Went Dark: what it says and whether it is whole, in turns, in a Live Trial before, at and after the third minute, while watching, in a match against a bot, in Practice and in the Lab."""
from a52 import *
mara,nina,theo,ada=Player('host'),Player('nina',touch=True),Player('theo'),Player('ada',touch=True); ALL=(mara,nina,theo,ada); SIT=(mara,nina,theo,ada); ready52(*ALL); do=step(mara); mara.send(op='reload',timeout_ms=60000)
LOSE="(() => { const x = document.getElementById('artificers').getContext('webgl2').getExtension('WEBGL_lose_context'); x.loseContext(); if (%s) setTimeout(() => x.restoreContext(), %s); return 1; })()"
SAYS="""(() => { const e = document.querySelector('[data-qa="overlay.shell.context_lost"]'); let s = null, g = null; try { s = window.__artificers_ui.snapshot(); g = window.__artificers_game.state(); } catch (x) {} const r = {screen: s?.active_screen ?? null, modals: s?.open_modals ?? null, tick: g?.live ? g.tick : null, dialog: null}; if (!e || getComputedStyle(e).display === 'none') return r;
const b = e.querySelector('button'), q = b.getBoundingClientRect(), c = b.parentElement, k = c.getBoundingClientRect(), v = (x) => { const n = e.querySelector(x); return n && getComputedStyle(n).display !== 'none' ? n.textContent : null; };
r.dialog = {title: v('.ar-ctx-title'), badge: v('.ar-ctx-badge'), body: v('.ar-ctx-body'), warn: v('.ar-ctx-warn'), button: getComputedStyle(b).display === 'none' ? null : b.textContent, whole: k.left >= 0 && k.top >= 0 && k.right <= innerWidth && k.bottom <= innerHeight && c.scrollHeight <= c.clientHeight + 1, reach: document.elementFromPoint(q.x + q.width / 2, q.y + q.height / 2) === b, card: [k.width, k.height].map(Math.round), view: [innerWidth, innerHeight]}; return r; })()"""
def lose(p,tag,back=1500,ms=15000):
    p.send(op='pictures',name=tag,ms=ms,every=350,js=LOSE%('true' if back else 'false',back or 0),says=SAYS,timeout_ms=ms*3+30000); l=json.load(open(f'{p.d}/film/{tag}/log.json')); line=[]; bad=set()
    for e in l:
        s=e['says'] or {}; d=s.get('dialog'); k=json.dumps([d and {a:b for a,b in d.items() if a not in ('card','view')},(s.get('screen') or '').split('.')[-1]],ensure_ascii=False)
        if not line or line[-1][2]!=k: line.append((e['at'],s.get('tick'),k))
        if d and not d['whole']: bad.add(f'the dialog is not whole {d["card"]} in {d["view"]}')
        if d and d['button'] and not d['reach']: bad.add('its button is covered')
    tell(p.name,'DARK '+tag,line=line); any((e['says'] or {}).get('dialog') for e in l) or p.problem(tag+': no dialog'); [p.problem(f'{tag}: {b}') for b in bad]
def button(p,want,tag):
    p.send(op='eval',js="(document.querySelector('[data-qa=\"overlay.shell.context_lost\"] button').click(),1)"); time.sleep(5); r=p.until(lambda h,u:want in h['screen'],40); p.shot(tag+'-after-the-button'); tell(p.name,'PRESSED '+tag,screen=p.look()[0]['screen'],words=js(p,WORDS)); r or p.problem(f'{tag}: the button does not lead to {want}')
party(mara,((nina,'Nina',(568,320)),(theo,'Theo',None),(ada,'Ada',(568,320))))
def turns():
    lobby(mara,SIT); choose(mara,'select.lobby.turn_timer','Unlimited'); choose(mara,'select.lobby.sudden_death','Off'); start(*SIT); time.sleep(3); both((do,lose,nina,'turns-comes-back'),(do,lose,theo,'turns-stays-dark',0),(do,lose,ada,'turns-stays-dark',0)); nina.until(lambda h,u:'match_hud' in h['screen'],30) or nina.problem('not back'); both((do,button,theo,'match_hud','turns'),(do,button,ada,'match_hud','turns')); do(all_give_up,mara,(nina,theo,ada))
def live():
    [lab(p) for p in ALL]; lobby(mara,SIT); choose(mara,'select.lobby.play_style','Live Trial'); choose(mara,'select.lobby.sudden_death','Off'); choose(mara,'select.lobby.map','Gallows Bridges'); start(*SIT); T=time.time(); at=lambda s:time.sleep(max(0,T+s-time.time())); tell('story','the trial begins')
    at(25); lose(ada,'live-early-stays-dark',0); button(ada,'match_hud','live-early'); at(75); lose(nina,'live-early-comes-back'); nina.until(lambda h,u:'match_hud' in h['screen'],30); nina.shot('live-back')
    at(154); both((do,lose,theo,'live-over-the-third-minute',0,36000),(do,lose,ada,'live-over-the-third-minute',0,36000)); both((do,button,theo,'title','live-too-late'),(do,button,ada,'title','live-too-late')); lose(nina,'live-late-comes-back',1500,15000); nina.shot('live-late'); button(nina,'title','live-late'); tell('host','still plays',bar=(mara.nodes().get('hud.banner.turn') or {}).get('value')); mara.shot('the-others')
def alone():
    """Without friends: the match against a bot from the portal, Practice, the Anvil, the Lab."""
    for p in (ada,nina): lab(p); p.click('station.hub.simulator','btn.party.open'); p.send(op='wait',ms=600); 'btn.party.leave' in p.nodes() and p.click('btn.party.leave'); p.send(op='wait',ms=1200); lab(p)
    ada.click('station.hub.simulator'); ada.send(op='wait',ms=600); tell('ada','the portal offers',buttons={k:d['label'] for k,d in ada.nodes().items() if k.startswith('btn.')}); ada.click('btn.title.quick_duel'); ada.until(lambda h,u:'match_hud' in h['screen'] or 'lobby_room' in h['screen'],30); 'lobby_room' in ada.look()[0]['screen'] and start(ada); time.sleep(4); nina.click('station.hub.simulator','btn.title.sandbox'); nina.until(lambda h,u:'title' not in h['screen'] or h['modals'] in ('none',''),25); time.sleep(3); ada.shot('before-duel'); nina.shot('before-practice')
    both((do,lose,ada,'against-a-bot',0),(do,lose,nina,'practice',0)); ada.send(op='reload',timeout_ms=60000); nina.send(op='reload',timeout_ms=60000); time.sleep(3); [lab(p) for p in (ada,nina)]; ada.click('station.hub.crafting'); time.sleep(2); both((do,lose,ada,'at-the-anvil',0),(do,lose,nina,'in-the-lab',0))
do(turns); do(live); do(alone); done(*ALL)
