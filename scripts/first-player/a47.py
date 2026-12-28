"""Shared by the stories of the browser update after v0.46.0. A page that is out of date: the page itself is the new one, and
its first message on a connection names an older version, so the real server refuses it as it would refuse an old page."""
from a45 import *
from a46 import MODE
OLDPAGE="""(() => { const cables = window.__cables = [], seen = new WeakSet(); window.__hellos = [];
const how = () => window.__old || (() => { try { return localStorage.getItem('__old'); } catch (e) { return null; } })() || '';
const wrap = (proto, kind) => { const send = proto.send; proto.send = function (data) { if (seen.has(this) || !(ArrayBuffer.isView(data) || data instanceof ArrayBuffer)) return send.call(this, data);
seen.add(this); const u = new Uint8Array(ArrayBuffer.isView(data) ? data.buffer.slice(data.byteOffset, data.byteOffset + data.byteLength) : data.slice(0));
const at = kind === 'rtc' ? 'rtc' : String(this.url).includes('/ws/party') ? 'party' : 'room'; cables.push({at, s: this}); const h = how().split(',');
const was = [...u.slice(0, 4)]; if (at === 'party' ? (h.includes('party') && u[1] === 3) : (h.includes(at) && u[1] === 11)) u[1] -= 1; if (at === 'room' && h.includes('sim') && u[1] === 11) u[2] ^= 1;
window.__hellos.push([at, was, [...u.slice(0, 4)]]); return send.call(this, u); }; };
wrap(WebSocket.prototype, 'ws'); if (window.RTCDataChannel) wrap(RTCDataChannel.prototype, 'rtc');
window.__cut = (at) => { let n = 0; for (const c of cables) if (c.at === at && c.s.readyState < 2) { c.s.close(); n++; } return n; }; })()"""
WORDS="""(() => { let s = window.__artificers_ui?.snapshot(); if (typeof s === 'string') s = JSON.parse(s); if (!s) return null; const o = {}; for (const [k, n] of Object.entries(s.nodes)) if (/^(err|toast)\\./.test(k)) o[k] = {says: n.error_text ?? n.label ?? n.value, box: n.bounds && [n.bounds.x, n.bounds.y, n.bounds.w, n.bounds.h]};
return {screen: s.active_screen, modals: s.open_modals, words: o, view: [innerWidth, innerHeight]}; })()"""
AGE='This page is out of date. Reload it to play online.'
def ready(*people):
    for p in people: p.send(op='eval',js=OLDPAGE,onload=True); p.send(op='eval',js=CLIP,onload=True)
def old(p,what): js(p,f"(localStorage.setItem('__old','{what}'),1)")
def new(p): js(p,"(localStorage.removeItem('__old'),window.__old='',1)")
def reload(p,name=None,ms=3000):
    if name: p.send(op='film_loading',reload=True,name=name,ms=ms,timeout_ms=90000)
    else: p.send(op='reload',timeout_ms=60000)
def expect(p,tag,text,limit=30,stay=False):
    """Waits for the words, then: where do they stand, are they whole on the screen, does a button lie over them?"""
    t=time.time(); seen={}; last=None
    while time.time()-t<limit:
        w=js(p,WORDS)
        if w:
            last=w
            for k,v in w['words'].items(): seen.setdefault((k,v['says']),round(time.time()-t,1))
            hit=next(((k,v) for k,v in w['words'].items() if text in (v['says'] or '')),None)
            if hit:
                p.shot(tag); k,v=hit; b=v['box']; bad=[]
                if not b: bad.append('no place on the screen')
                elif b[0]<0 or b[1]<0 or b[0]+b[2]>w['view'][0] or b[1]+b[3]>w['view'][1]: bad.append('not whole on the screen')
                for i,d in (p.nodes().items() if b else ()):
                    if i.startswith('btn.') and ',' in d['bounds']:
                        x,y,ww,hh=map(int,d['bounds'].split(','))
                        if min(x+ww,b[0]+b[2])-max(x,b[0])>1 and min(y+hh,b[1]+b[3])-max(y,b[1])>1 and k.startswith('err'): bad.append('under '+i)
                tell(p.name,'SAYS IT: '+tag,node=k,says=v['says'],after=round(time.time()-t,1),box=b,view=w['view'],screen=w['screen'],modals=w['modals'],bad=bad); bad and p.problem(tag+': '+'; '.join(bad)); return w
        time.sleep(.12)
    p.shot(tag+'-NOTHING'); p.problem(f'{tag}: never says "{text}"'); tell(p.name,'instead: '+tag,seen=[[*k,v] for k,v in seen.items()],now=last,hellos=js(p,'window.__hellos')); return None
def join_window(p,code):
    p.click('station.hub.simulator','btn.title.join_room'); p.send(op='wait',ms=500); p.type('input.join.room_code',code); p.click('btn.join.confirm')
def cancel(p):
    for b in ('btn.create.cancel','btn.join.cancel','btn.p2p.cancel','btn.party.close'):
        if b in p.nodes(): p.click(b); p.send(op='wait',ms=500)
