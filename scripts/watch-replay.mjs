// Run inside the browser shell. Measure the web-profile sim with actual 2-tick
// bundles from the native watch_replay example. This excludes networking and
// rendering. Replay until the verified end even if the moving head wins.
import { spawn } from 'node:child_process';
import { readFile, readdir, mkdtemp } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { once } from 'node:events';
import { createServer } from 'node:http';

const [dir, ...names] = process.argv.slice(2);
const manifest = (await readFile(join(dir, 'all.txt'), 'utf8')).split('\n').filter(s => s.startsWith('trial ')).map(s => {
  const [, group, seed, map, width, ticks, sd, bytes] = s.split(' ');
  return {name: group + '-' + seed, map, width: +width, ticks: +ticks, sd, bytes: +bytes};
});
const files = await readdir(dir, {recursive: true});
const assets = new Map([['/sim', await readFile('target/wasm32-unknown-unknown/web/examples/watch_replay.wasm')]]);
const cases = names.map(n => manifest.find(m => m.name === n));
for (const c of cases) assets.set('/' + c.name, await readFile(join(dir, files.find(f => f.endsWith('/' + c.name + '.bin')))));
const server = createServer((req, res) => {
  if (req.url === '/') return res.writeHead(200, {'Content-Type':'text/html'}).end('<title>Trial replay</title>');
  if (!assets.has(req.url)) return res.writeHead(404).end();
  res.writeHead(200, {'Content-Type':'application/octet-stream'}).end(assets.get(req.url));
});
server.listen(0,'127.0.0.1');
await once(server,'listening');
const root = process.env.PLAYWRIGHT_BROWSERS_PATH;
const folder = (await readdir(root)).find(f => f.startsWith('chromium-'));
const home = await mkdtemp(join(tmpdir(), 'trial-replay-'));
const chrome = spawn(join(root, folder, 'chrome-linux64/chrome'), ['--headless','--mute-audio','--remote-debugging-port=0','--user-data-dir='+home,
  '--disable-background-networking','--disable-background-timer-throttling','--disable-renderer-backgrounding','--no-first-run','--disable-gpu',
  'about:blank'],{stdio:['ignore','ignore','pipe']});
let ws;
async function run(c) {
  const api = window.replay;
  const data = new Uint8Array(await (await fetch('/'+c.name)).arrayBuffer());
  const at = api.allocate_recording(data.length);
  new Uint8Array(api.memory.buffer,at,data.length).set(data);
  // Warm the decoder and sim before the measured pass.
  api.begin(); api.advance(Math.min(240,c.ticks));
  const start = performance.now();
  const total = api.begin();
  if (total !== c.ticks + c.ticks%2) throw Error('Length mismatch');
  const init = performance.now()-start;
  const results = [45,60,90,100,120,150,170,180,200,220,230,240,250,260,270,280,290,300].filter(s => s*60 <= c.ticks).map(s=>({history:s}));
  let cpu=0,tick=0,frames=0;
  const begin = await new Promise(requestAnimationFrame);
  let last=begin;
  while(tick<c.ticks) {
    const frame = await new Promise(requestAnimationFrame);
    const budget = Math.max(12,Math.min(120,Math.floor((frame-last)*.75)));
    last=frame;
    const t=performance.now(), first=tick;
    do {
      tick=api.advance(1);
      if (tick%60===0) {
        const elapsed=(performance.now()-begin)/1000;
        for (const r of results) {
          if (tick===r.history*60) Object.assign(r,{seconds:elapsed,cpu:(cpu+performance.now()-t)/1000});
        }
      }
    } while(tick<c.ticks && tick-first<128 && performance.now()-t<budget);
    const end=performance.now();
    cpu+=end-t;
    frames++;
    for(const r of results) if(!r.moving && tick >= (r.history + (end-begin)/1000)*60) r.moving=(end-begin)/1000;
  }
  const wall=(performance.now()-begin)/1000;
  if(!api.agrees()) throw Error('Final hash differs');
  return {init,frames,wall,hash:'ok',results};
}
try {
  const url=await new Promise((ok,no)=>{
    let text='';
    chrome.on('error',no);
    chrome.on('exit',code=>no(Error('Chromium exited '+code+' '+text.slice(0,300))));
    chrome.stderr.on('data',b=>{text+=b;const m=text.match(/listening on (ws:\S+)/);if(m)ok(m[1]);});
  });
  ws=new WebSocket(url);
  await once(ws,'open');
  const pending=new Map();
  let sid,id=0;
  ws.onmessage=e=>{
    const m=JSON.parse(e.data);
    if(m.id) {pending.get(m.id)(m);pending.delete(m.id);}
  };
  const send=(method,params={})=>new Promise((ok,no)=>{
    pending.set(++id,m=>m.error?no(Error(m.error.message)):ok(m.result));
    ws.send(JSON.stringify({id,method,params,sessionId:sid}));
  });
  const evaluate=async expression=>{
    const m=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});
    if(m.exceptionDetails)throw Error(m.exceptionDetails.exception?.description??'Page exception');
    return m.result.value;
  };
  const target=(await send('Target.getTargets')).targetInfos.find(t=>t.type==='page');
  sid=(await send('Target.attachToTarget',{targetId:target.targetId,flatten:true})).sessionId;
  await send('Runtime.enable');
  await send('Page.enable');
  await send('Page.navigate',{url:'http://127.0.0.1:'+server.address().port+'/'});
  for(let i=0;i<100;i++) {
    if(await evaluate("document.title==='Trial replay'").catch(()=>false)) break;
    await new Promise(ok=>setTimeout(ok,50));
  }
  console.log(await evaluate("(async()=>{const {instance}=await WebAssembly.instantiate(await (await fetch('/sim')).arrayBuffer(),{});window.replay=instance.exports;return navigator.userAgent})()"));
  for (const rate of [1,4,4]) {
    await send('Emulation.setCPUThrottlingRate',{rate});
    for (const c of cases) {
      const measured=await evaluate('('+run+')('+JSON.stringify(c)+')');
      console.log(JSON.stringify({...c,rate,...measured}));
    }
  }
} finally {
  ws?.close();
  chrome.kill();
  server.close();
}
