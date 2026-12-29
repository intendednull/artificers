from a46 import *
from a47 import party,lobby,reload,on
import re
TRACE="""(() => {
 const tr=window.walkTrace=[];let last='',seq=-1;
 setInterval(()=>{try{
 let s=window.__artificers_ui.snapshot();if(typeof s==='string')s=JSON.parse(s);
 if(!s)return;const n=s.nodes; const g=window.__artificers_game?.state?.()??{};
 const cards=[], get=k=>n[k]?.value||n[k]?.label;
 for(let i=0;i<6;i++){const v=n['hud.artificer.'+i+'.lives'];if(v)cards.push([v.value==='Out'?0:[...(v.value||'')].length,v.selected||false]);}
 const pick={}; for(const [k,v] of Object.entries(n)) if(k.includes('toast')||k==='hud.banner.turn'||k.includes('utility')||k.startsWith('btn.hud.spell.')){const b=v.bounds;pick[k]=[k.includes('spell.')?'':get(k),b&&[b.x,b.y,b.w,b.h].map(Math.round)];}
 let obs=null;
 if(g.running&&!g.catching_up){try{obs=window.__artificers_game.observe('brief');if(typeof obs==='string')obs=JSON.parse(obs)}catch{}}
 const hp=Array.from({length:6},(_,i)=>get('hud.artificer.'+i+'.hp'));
 const e={cards,bar:get('hud.banner.turn'),why:get('readout.post.why'),winner:get('readout.post.winner'),replay:get('readout.replay.status'),mods:s.open_modals,screen:s.active_screen,pick};
 const key=JSON.stringify([e.screen,e.mods,e.cards,e.bar,e.why,e.winner,e.replay?.split(' /')[0],e.pick,hp,g.lives]);
 if((key!==last||g.cast_seq!==seq||obs?.events?.length)&&tr.length<7000){tr.push({...e,at:Date.now(),tick:g.tick,lives:g.lives,casts:g.cast_seq!==seq?g.recent_casts:[],hp,events:obs?.events,health:obs?.artificers?.map(a=>[a.hp,a.pos])});last=key;seq=g.cast_seq;}
 }catch{}},100);
})()"""
def init(*pages):
    for p in pages:
        p.send(op='eval',js=CLIP,onload=True)
        p.send(op='eval',js=TRACE,onload=True)
        p.send(op='downloads')
    reload(pages[0])
def save(p,tag):
    v=js(p,'window.walkTrace') or []
    json.dump(v,open(p.d+'/trace-'+tag+'.json','w'))
    changes=[]
    for e in v:
        if e.get('cards') and (not changes or changes[-1][1]!=e['cards']): changes.append([e.get('tick'),e['cards']])
    tell(p.name,'history '+tag,changes=changes,records=len(v))
def sizes(p,size):
    w,h,side=size
    p.send(op='viewport',w=w,h=h);p.send(op='cutouts',side=side,bottom=16);p.send(op='wait',ms=500)
def read_ui(p):
    return js(p,"""(() => {let s=window.__artificers_ui.snapshot();if(typeof s==='string')s=JSON.parse(s);return Object.fromEntries(Object.entries(s.nodes).filter(([k])=>/^(modal.post_match|btn.replay|slider.replay|btn.post|readout.post|list.post|badge.post|panel.post|readout.replay|panel.replay|err\\.|btn.create|btn.party|toast|station|hud.banner|hud.toast|btn.hud.spell|btn.hud.utility)/.test(k)).map(([k,v])=>[k,[v.label,v.value,v.error_text,v.bounds&&[v.bounds.x,v.bounds.y,v.bounds.w,v.bounds.h].map(Math.round)]]))})()""") or {}
def record(p,tag):
    u=read_ui(p)
    p.shot(tag)
    modal=u.get("modal.post_match")
    if modal and modal[3]:
        x,y,w,h=modal[3]
        for k,v in u.items():
            if k.startswith('btn.post.') and v[3]:
                l,t,a,b=v[3]
                if l<x-1 or t<y-1 or l+a>x+w+1 or t+b>y+h+1:p.problem('footer outside frame '+tag+' '+k)
    tell(p.name,tag,nodes=u)
    return u
