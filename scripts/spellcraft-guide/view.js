// The host embeds the rendered frames and the compiler's catalog in this
// document. Decode just the current pair, including on a phone or offline.
const by=id=>document.getElementById(id);
const $=(el,q)=>el.querySelector(q);
const site='https://artificers.fly.dev/';
const links='target="_blank" rel="noopener"';
const safe=x=>String(x).replaceAll('&','&amp;').replaceAll('<','&lt;').replaceAll('>','&gt;').replaceAll('"','&quot;');
// Key the first visible tick to the lesson title. Reordering the in-game
// list must not move a late Fuse frame to an unrelated comparison.
const sections = {
  Movement: {'Ride or grapple':11, 'Catch the lift':23, 'Rocket jump':10, 'Dash or recoil':8},
  Enhancements: {'Ball speed':4, 'Range or Size':20, 'Power or Force':22},
  Terrain: {'Through the wall':10, 'Build or carve':16, 'Shape the ruins':12, 'Cut or collapse':23},
  'Gas & liquid': {'Send in the mist':26, 'Leave a trail':21, 'Steam or acid':31, 'Ignite the cloud':29},
  'Flight & Split': {'Move Split':14, 'Split on bounce':17, 'Pick a flight':9, 'Fan or ring':9},
  Triggers: {'Set a trap':64, 'Chase the spark':37, 'Along the way':27,
    'Sticky charge':22, 'Longer fuse':64, 'On expiry':317},
  Fields: {'Gravity Well':31, 'Hold the vortex':321}
};
const groups = Object.entries(sections).map(([section, titles]) => [
  section, db.pairs.flatMap((pair, i) => Object.hasOwn(titles, pair.title) ? [i] : [])
]);
const posters = Object.assign({}, ...Object.values(sections));
const extra = db.pairs.flatMap((pair,i) => Object.hasOwn(posters,pair.title) ? [] : [i]);
if (extra.length) groups.push(['More comparisons',extra]);
const orders = groups.flatMap(([,ids]) => ids);
const cards=Object.fromEntries(db.cards.map(c=>[c.id,c]));
const lookup=Object.fromEntries(db.runes.map(r=>[r.raw,cards[r.id]]));
const navGroups=['Modifier','Trigger','Enhancement'].map(type=>[type+'s',db.cards.filter(c=>c.class===type).sort((a,b)=>a.label.localeCompare(b.label)).map(c=>c.id)]);
function glyph(id){
 const strokes=db.glyphs[id].split(' ').map(s=>'M'+s.match(/\d\d/g).map(p=>p[0]+','+p[1]).join(' '));
 return '<svg viewBox="-1.3 -1.3 11.6 11.6" fill="none" stroke-width="0.95" stroke="currentColor" stroke-linejoin="round" stroke-linecap="square" aria-hidden="true"><path d="'+strokes.join(' ')+'"/></svg>';
}
function fmt(sec){return String(Number(sec.toFixed(2)))}
function facts(c){return '<strong>'+c.price+(c.price===1?' pt':' pts')+'</strong> <span class="wait">· '+fmt(c.ticks/60)+' s live</span> <span class="wait">· '+(c.turns===0?'every turn':c.turns+(c.turns===1?' turn':' turns'))+'</span>'}
function liveLink(o,text,desc){return '<a href="'+site+safe(o.link)+'" '+links+' aria-label="'+safe(desc)+'">'+text+' ↗</a>'}
const players=[...document.querySelectorAll('article')].map(a=>({el:a,ctx:$(a,'canvas').getContext('2d')}));
const initial = db.pairs.findIndex(pair => pair.title === 'Catch the lift');
const state = {lesson: initial < 0 ? orders[0] : initial, rune:'carry', library:false};
let tick=0,limit=140,decoded=null,playing=false,poster=true,prevTime=0,rest=0,requestId=0,requestAnimation=0;
function pace(){
 const s=by('speed');
 return Number(s.value)*60;
}
function seek(n){
 if(!decoded)return;
 tick=Math.min(limit,Math.max(0,Math.round(n)));
 by('scrub').value=tick;
 by('elapsed').value=(tick/60).toFixed(2)+' / '+(limit/60).toFixed(2)+' s';
 by('scrub').setAttribute('aria-valuetext','Tick '+tick+' of '+limit);
 const bytes=160*120*4;
 players.forEach((p,i)=>p.ctx.putImageData(new ImageData(decoded[i].subarray(tick*bytes,(tick+1)*bytes),160,120),0,0));
}
function animation(now){
 if(!playing)return;
 rest+=Math.min(.1,Math.max(0,(now-prevTime)/1000))*pace();
 prevTime=now;
 if(rest>=1){seek(tick+Math.floor(rest));rest%=1;}
 if(tick===limit){play(false);return}
 requestAnimation=requestAnimationFrame(animation);
}
function play(on){
 if(on&&!decoded)return;
 cancelAnimationFrame(requestAnimation);
 playing=on;
 if(on){
   if(poster||tick===limit)seek(0);
   poster=false;prevTime=performance.now();rest=0;
   requestAnimation=requestAnimationFrame(animation);
 }
 by('play').textContent=on?'Pause':decoded&&tick===limit?'Replay':'Play both';
}
function step(n){poster=false;play(false);seek(n)}
function navigate(key){
 const next=state.library?'rune/'+key:'cast/'+key;
 if(location.hash.slice(1)===next){route();return}
 location.hash=next;
}
function stepLesson(n){
 const i=(orders.indexOf(state.lesson)+orders.length+n)%orders.length;
 navigate(orders[i]);
}
function nav(library,selected){
 const parent=by('list'),selection=by('picker');
 const label=library?'Choose a rune':'Choose a comparison';
 parent.setAttribute('aria-label',label);selection.setAttribute('aria-label',label);
 if(parent.dataset.type!==String(library)){
  parent.dataset.type=String(library);
  parent.replaceChildren();selection.replaceChildren();
  const source=library?navGroups:groups;
  for(const [heading,keys] of source){
    const optgroup=document.createElement('optgroup');optgroup.label=heading;selection.append(optgroup);
    const h=document.createElement('h3');h.textContent=heading;parent.append(h);
    for(const k of keys){
     const el=document.createElement('button');
     const title=library?cards[k].label:db.pairs[k].title;
     const pair=library?null:db.pairs[k];
     const key=library?k:pair.options[1].tokens.at(-1).id;
     el.innerHTML=glyph(key)+'<span>'+safe(title)+'</span>';
     el.dataset.key=k;el.addEventListener('click',()=>navigate(k));
     parent.append(el);optgroup.append(new Option(title,k));
    }
  }
 }
 selection.value=selected;
 for(const el of parent.querySelectorAll('button')){
    const current=el.dataset.key===String(selected);
    el.setAttribute('aria-pressed',current);
    if(current&&parent.clientHeight){
       const y=el.getBoundingClientRect().top-parent.getBoundingClientRect().top;
       if(y<0||y+el.offsetHeight>parent.clientHeight)parent.scrollTop+=y-parent.clientHeight/2;
    }
 }
}
async function showCast(n){
 const ticket=++requestId;
 play(false);decoded=null;poster=true;
 for(const name of ['play','minus','plus','scrub'])by(name).disabled=true;
 state.lesson=n;
 const pair=db.pairs[n], position=orders.indexOf(n);
 nav(false,n);
 by('title').textContent=pair.title;
 by('counter').textContent=groups.find(r=>r[1].includes(n))[0]+' · '+String(position+1).padStart(2,'0')+' / '+orders.length;
 by('rule').textContent=pair.rule;
 by('aim').textContent='Same launch · '+pair.launch[0]+'° · '+pair.launch[1]+'% throw strength';
 by('status').textContent='Loading the casts…';
 pair.options.forEach((o,i)=>{
   const {el,ctx}=players[i];
   ctx.clearRect(0,0,160,120);
   $(el,'h3').textContent=o.summary;
   $(el,'.routing').innerHTML=o.tokens.map(({name,id},idx)=>{
     const cat=(lookup[id]||cards[id]).class;
     const sep=idx?'<span class="sep">'+(cat==='Trigger'||cat==='Emitter'?'→':'+')+'</span>':'';
     return sep+'<span class="token" data-tag="'+cat+'">'+glyph(id)+safe(name)+'</span>';
   }).join('');
   $(el,'.resource').innerHTML='<span class="data">'+facts(o)+'</span>'+liveLink(o,'Try '+(i?'B':'A'),(i?'Second':'First')+' cast in the game');
   $(el,'canvas').setAttribute('aria-label',o.summary+' '+o.tokens.map(t=>t.name).join(', '));
 });
 try{
    const data=await Promise.all(captures[n].map(unpack));
    if(ticket!==requestId)return;
    decoded=data;limit=captures[n][0].count-1;
    by('scrub').max=limit;seek(posters[pair.title] ?? 20);
    by('status').textContent='';
    for(const name of ['play','minus','plus','scrub'])by(name).disabled=false;
 }catch(error){
    if(ticket!==requestId)return;
    by('status').textContent='Use a recent browser with DecompressionStream to play the comparisons. The recipe links still work.';
    console.error(error);
 }
}
function menu(node,entries,defaultKey){
 node.replaceChildren(...entries.map(e=>new Option(e.title.split(' · ').slice(1).join(' · ')||e.title,e.key)));
 const index=entries.findIndex(e=>e.raw===defaultKey);
 node.selectedIndex=Math.max(0,index);
}
for(const emitter of ['liquid','brush']){
  menu(by(emitter),db.grid.map(row=>row.emitter).filter(e=>e.id===emitter),emitter);
  by(emitter).onchange=renderGrid;
}
function showRune(id){
 ++requestId;play(false);decoded=null;
 state.rune=id;
 const card=cards[id];
 nav(true,id);
 const choice=db.runes.filter(r=>r.id===id);
 menu(by('variant'),choice,id);
 by('override').hidden=choice.length<2;
 by('category').textContent=card.class+(choice.length===1?'':' · '+choice.length+' choices');
 by('libTitle').innerHTML=glyph(id)+safe(card.label);
 by('introCard').textContent=card.summary;
 const examples=orders.filter(i=>db.pairs[i].options.some(o=>o.tokens.some(t=>lookup[t.id]?.id===id)));
 by('ex').replaceChildren();
 if(examples.length){
    const tag=document.createElement('div');tag.className='help';tag.textContent='See it in action';by('ex').append(tag);
    examples.forEach(i=>{
        const btn=document.createElement('button');btn.className='mini';btn.textContent=db.pairs[i].title;
        btn.onclick=()=>location.hash='cast/'+i;by('ex').append(btn);
    });
 }
 renderGrid();
}
function renderGrid(){
 const index=db.runes.findIndex(r=>r.key===by('variant').value);
 if(index<0)return;
 const choice=db.runes[index];
 by('how').textContent=(choice.class==='Trigger'?'Each trigger has a Ball after it as the payload. ':'Each recipe starts with a single emitter. ')+'Prices and waits cover the full spell. Idle runes cost zero.';
 const list=db.grid.filter(g=>!['brush','liquid'].includes(g.emitter.id)||by(g.emitter.id).value===g.emitter.key);
 by('entries').innerHTML=list.map(g=>{
    const c=g.rows[index],id=g.emitter.id,name=cards[id].label;
    const why=c.on?c.hint:(c.why||c.hint);
    const state=c.on?'Active · +'+c.delta+(c.delta===1?' pt':' pts'):'Idle · 0 pts';
    return '<div class="entry'+(c.on?'':' idle')+'"><div class="tag">'+glyph(id)+safe(name)+'</div><p>'+safe(why)+'</p><div class="data"><span class="state">'+state+'</span>'+facts(c)+'</div>'+liveLink(c,'Try','Try '+g.emitter.title+' with '+choice.title)+'</div>';
 }).join('');
}
function route(){
 const [kind,k]=location.hash.slice(1).split('/');
 state.library=kind==='rune';
 by('castTab').setAttribute('aria-pressed',!state.library);
 by('libTab').setAttribute('aria-pressed',state.library);
 by('compare').hidden=state.library;by('library').hidden=!state.library;
 if(state.library){
    const choice=db.runes.some(r=>r.id===k)?k:state.rune;
    showRune(choice);
 }else{
    showCast(orders.map(String).includes(k)?Number(k):state.lesson);
 }
}
by('castTab').onclick=()=>location.hash='cast/'+state.lesson;
by('libTab').onclick=()=>location.hash='rune/'+state.rune;
by('picker').onchange=e=>navigate(e.target.value);
by('variant').onchange=renderGrid;
by('minus').onclick=()=>step(tick-1);by('plus').onclick=()=>step(tick+1);
by('scrub').oninput=e=>step(Number(e.target.value));
by('play').onclick=()=>play(!playing);
document.addEventListener('keydown',e=>{
 if(state.library||e.altKey||e.ctrlKey||e.metaKey||['INPUT','SELECT','SUMMARY','A'].includes(e.target.tagName))return;
 if(e.code==='Space'&&e.target.tagName!=='BUTTON'){e.preventDefault();play(!playing)}
 if(e.code==='ArrowRight'){e.preventDefault();step(tick+1)}
 if(e.code==='ArrowLeft'){e.preventDefault();step(tick-1)}
});
document.addEventListener('visibilitychange',()=>{if(document.hidden)play(false)});
by('prev').onclick=()=>stepLesson(-1);by('next').onclick=()=>stepLesson(1);
window.addEventListener('hashchange',route);
route();
