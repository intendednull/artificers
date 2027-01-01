// W3C WebDriver, shared by the four engines. The only game origin is loopback.
import {writeFileSync, appendFileSync} from 'node:fs';
import {setTimeout as sleep} from 'node:timers/promises';
import {execFileSync} from 'node:child_process';

const {BROWSER, UDID} = process.env;
const caps = {
  safari: {browserName:'safari'},
  ios: {browserName:'safari', platformName:'iOS', 'safari:useSimulator':true, 'safari:deviceUDID':UDID},
  firefox: {browserName:'firefox', 'moz:firefoxOptions':{prefs:{
    'media.volume_scale':'0.0', 'webgl.force-enabled':true, 'gfx.webrender.software':true,
  }}},
  chromium: {browserName:'chrome', 'goog:chromeOptions':{args:['--mute-audio','--enable-unsafe-swiftshader']}},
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
async function shot(name) {
  writeFileSync('pictures/'+name+'.png',Buffer.from(await wd('/screenshot'),'base64'));
  if (UDID) execFileSync('xcrun',['simctl','io',UDID,'screenshot','pictures/'+name+'-device.png']);
  const logs = await js('window.__artificers_gpu_logs || []');
  appendFileSync('pictures/console.txt', name+'\n'+logs.join('\n')+'\n');
}
async function click(id) {
  const b = await js('window.__artificers_ui.snapshot().nodes[arguments[0]]?.bounds',id);
  if (!b) throw Error('Missing '+id);
  await wd('/actions',{actions:[{type:'pointer',id:'hand',parameters:{pointerType:UDID?'touch':'mouse'},actions:[
    {type:'pointerMove',x:Math.round(b.x+b.w/2),y:Math.round(b.y+b.h/2),duration:100},
    {type:'pause',duration:300},{type:'pointerDown',button:0},{type:'pause',duration:250},{type:'pointerUp',button:0},
  ]}]});
}
try {
  const start = await wd('',{capabilities:{alwaysMatch:caps[BROWSER]}});
  session = '/'+start.sessionId;
  console.log(BROWSER,start.capabilities.browserVersion);
  if (!UDID) await wd('/window/rect',{width:1200,height:800,x:0,y:0});
  await wd('/url',{url:'http://127.0.0.1:18080/index.html?debug=gpu&bot_books=fixed'});
  console.log(await js('[innerWidth,innerHeight,devicePixelRatio,navigator.userAgent]'));
  const ready = await until('welcome',()=>js(`window.__artificers_ui?.view().synced &&
    !document.getElementById('artificers-loading') && window.__artificers_ui.snapshot().nodes['btn.welcome.guest'] && performance.now()`),90000);
  console.log('Welcome ms',ready);
  await shot('welcome');
  await click('btn.welcome.guest');
  const lab = await until('Lab',()=>js(`window.__artificers_ui.snapshot().nodes['station.hub.simulator']?.enabled &&
    !window.__artificers_ui.snapshot().open_modals.length && performance.now()`));
  console.log('Lab ms including Welcome screenshot and input',lab);
  await shot('lab');
  console.log(await js(`[...document.querySelectorAll('canvas')].map(c=>[c.width,c.height,!!c.getContext('webgl2')])`));
} catch (error) {
  console.error(error);
  process.exitCode = 1;
  if (session) await shot('failure').catch(console.error);
  else if (UDID) execFileSync('xcrun',['simctl','io',UDID,'screenshot','pictures/simulator.png']);
} finally {
  if (session) await wd('',undefined,'DELETE');
}