def waitpost(p,limit=120):
    return p.until(lambda h,u:'post_match' in h['modals'] and 'readout.post.winner' in u,limit)
def replay(p,tag,seek=False):
    if not p.until(lambda h,u:'readout.replay.status' in u,30):
        p.problem('no viewer '+tag);p.shot('failed-'+tag);return
    for i in range(5):
        v=p.nodes().get('btn.replay.speed',{}).get('value','')
        if '4' in v and '0.' not in v: break
        p.click('btn.replay.speed')
    p.shot(tag+'-starts')
    if tag=="immediate" and p.touch:seek=True
    if seek:
        p.send(op='wait',ms=4000)
        b=p.nodes().get('slider.replay.timeline',{}).get('bounds','')
        if ',' in b:
            x,y,w,h=map(float,b.split(','))
            p.send(op='click_at',x=round(x+w-2),y=round(y+h/2))
    if not p.until(lambda h,u:any(x in u.get('readout.replay.status',{}).get('value','') for x in ('Finished','Verified','Different','Incomplete')),300):
        p.problem('did not finish '+tag)
    record(p,tag+'-end')
    if p.touch:
        for size in [small,medium]:
            sizes(p,size)
            record(p,tag+'-timeline-'+str(size[0]))
    if 'btn.replay.toggle_log' in p.nodes():
        if 'panel.replay.cast_log' not in p.nodes():p.click('btn.replay.toggle_log')
        p.send(op='wait',ms=600); record(p,tag+'-log')
        if 'btn.replay.log_filter' in p.nodes():
            p.click('btn.replay.log_filter');p.send(op='wait',ms=500);record(p,tag+'-highlights')
    save(p,tag)
    out(p)
def replay_three(p):
    path,code=export(p,'post')
    p.click('btn.post.watch_replay'); replay(p,'immediate')
    if path:
        p.click('station.hub.simulator','btn.title.replay_import');p.send(op='wait',ms=700)
        p.send(op='file',id='btn.import.replay_file',path=path,accept='.artreplay');replay(p,'file',True)
    if code:
        p.click('station.hub.simulator','btn.title.replay_import');p.send(op='wait',ms=700)
        js(p,"localStorage.setItem('__clip',window.__copied||'')");p.click('btn.import.paste');p.send(op='wait',ms=1000)
        p.click('btn.import.confirm');replay(p,'code',True)
    else:p.problem('no code copied')
def watch(p):
    if 'btn.craft.cancel' in p.nodes():p.click('btn.craft.cancel')
    if not p.until(lambda h,u:'btn.party.watch' in u,45):p.problem('no Watch');p.shot('missing-watch');return
    p.click('btn.party.watch');on(p,'match_hud',45,'watching')
def check_end(p,tag,mode):
    if not waitpost(p,70):
        p.problem('summary missing');p.shot('missing-end');return
    u=record(p,tag);save(p,tag)
    tell(p.name,'final state',**state(p))
    if mode==MODE and 'panel.post.cast_log' in u:
        if not p.touch and u.get('panel.post.cast_log',[0]*4)[3]:
            p.send(op='scroll',at='panel.post.cast_log',dy=115)
            p.shot(tag+'-scrolled')
        lines=(u['panel.post.cast_log'][1] or '').splitlines()
        tell(p.name,'credited',rows=[x for x in lines if ' KO' in x])
    if mode!=MODE and 'readout.post.why' in u:p.problem('unexpected reason')
def run_parallel(*jobs):
    def wrapped(f):
        try:f()
        except Exception:traceback.print_exc();tell('story','script exception',error=traceback.format_exc()[-500:])
    ts=[Thread(target=wrapped,args=(f,)) for f in jobs]
    for t in ts:t.start()
    for t in ts:t.join()
small=(640,360,59)
medium=(667,375,44)
