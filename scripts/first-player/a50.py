"""Shared by the stories of the browser update after v0.47.0. The match display is changed in place now, so each page checks itself all the
time (what the display says against the match's own state), pictures are taken before and after the page draws everything anew, and every
single frame is looked at for something that is there for one frame only."""
from a47 import *
import shutil
CHECK="""(() => { const B = window.__bad = [], C = window.__cds = [], N = window.__seen = {n: 0, hp: 0, lives: 0, stain: 0, cd: 0, swift: 0, timer: 0, turn: 0, round: 0, sel: 0, errors: 0}; const open = {}; let lastcd = '';
const KINDS = ['Wet', 'Oiled', 'Burning', 'Corroding', 'Slimed', 'Choking', 'Chilled', 'Shocked', 'Polymorphed'];
setInterval(() => { let s, g, o; try { s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); g = window.__artificers_game.state(); if (!g || !g.running || g.sandbox || s.active_screen !== 'screen.match_hud') return; o = window.__artificers_game.observe('brief'); if (typeof o === 'string') o = JSON.parse(o); } catch (e) { N.errors++; return; }
if (g.catching_up) return; const n = s.nodes, v = (k) => n[k]?.value, now = performance.now(), wrong = {}; N.n++;
const say = (what, kind, shown, real, ok) => { N[kind]++; if (!ok) wrong[what] = [shown, real]; };
const who = o && o.artificers ? Object.fromEntries(o.artificers.map(a => [+String(a.id).slice(1) - 1, a])) : null;
for (let i = 0; i < 8; i++) { const h = v(`hud.artificer.${i}.hp`); if (h === undefined) continue; if (who) { const r = who[i] ? who[i].hp : 0; say('hp.' + i, 'hp', h, r, +h === r);
const st = who[i]?.stains ?? {}, most = Math.max(0, ...Object.values(st)), top = KINDS.filter(k => st[k] === most && most > 0), shown = v(`hud.artificer.${i}.stain`) ?? null; if (who[i]?.hover !== undefined) say('stain.' + i, 'stain', shown, top, top.length ? top.includes(shown) : shown === null); }
if (g.live) { const l = v(`hud.artificer.${i}.lives`), k = l === 'Out' ? 0 : [...(l ?? '')].length; say('lives.' + i, 'lives', l, g.lives[i], k === g.lives[i]); } }
if (!g.live) { const t = v('hud.timer.turn'); if (g.ticks_left != null && /^[0-9]+$/.test(t ?? '')) say('timer', 'timer', t, g.ticks_left, Math.abs(+t - Math.ceil(g.ticks_left / 60)) <= 1);
const r = v('hud.round.counter'); if (r) say('round', 'round', r, g.round, r === 'Round ' + g.round);
const b = v('hud.banner.turn'), a = g.active_seat, nm = (n[`hud.artificer.${g.active_wizard}.hp`]?.label ?? '').replace(' (You)', ''); const mine = (g.your_seats ?? []).includes(a) && !(g.bot_seats ?? []).includes(a);
if (b === 'Your Turn') say('turn', 'turn', b, [a, nm], mine); else if (/['’]s (Turn|turn|retreat)$/.test(b ?? '')) say('turn', 'turn', b, [a, nm], b.replace(/^Watching · /, '').replace(/['’]s (Turn|turn|retreat)$/, '') === nm);
if (o?.spells && g.your_seats?.length) { const me = +String(o.you).slice(1) - 1, mySeat = g.rendered_wands.find(w => w.id === me)?.seat; if (mySeat === a || g.your_seats.length === 1) { for (const q of o.spells) { const c = v(`btn.hud.spell.${q.slot - 1}`); if (c === undefined) continue; const k = c === 'ready' ? 0 : parseInt(c); say('cd.' + (q.slot - 1), 'cd', c, q.cd, k === q.cd); }
const w = v('btn.hud.utility'); if (w !== undefined && w !== 'USED' && o.swift) say('swift', 'swift', w, o.swift.cd, (w === 'ready' ? 0 : parseInt(w)) === o.swift.cd); } } }
const sel = v('hud.selected_spell'), on = []; for (let i = 0; i < 7; i++) if (n[`btn.hud.spell.${i}`]?.selected) on.push(String(i + 1)); if (n['btn.hud.utility']?.selected) on.push('Swift'); if (sel !== undefined) say('selected', 'sel', on.join(), sel, (on.join() || 'None') === sel);
const hk = JSON.stringify([0,1,2,3,4,5,6,7].map(i => [v(`hud.artificer.${i}.hp`) ?? null, v(`hud.artificer.${i}.lives`) ?? null, v(`hud.artificer.${i}.stain`) ?? null])); const HL = window.__hps ??= []; if (hk !== window.__hk && HL.length < 4000) { window.__hk = hk; HL.push([g.tick, JSON.parse(hk)]); }
const cds = []; for (let i = 0; i < 7; i++) cds.push(v(`btn.hud.spell.${i}`) ?? null); cds.push(v('btn.hud.utility') ?? null); const k = JSON.stringify(cds); if (k !== lastcd && C.length < 3000) { lastcd = k; C.push([g.tick, ...cds]); }
for (const [w, x] of Object.entries(wrong)) { const e = open[w] ??= {what: w, from: now, tick: g.tick, shown: x[0], real: x[1], phase: g.phase}; e.ms = Math.round(now - e.from); e.last = x; if (e.ms > 700 && !e.told && B.length < 300) { e.told = true; B.push(e); } } for (const w of Object.keys(open)) if (!wrong[w]) delete open[w]; }, 150); })()"""
# One frame that differs from the one before and the one after, which are alike: small grey copies of the page, frame by frame.
FLASH="""(() => { const gc = HTMLCanvasElement.prototype.getContext; HTMLCanvasElement.prototype.getContext = function (k, o) { return gc.call(this, k, /^webgl/.test(k) ? {...(o ?? {}), preserveDrawingBuffer: true} : o); }; const X = window.__flash = {on: false, frames: 0, hits: [], pics: [], empty: 0}; let T = [], c2, ctx; const W = 160, H = 90, BW = 4;
const go = () => { requestAnimationFrame(go); if (!X.on) { T = []; return; } const c = document.getElementById('artificers'); if (!c) return; if (!c2) { c2 = document.createElement('canvas'); c2.width = W * 2; c2.height = H * 2; ctx = c2.getContext('2d', {willReadFrequently: true}); }
ctx.drawImage(c, 0, 0, W * 2, H * 2); const d = ctx.getImageData(0, 0, W * 2, H * 2).data, a = new Float32Array((W * 2 / BW) * (H * 2 / BW)); for (let y = 0; y < H * 2; y++) for (let x = 0; x < W * 2; x++) { const q = (y * W * 2 + x) * 4; a[((y / BW) | 0) * (W * 2 / BW) + ((x / BW) | 0)] += (d[q] + d[q + 1] + d[q + 2]) / 3 / BW / BW; }
if (a.every(z => z < 2)) { X.empty++; return; } X.frames++; T.push({a, t: performance.now(), url: X.keep ? c2.toDataURL('image/jpeg', .8) : null}); if (T.length > 3) T.shift(); if (T.length < 3) return; const [p, m, n] = T, hit = [];
for (let i = 0; i < a.length; i++) if (Math.abs(m.a[i] - p.a[i]) > 25 && Math.abs(m.a[i] - n.a[i]) > 25 && Math.abs(p.a[i] - n.a[i]) < 8) hit.push(i);
if (hit.length > 5 && X.hits.length < 200) { const xs = hit.map(i => i % (W * 2 / BW)), ys = hit.map(i => (i / (W * 2 / BW)) | 0); X.hits.push({t: Math.round(m.t), blocks: hit.length, box: [Math.min(...xs) / 80, Math.min(...ys) / 45, Math.max(...xs) / 80, Math.max(...ys) / 45].map(z => +z.toFixed(2))}); if (X.pics.length < 9) X.pics.push(p.url, m.url, n.url); } };
setTimeout(() => requestAnimationFrame(go), 3000); })()"""
HUD="""(() => { let s = window.__artificers_ui.snapshot(); if (typeof s === 'string') s = JSON.parse(s); const g = window.__artificers_game.state?.(); return {tick: g?.tick, phase: g?.phase, live: g?.live, modals: s.open_modals, n: Object.fromEntries(Object.entries(s.nodes).filter(([k]) => /^(hud|btn.hud|toast)/.test(k)).map(([k, n]) => [k, {l: n.label, v: n.value, on: n.enabled, s: n.selected, b: n.bounds && [n.bounds.x, n.bounds.y, n.bounds.w, n.bounds.h].map(Math.round)}]))}; })()"""
def ready50(*people):
    for p in people:
        p.T=0
        for s in (CLIP,CHECK,FLASH): p.send(op='eval',js=s,onload=True)