def party(host,friends):
    """A party without books of their own."""
    host.look(); host.click('station.hub.simulator','btn.party.open'); host.type('input.party.name','Mara'); host.click('btn.party.create'); code=host.until(lambda h,u:'readout.party.code' in u)[1]['readout.party.code']['value']
    t=[Thread(target=first_visit,args=(p,name,'/#p='+code,size)) for p,name,size in friends]; [x.start() for x in t]; [x.join() for x in t]
    for p,_,size in friends: p.H=size[1] if size else 720
    host.H=720; n=len(friends)+1; host.until(lambda h,u:f'{n}/8' in (u.get('badge.party.status') or u.get('btn.party.open') or {'value':''})['value'],60) or host.problem('the party is not complete'); return code
def lobby(host,everybody):
    if 'btn.party.play' not in host.nodes(): host.click('station.hub.simulator','btn.party.open'); host.send(op='wait',ms=700)
    host.click('btn.party.play')
    for p in everybody: p.until(lambda h,u:'lobby_room' in h['screen'],60) or p.problem('is not in the lobby')
def on(p,screen,limit,tag):
    t=time.time(); r=p.until(lambda h,u:screen in h['screen'],limit); p.shot(tag); tell(p.name,tag,seconds=round(time.time()-t,1),screen=p.look()[0]['screen'],modals=p.look()[0]['modals'],banner=(p.nodes().get('hud.banner.turn') or {}).get('value')); r or p.problem(tag+': not on '+screen); return r
def give_up(p,tag):
    p.click('btn.hud.pause','btn.pause.forfeit'); p.send(op='wait',ms=500); 'btn.forfeit.confirm' in p.nodes() and p.click('btn.forfeit.confirm'); return summary_of(p,tag)
def summary_of(p,tag,limit=100):
    t=time.time(); p.until(lambda h,u:'post_match' in h['modals'],limit) or p.problem(tag+': no summary'); u=p.nodes(); g=lambda k:(u.get(k) or {}).get('value') or ''; w=g('readout.post.winner')
    tell(p.name,'SUMMARY '+tag,after=round(time.time()-t,1),winner=w,highlight=(u.get('badge.post.highlight') or {}).get('label'),stats=g('list.post.stats'),buttons={k:u[k]['label']+' '+u[k]['flags'] for k in u if k.startswith('btn.post')}); p.shot(tag); return w,(u.get('btn.post.rematch') or {}).get('label')
GOES_ON='You gave up · the match goes on'
def goes_on(p,tag,got):
    got==(GOES_ON,'Keep watching') or p.problem(f'{tag}: the summary says {got}')
def keep_watching(p,tag,live):
    """The bar and what else is left. And do the hands of somebody who gave up still move anything?"""
    p.click('btn.post.rematch'); p.send(op='wait',ms=1200); h,u,_=p.look(); bar=(u.get('hud.banner.turn') or {}).get('value') or ''; left=[k for k in u if k.startswith(('btn.hud.spell','btn.hud.utility','hud.round','hold.hud','btn.hud.touch','readout.hud','input.hud'))]; me=mine(p); g=p.game()
    tell(p.name,'WATCHES '+tag,bar=bar,rest=left,all=[k for k in u if k.startswith(('btn.','hud.'))][:60],me=me,seat=g.get('active_seat'),driver=g.get('driver')); p.shot(tag+'-watching')
    if not bar.startswith('Watching'): p.problem(f'{tag}: the bar says {bar}')
    if [k for k in left if 'spell' in k or (live and 'round' in k)]: p.problem(f'{tag}: still there {left}')
    before=[a.get('pos') for a in p.people()]; seq=p.game().get('cast_seq')
    if p.touch: p.send(op='drag',**{'from':[333,157],'to':[250,200],'steps':4,'step_ms':25}); p.send(op='drag',**{'from':[85,p.H*.72],'to':[140,p.H*.72],'steps':3,'step_ms':20,'hold_end_ms':700})
    else: p.send(op='click_at',x=640,y=300,hold_ms=300); p.send(op='key',key='KeyD',hold_ms=700)
    tell(p.name,'tried to cast and walk',before=before,after=[a.get('pos') for a in p.people()],casts=[seq,p.game().get('cast_seq')],me_now=mine(p),modals=p.look()[0]['modals'])
def reload_after(p,tag,live):
    """Back as themselves, with the same summary, and only to watch."""
    reload(p,tag,6000); p.until(lambda h,u:'match_hud' in h['screen'],40) or p.problem(tag+': not back in the match'); h,u,_=p.look(); tell(p.name,'first seen after the reload '+tag,modals=h['modals'],bar=(u.get('hud.banner.turn') or {}).get('value'),spells=[k for k in u if 'btn.hud.spell' in k][:3],words=js(p,WORDS)); p.shot(tag+'-back')
    got=summary_of(p,tag,40); goes_on(p,tag,got); return got
