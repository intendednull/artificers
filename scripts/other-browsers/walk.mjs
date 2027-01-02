// W3C WebDriver, shared by the three desktop browsers. The only game origin is loopback.
import {materials} from './visual.mjs';
import {writeFileSync, appendFileSync} from 'node:fs';
import {setTimeout as sleep} from 'node:timers/promises';

const {BROWSER} = process.env;
const caps = {
  safari: {browserName:'safari'},
  firefox: {browserName:'firefox', 'moz:firefoxOptions':{prefs:{
    'webgl.force-enabled':true, 'gfx.webrender.software':true,
  }}},
  chromium: {browserName:'chrome', 'goog:chromeOptions':{args:['--mute-audio','--ignore-gpu-blocklist','--use-gl=angle','--use-angle=gl','--disable-gpu-compositing']}},
};
let session = '';
async function wd(path, body, method = body ? 'POST' : 'GET') {
  const response = await fetch('http://127.0.0.1:4444/session'+session+path, {
    method, headers:{'Content-Type':'application/json'}, body:JSON.stringify(body),
    signal:AbortSignal.timeout(90000),
  });
  const {value} = await response.json();
  if (!response.ok) throw Error(path+' '+value.error+' '+value.message);
  return value;
}
const js = (expression,...args) => wd('/execute/sync',{script:'return '+expression,args});
async function until(description, read, ms=20000) {
  const end = Date.now()+ms;
  do {
    const result = await read();
    if (result) return result;
    await sleep(200);
  } while (Date.now()<end);
  throw Error('Timed out waiting for '+description);
}
const out = 'pictures/'+BROWSER+'/';
const origin = 'http://127.0.0.1:18080';
const node = id => js('window.__artificers_ui.snapshot().nodes[arguments[0]]',id);
const game = () => js('window.__artificers_game.state()');
const lost = 'document.querySelector(\'[data-qa="overlay.shell.context_lost"]\')';
async function shot(name) {
  const logs = await js('window.walkLogs');
  if (logs) appendFileSync(out+'console.txt', name+'\n'+logs.join('\n')+'\n');
  writeFileSync(out+name+'.png',Buffer.from(await wd('/screenshot'),'base64'));
  if (BROWSER==='safari') {
    const data=await js('window.readFrame?.()').catch(error=>{
      console.log('Frame read failed',error.message.slice(0,160));
      return null;
    });
    if (data) writeFileSync(out+name+'-frame.png',Buffer.from(data,'base64'));
    else if (name==='lab') console.log('::warning::No direct Safari frame. Visual comparison remains open.');
    else console.log(name,'no direct frame');
  }
  if (!logs || logs.some(l=>/^(error|webglcontext)/.test(l))) {
    console.log(name,'see console errors');
    process.exitCode = 1;
  }
}
async function check(name, run) {
  console.log('start',name);
  try {
    await run();
    console.log('pass',name);
  } catch (error) {
    console.log('FAIL',name,error.message);
    process.exitCode = 1;
    await shot(name+'-failure').catch(console.error);
  }
}
const actions = (type, steps) => wd('/actions',{actions:[{type,id:type,
  ...(type==='pointer'?{parameters:{pointerType:'mouse'}}:{}),actions:steps}]});