def size(p): return js(p,'[innerWidth,innerHeight]')
def pic(p,path): a=js(p,HUD); p.send(op='look'); shutil.copy(p.d+'/screen.png',path); return [a,js(p,HUD)]
def truth(p,tag):
    """The page as it is, then drawn anew from nothing (a phone by another width and back, a desk by the pause window), and again."""
    if 'match_hud' not in p.look()[0]['screen'] or p.look()[0]['modals'] not in ('none',''): return
    d=p.d+'/truth'; os.makedirs(d,exist_ok=True); p.T+=1; b=f'{d}/{p.T:02d}-{tag}'; W,H=size(p)
    if not p.touch: p.send(op='hover',x=W//2,y=150); p.send(op='wait',ms=250)
    before=pic(p,b+'-a.png')
    if p.touch: p.send(op='viewport',w=W-6,h=H); p.send(op='wait',ms=250); p.send(op='viewport',w=W,h=H); p.send(op='wait',ms=250)
    else:
        if 'btn.hud.pause' in p.nodes(): p.click('btn.hud.pause'); p.send(op='wait',ms=250); p.click('btn.pause.resume')
        else: p.send(op='wait',ms=250)
        p.send(op='hover',x=W//2,y=150); p.send(op='wait',ms=300)
    after=pic(p,b+'-b.png'); json.dump(dict(before=before,after=after,size=[W,H]),open(b+'.json','w'))
def bad(p,tag):
    """What the page found out about itself since the last time."""
    b=js(p,'window.__bad.splice(0)') or []; n=js(p,'window.__seen'); c=js(p,'window.__cds.splice(0)') or []; hp=js(p,'window.__hps?.splice(0)') or []; tell(p.name,'CHECKED '+tag,times=n,wrong=b[:12]); json.dump(dict(tag=tag,bad=b,seen=n,cds=c,hps=hp),open(f'{p.d}/check-{tag}.json','w'))
    if b: p.problem(f'{tag}: the display and the match differed {len(b)} times: '+json.dumps(b[:3])[:400])
def flash(p,tag,do,keep=True):
    """Does this, and looks at every frame meanwhile."""
    js(p,f'(Object.assign(window.__flash,{{on:true,keep:{"true" if keep else "false"},frames:0,empty:0,hits:[],pics:[]}}),1)'); r=do(); js(p,'(window.__flash.on=false,1)'); f=js(p,'({frames:window.__flash.frames,empty:window.__flash.empty,hits:window.__flash.hits})') or {}; pics=js(p,'window.__flash.pics') or []
    for i,u in enumerate(pics):
        if u: open(f'{p.d}/flash-{tag}-{i}.jpg','wb').write(base64.b64decode(u.split(',')[1]))
    tell(p.name,'FRAME BY FRAME '+tag,frames=f.get('frames'),empty=f.get('empty'),single=len(f.get('hits',[])),first=f.get('hits',[])[:8]); return r
def cooling(p): return [i for i in range(7) if (p.nodes().get(f'btn.hud.spell.{i}') or {'value':'ready'})['value'] not in ('ready','')]
def hold(p,slot,tag,ms=4500):
    """A finger (or the pointer) rests on a spell while it cools down."""
    say=lambda: {k:d['value'] for k,d in p.nodes().items() if k.startswith(('btn.hud.spell','btn.hud.utility'))}
    before=say(); i=f'btn.hud.spell.{slot}' if slot is not None else 'btn.hud.utility'
    if p.touch: flash(p,'hold-'+tag,lambda:p.film('hold-'+tag,ms,120,dict(op='hold',id=i,force=True,ms=ms-700)))
    else: p.send(op='hover',id=i); flash(p,'hover-'+tag,lambda:p.film('hover-'+tag,ms,120)); p.send(op='hover',x=size(p)[0]//2,y=150)
    tell(p.name,'HELD '+tag,node=i,before=before,after=say())
def quick(p,slot,k=0,power=.8):
    """One cast without a film."""
    p.send(op='click',id=f'btn.hud.spell.{slot}',force=True); a=p.aim((.1,.25,.4)[k%3])
    if not a: return
    W,H=size(p); ang=a[2]
    if p.touch: p.send(op='drag',**{'from':[W*.5,H*.42],'to':[W*.5-math.cos(ang)*100,H*.42-math.sin(ang)*100],'steps':5,'step_ms':30})
    else: p.send(op='click_at',x=round(min(max(a[0][0]+math.cos(ang)*220,300),W-80)),y=round(min(max(a[0][1]+math.sin(ang)*220,110),H-120)),hold_ms=60 if p.game().get('live') else round(1200*power))
def over(p): return 'post_match' in p.look()[0]['modals']
def turned(p,w,h,tag):
    W,H=size(p); p.send(op='viewport',w=w,h=h); p.send(op='wait',ms=900); p.shot(f'{tag}-{w}x{h}'); truth(p,f'{tag}-{w}x{h}') if w>h else None; p.send(op='viewport',w=W,h=H); p.send(op='wait',ms=900); p.shot(f'{tag}-back'); truth(p,f'{tag}-back')
def step(owner):
    def run(f,*a):
        try: return f(*a)
        except Exception as e: tell('story','PROBLEM broke off '+getattr(f,'__name__','?')+' '+repr(e)[:300]); owner.problems.append('broke off '+repr(e)[:200]); traceback.print_exc()
    return run
def both(*jobs): t=[Thread(target=f,args=a) for f,*a in jobs]; [x.start() for x in t]; [x.join() for x in t]
def watches(p,tag):
    'btn.craft.cancel' in p.nodes() and p.click('btn.craft.cancel'); p.until(lambda h,u:'btn.party.watch' in u,40) or p.problem('is not offered to watch'); 'btn.party.watch' in p.nodes() and p.click('btn.party.watch'); on(p,'match_hud',40,tag)
def result(*people):
    for p in people: p.until(lambda h,u:'post_match' in h['modals'] and 'Artificer' in (u.get('readout.post.winner') or {'value':''})['value'] or 'Team' in (u.get('readout.post.winner') or {'value':''})['value'],60) or p.problem('no result')
    time.sleep(1); v={p.name:((p.nodes().get('readout.post.winner') or {}).get('value'),(p.nodes().get('list.post.stats') or {}).get('value')) for p in people}; tell('story','THE RESULT ON ALL PAGES',**v); [p.shot('result') for p in people]; len({x[0] for x in v.values()})==1 or people[0].problem('the pages name different winners')