async function point(b, dx=0, dy=0) {
  const x=Math.round(b.x+b.w/2), y=Math.round(b.y+b.h/2);
  await actions('pointer',[
    {type:'pointerMove',x,y,duration:100},
    {type:'pause',duration:250},{type:'pointerDown',button:0},{type:'pause',duration:200},
    ...(dx||dy?[{type:'pointerMove',x:x+dx,y:y+dy,duration:300},{type:'pause',duration:150}]:[]),
    {type:'pointerUp',button:0},
  ]);
  await sleep(250);
}
async function click(id) {
  const b = await until(id,async()=>{
    const n = await node(id);
    return n?.enabled && n.bounds;
  });
  await point(b);
}
// Safari takes the picture of a tab away when it has been behind others. Its dialog then covers the game.
async function front(handle) {
  await wd('/window',{handle});
  await sleep(1500);
  if (!await js(`!!${lost} && getComputedStyle(${lost}).display!=='none'`)) return;
  const old = await js('performance.timeOrigin');
  const r = await js(lost+'.querySelector("button").getBoundingClientRect().toJSON()');
  await point({...r,w:r.width,h:r.height});
  await until('the page after a lost picture',()=>js(`performance.timeOrigin!==arguments[0] && window.__artificers_ui?.view().synced && !document.getElementById('artificers-loading')`,old),75000);
  console.log('the tab had lost its picture and was reloaded');
}
async function type(id,text) {
  await click(id);
  const old = (await node(id)).value ?? '';
  const keys = '\uE010'+'\uE003'.repeat(old.length)+text;
  await actions('key',[...keys].flatMap(value=>[{type:'keyDown',value},{type:'keyUp',value}]));
  await until(id+' text',async()=> (await node(id)).value===text);
}
async function ready(label) {
  const result = await until(label,()=>js(`(${lost} && 'lost') ||
    (window.__artificers_ui?.view().synced && !document.getElementById('artificers-loading') && performance.now())`),75000);
  console.log(label,'ready ms',result,await js(`[innerWidth,innerHeight,devicePixelRatio,document.getElementById('artificers').getContext('webgl2')?.isContextLost()]`));
  await shot(label);
  if (result==='lost') {
    const time = await js('performance.timeOrigin');
    const rect = await js(lost+'.querySelector("button").getBoundingClientRect().toJSON()');
    await point({...rect,w:rect.width,h:rect.height});
    await until('new document',()=>js('performance.timeOrigin!==arguments[0]',time));
    await until('reload',()=>js(`!!${lost} || (!!window.__artificers_ui && !document.getElementById('artificers-loading'))`),75000);
    console.log('lost after reload',await js('!!'+lost));
    await shot(label+'-reload');
    if (await js('!!'+lost)) throw Error('context lost after reload');
  }
}
async function open(label,query='',host=origin) {
  await wd('/url',{url:host+'/index.html?bot_books=fixed&'+query});
  await ready(label);
}
async function lab() {
  if (await node('btn.welcome.guest')) await click('btn.welcome.guest');
  await until('Lab',()=>js(`window.__artificers_ui.snapshot().nodes['station.hub.simulator']?.enabled &&
    !window.__artificers_ui.snapshot().open_modals.length`));
  console.log('Lab ms including input',await js('performance.now()'));
}
async function book() {
  await click('station.hub.crafting');
  await shot('anvil');
  await click('canvas.craft.testbox');
  await until('preview',async()=>/^fired /.test((await node('canvas.craft.testbox')).value));
  await shot('preview');
  await click('btn.craft.books');
  await type('input.codex.name','nightbird');
  await click('btn.codex.close');
  await click('btn.craft.save_back');
  await lab();
  await sleep(1600);
  await wd('/refresh',{});
  await ready('saved');
  await click('station.hub.crafting');
  await click('btn.craft.books');
  if ((await node('input.codex.name')).value!=='nightbird') throw Error('book missing');
  await shot('found');
}
async function select(id,label) {
  await click(id);
  const rect = await until(label,()=>js('window.__artificers_ui.options(arguments[0]).find(o=>o.label===arguments[1])?.rect',id,label));
  await point(rect);
  await until(label,async()=> (await node(id)).value===label);
}
async function match(style) {
  await open(style+'-home','timescale=4');
  await lab();
  await click('station.hub.simulator');
  await click('btn.title.quick_duel');
  await until('Easy Bot',async()=> (await node('btn.lobby.team.1'))?.label?.includes('Easy Bot'));
  if (style==='live') await select('select.lobby.play_style','Live Trial');
  if (style==='duel') {
    await click('btn.lobby.toggle_rules');
    await select('select.lobby.sd_round','Round 6');
    await click('btn.lobby.toggle_rules');
  }
  await shot(style+'-lobby');
  await click('btn.lobby.toggle_ready');
  await click('btn.lobby.start_match');
  let cast=false, last=-1;
  await until(style+' result',async()=>{
    if (await node('readout.post.winner')) return true;
    const g = await game();
    if (!g.running || g.outcome || (!g.live && (g.driver!=='human'||g.phase!=='Action'))) return false;
    if (!g.live && cast) {
      if (last!==g.turn) {
        for (let k=0;k<7;k++) {
          const slot=(g.turn+k)%7;
          const ok=await js('!window.__artificers_game.act({steps:[{cast:{slot:arguments[0],aim_deg:45,power:0.7,retreat:"stay"}}]}).error',slot);
          if (ok) { last=g.turn; break; }
        }
      }
      return false;
    }
    const b = (await node('canvas.hud.world'))?.bounds;
    if (!b) return false;
    await point({x:b.x+b.w*.61,y:b.y+b.h*.36,w:0,h:0});
    const after = await game();
    if (!cast && after.cast_seq>g.cast_seq && after.recent_casts.some(c=>c.artificer===0 && c.kind==='cast')) {
      cast=true;
      console.log(style,'player cast',after.tick);
      await shot(style+'-cast');
    }
    return false;
  },240000);
  console.log(style,(await node('readout.post.winner')).value);
  await shot(style+'-result');
  if (!cast) throw Error('No player cast observed');
}
async function room() {
  await open('host');
  await lab();
  await click('station.hub.simulator');
  await click('btn.title.create_room');
  await click('btn.create.confirm');
  const code = await until('room',async()=> (await node('badge.lobby.room_code'))?.value);
  if (!/^[A-Z0-9]{6}$/.test(code)) throw Error('bad room');
  const host = await wd('/window');
  const {handle} = await wd('/window/new',{type:'window'});
  await wd('/window',{handle});
  await open('guest','','http://localhost:18080');
  await lab();
  await click('station.hub.simulator');
  await click('btn.title.join_room');
  await type('input.join.room_code',code);
  await click('btn.join.confirm');
  for (const side of ['guest','host']) {
    if (side==='host') await wd('/window',{handle:host});
    await until(side+' two seats',async()=> (await node('badge.lobby.room_code'))?.value===code &&
      (await node('btn.lobby.team.1')) && /Relay/.test((await node('badge.lobby.transport')).value));
    await shot('joined-'+side);
  }
  // Still in the host's window. A second tab of this browser must leave the seat alone, and a reload return to it.
  // A page that is still loading has no answer yet.
  const seated = () => js(`window.__artificers_ui?.snapshot().nodes['badge.lobby.room_code']?.value===arguments[0]`,code);
  const second = (await wd('/window/new',{type:'tab'})).handle;
  await wd('/window',{handle:second});
  await wd('/url',{url:origin+'/index.html?bot_books=fixed'});
  await until('second tab',()=>js(`window.__artificers_ui?.view().synced && !document.getElementById('artificers-loading')`),75000);
  for (let k=0;k<15;k++) {
    if (await seated()) throw Error('the second tab took the seat');
    await sleep(200);
  }
  await shot('second-tab');
  console.log('second tab in the Lab, Web Locks',await js('!!navigator.locks'));
  await wd('/window',{handle:host});
  await until('host still seated',seated,5000);
  // The browser's own word first: a tab whose lock is stolen hears of it, and the thief keeps it.
  await js(`void navigator.locks.request('walk.steal',()=>new Promise(()=>{})).catch(e=>{window.walkStolen=e.name})`);
  await wd('/window',{handle:second});
  await js(`void navigator.locks.request('walk.steal',{steal:true},()=>{window.walkHas=true; return new Promise(()=>{});})`);
  await until('the stolen lock',()=>js('window.walkHas'),5000);
  await wd('/window',{handle:host});
  const heard = await until('word of the stolen lock',()=>js('window.walkStolen'),5000);
  console.log('a stolen lock ends with',heard);
  if (heard!=='AbortError') throw Error('unexpected end of a stolen lock');
  // Each takes the seat from the other on purpose, and the other one stays out.
  const line = async () => !!(await node('btn.seat.return'))?.enabled;
  for (const [taker,loser] of [[second,host],[host,second]]) {
    await front(taker);
    await until('the line about the seat',line,15000);
    await shot(taker===second ? 'way-back' : 'way-back-again');
    const trace = (at) => js(`(() => { const u = window.__artificers_ui, s = u.snapshot(), b = s.nodes['btn.seat.return'], l = ${lost};
      const r = b?.bounds, x = r && r.x + r.w / 2, y = r && r.y + r.h / 2, top = r && document.elementFromPoint(x, y);
      return JSON.stringify({ at: arguments[0], t: Math.round(performance.now()), vis: document.visibilityState, focus: document.hasFocus(), frame: u.view().frame,
        lost: !!l && getComputedStyle(l).display, screen: s.active_screen, modals: s.open_modals, button: b && [b.enabled, r], top: top && (top.id || top.tagName + '.' + top.className),
        code: !!s.nodes['badge.lobby.room_code'], toasts: Object.entries(s.nodes).filter(([k]) => k.startsWith('toast.')).map(([, n]) => n.label), locks: window.walkLocks }); })()`, at).catch((e) => e.message);
    console.log('TRACE', await trace('before'));
    await js(`(() => { for (const t of ['pointerdown', 'pointerup', 'mousedown', 'mouseup']) addEventListener(t, (e) => console.log('EVENT ' + t + ' ' + Math.round(e.clientX) + ',' + Math.round(e.clientY) + ' ' + (e.target.id || e.target.tagName) + ' ' + Math.round(performance.now())), true); })()`);
    await click('btn.seat.return');
    for (let k = 0; k < 20 && !await seated(); k++) { console.log('TRACE', await trace('after ' + k)); await sleep(500); }
    await until('the seat in this tab',seated,20000);
    await front(loser);
    await until('the other tab in the Lab',async()=>!await seated() && await line(),20000);
    await sleep(5000);
    if (!await line()) throw Error('the other tab took the seat back');
    await front(taker);
    await until('the seat is kept',seated,20000);
    console.log('the seat was taken over and kept');
  }
  for (const bare of [false,true,false,true,false]) {
    await js(`sessionStorage.${bare ? "setItem('walk.no_locks','1')" : "removeItem('walk.no_locks')"}`);
    const old = await js('performance.timeOrigin');
    await wd('/refresh',{});
    const drawn = await until('host page',()=>js(`performance.timeOrigin!==arguments[0] && window.__artificers_ui?.view().synced && Math.round(performance.now())`,old),75000);
    await until('host back after a reload',seated,75000);
    console.log(bare?'without Web Locks':'with Web Locks','drawn ms',drawn,'host back ms',await js('Math.round(performance.now())'),
      'asked and answered',JSON.stringify(await js('window.walkLocks ?? null')));
  }
}
try {
  const start = await wd('',{capabilities:{alwaysMatch:caps[BROWSER]}});
  session = '/'+start.sessionId;
  console.log(BROWSER,start.capabilities.browserVersion);
  await wd('/window/rect',{width:1200,height:800,x:0,y:0});
  await check('triangle',async()=>{
    await wd('/url',{url:origin+'/triangle.html'});
    await until('120 frames',()=>js('window.framesOK===120'),45000);
    await shot('triangle');
  });
  if (process.env.LADDER==='1') {
    for (const [name,opts] of [['minimal','fx=0&blit=sprite'],['mesh','fx=0'],['effects','blit=sprite']]) {
      await check(name,async()=>{await open(name,opts); await sleep(2500); await shot(name+'-settled');});
    }
  }
  await check('default',async()=>{
    await open('welcome');
    if (await node('input.welcome.name')) {
      await type('input.welcome.name','nova');
      await shot('keyboard');
      await click('btn.welcome.enter');
    }
    await lab();
    await shot('lab');
    console.log('audio after tap',await js('JSON.parse(window.__artificers_audio.snapshot()).ctx'));
    await until('audio running',()=>js('JSON.parse(window.__artificers_audio.snapshot()).ctx==="running"'));
    if (await js('JSON.parse(window.__artificers_audio.snapshot()).errors')) throw Error('Audio errors after gesture');
  });
  await check('book',book);
  await check('materials',async()=>{
    await open('practice-home');
    await lab();
    await materials({click,select,node,game,actions,point,shot,until});
  });
  for (const style of ['duel','live']) await check(style,()=>match(style));
  await check('touch',async()=>{
    await open('compact','layout=compact_touch');
    await lab();
    await click('station.hub.simulator');
    await click('btn.title.sandbox');
    await until('sandbox',async()=> (await game()).sandbox);
    const before=await game();
    const [w,h]=await js('[innerWidth,innerHeight]');
    const x=Math.round(w*.65),y=Math.round(h*.42);
    await wd('/actions',{actions:[{type:'pointer',id:'finger',parameters:{pointerType:'touch'},actions:[
      {type:'pointerMove',x,y,duration:0},{type:'pointerDown',button:0},{type:'pause',duration:250},
      {type:'pointerMove',x:x-72,y:y+28,duration:350},{type:'pause',duration:250},{type:'pointerUp',button:0},
    ]}]});
    await until('touch cast',async()=> (await game()).cast_seq>before.cast_seq,5000);
    await shot('touch');
  });
  await check('restore',async()=>{
    await open('before-loss');
    await lab();
    const old=await js('performance.timeOrigin');
    await js(`(()=>{const ext=document.getElementById('artificers').getContext('webgl2').getExtension('WEBGL_lose_context');
      ext.loseContext();setTimeout(()=>ext.restoreContext(),2000);})()`);
    await until('recovery dialog',()=>js('!!'+lost));
    writeFileSync(out+'restoring.png',Buffer.from(await wd('/screenshot'),'base64'));
    await until('automatic reload',()=>js('performance.timeOrigin!==arguments[0]',old));
    await ready('restored');
    await lab();
  });
  await check('room',room);
} finally {
  if (session) await wd('',undefined,'DELETE');
}
