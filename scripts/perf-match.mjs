#!/usr/bin/env node
// What a whole everyday match costs the page: script time, uploads and memory, over one match or several in a row.
//
//   node scripts/perf-match.mjs --dist dist --out DIR [--style live|turns] [--seats 6] [--matches 1]
//        [--size 800x360] [--slow 4] [--profile 1] [--max 420]
//
// The page hosts a local room with the ready-made books: one player, who walks and casts by touch or mouse in Live Trial and
// by plan in turns, and bots. A height under 500 is a phone. `--slow 4` runs the processor at a quarter of its speed.
// Writes match-N.json (memory, frames and uploads by shape) and match-1.cpuprofile, which Chromium's
// developer tools open. A build with
// function names (CARGO_PROFILE_WEB_STRIP=false, wasm-opt -g) makes the profile readable. Run inside `nix develop` with a DISPLAY.
import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import {mkdir, mkdtemp, readFile, readdir, rm, writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {extname, join} from 'node:path';

const args = Object.fromEntries(process.argv.slice(2).join(' ').split('--').filter(Boolean).map((a) => a.trim().split(/ (.*)/)));
const {dist = 'dist', out = 'tests/out/perf-match', style = 'live', size = '1280x720'} = args;
const [W, H] = size.split('x').map(Number), phone = H < 500, seats = +(args.seats ?? (style === 'live' ? 6 : 4));
const matches = +(args.matches ?? 1), slow = +(args.slow ?? 1), profile = args.profile !== '0', max = +(args.max ?? 420) * 1000;
const shots = args.shots ? args.shots.split(',').map(Number).filter((n) => n > 0).sort((a, b) => a - b) : [];
const map = args.map ?? (seats > 4 ? 'Sunken Orchard' : 'Gallows Bridges');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
await mkdir(out, {recursive: true});

// Runs in the page before the game.
function watch() {
  const R = (window.__rec = {frames: [], up: {}, grew: [], calls: {}, mem: null});
  const hook = (r) => { const m = (r?.instance ?? r)?.exports?.memory; if (m instanceof WebAssembly.Memory) R.mem = m; return r; };
  for (const k of ['instantiate', 'instantiateStreaming']) { const f = WebAssembly[k]; WebAssembly[k] = async (...a) => hook(await f.apply(WebAssembly, a)); }
  const pages = () => (R.mem ? R.mem.buffer.byteLength >>> 16 : 0);
  let bytes = 0, draws = 0;
  // wgpu sends everything at one place, so an upload is known by its shape: a picture's size and format, a buffer's kind and size.
  const note = (kind, n, shape) => {
    bytes += n; const c = (R.calls[kind] ??= [0, 0]); c[0]++; c[1] += n;
    const u = ((R.up[kind] ??= {})[shape] ??= [0, 0]); u[0]++; u[1] += n;
  };
  const G = WebGL2RenderingContext.prototype;
  const wrap = (k, f) => { const g = G[k]; G[k] = function (...a) { f(a); return g.apply(this, a); }; };
  const size = (d, n) => n ? n * (d?.BYTES_PER_ELEMENT ?? 1) : d?.byteLength ?? 0;
  // Few shapes, many calls: the names are made once.
  const names = new Map(), name = (key, f) => names.get(key) ?? (names.set(key, f()), names.get(key));
  const buffer = (a, n) => { if (!n) return; const k = n < 1024 ? 0 : 32 - Math.clz32(n >>> 10); note('buffer', n, name(a[0] * 64 + k, () => `target ${a[0]}, ${k ? `${2 ** (k - 1)} KB and more` : 'under 1 KB'}`)); };
  // Bytes a pixel: one for R8 (0x1903) and R8UI (0x8d94), two for RG8 and RG8UI, eight and sixteen for the float pictures.
  const pixel = (format, type) => (format === 0x1903 || format === 0x8d94 ? 1 : format === 0x8227 || format === 0x8228 ? 2 : 4) * (type === 0x140b ? 2 : type === 0x1406 ? 4 : 1);
  const picture = (w, h, f, t) => note('texture', w * h * pixel(f, t), name(-(w * 65536 + f) - 1, () => `${w} wide, format ${f.toString(16)}`));
  wrap('bufferData', (a) => typeof a[1] !== 'number' && buffer(a, size(a[1], a[4])));
  wrap('bufferSubData', (a) => buffer(a, size(a[2], a[4])));
  wrap('texSubImage2D', (a) => a.length > 7 ? picture(a[4], a[5], a[6], a[7]) : note('texture', 0, 'from an element'));
  wrap('texImage2D', (a) => a[8] && picture(a[3], a[4], a[6], a[7]));
  for (const k of ['drawElements', 'drawArrays', 'drawElementsInstanced', 'drawArraysInstanced']) wrap(k, () => draws++);
  for (const k of ['createTexture', 'createBuffer', 'createFramebuffer', 'deleteTexture', 'deleteBuffer', 'deleteFramebuffer']) wrap(k, () => { (R.calls[k] ??= [0, 0])[0]++; });
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (cb) => raf((t) => {
    if (R.match && R.stopAt && R.frames.length >= R.stopAt) {
      R.resumeCb = cb;
      return;
    }
    const s = performance.now(), b = bytes, d = draws, p = pages();
    try { return cb(t); } finally {
      const e = performance.now(), q = pages();
      if (bytes !== b || draws !== d) {
        R.frames.push([Math.round(s), +(e-s).toFixed(1), bytes-b,draws-d]);
        if (R.match && (R.frames.length%60===0 || R.frames.length===30)){
           const state=window.__artificers_game.state();
           R.at.push([R.frames.length,state.tick,state.state_hash,state.cast_seq,window.__artificers_perf?.light]);
        }
      }
      if (q !== p) R.grew.push([Math.round(s), Math.round(e), p, q]);
    }
  });
}

const mime = {'.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.webp': 'image/webp', '.png': 'image/png', '.json': 'application/json', '.m4a': 'audio/mp4', '.opus': 'audio/ogg', '.ttf': 'font/ttf'};
const server = createServer(async (q, s) => {
  const p = new URL(q.url, 'http://x').pathname, f = p === '/' ? '/index.html' : p;
  try { const b = await readFile(join(dist, f)); s.writeHead(200, {'content-type': mime[extname(f)] ?? 'application/octet-stream'}).end(b); } catch { s.writeHead(404).end(); }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH, dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
const home = await mkdtemp(join(process.env.PERF_TMP ?? tmpdir(), 'perf-match-'));
const chrome = spawn(join(browsers, dir, 'chrome-linux64/chrome'), ['--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${home}`, `--window-size=${W},${H}`, '--no-first-run',
  '--no-default-browser-check', '--disable-background-timer-throttling', '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--ozone-platform=x11', '--use-gl=angle',
  '--use-angle=gl', '--enable-webgl', '--ignore-gpu-blocklist', '--disable-gpu-compositing', '--autoplay-policy=no-user-gesture-required', 'about:blank'], {stdio: ['ignore', 'ignore', 'pipe'], detached: true});
const end = async (code) => { try { process.kill(-chrome.pid, 'SIGKILL'); } catch {} await sleep(400); await rm(home, {recursive: true, force: true}).catch(() => {}); process.exit(code); };
for (const s of ['SIGINT', 'SIGTERM']) process.on(s, () => end(130));
const ws = new WebSocket(await new Promise((r) => { let l = ''; chrome.stderr.on('data', (d) => { l += d; const m = l.match(/listening on (ws:\S+)/); if (m) r(m[1]); }); }));
await new Promise((r) => ws.addEventListener('open', r));
let id = 0, sid; const wait = new Map();
ws.addEventListener('message', (e) => { const m = JSON.parse(e.data); if (m.id) { wait.get(m.id)?.(m); wait.delete(m.id); } else if (m.method === 'Runtime.exceptionThrown') console.log('threw', m.params.exceptionDetails.exception?.description?.slice(0, 300)); });
const send = (method, params = {}, s = sid) => new Promise((ok, no) => { wait.set(++id, (m) => m.error ? no(Error(`${method}: ${m.error.message}`)) : ok(m.result)); ws.send(JSON.stringify({id, method, params, ...(s ? {sessionId: s} : {})})); });
const ev = async (expression) => { const r = await send('Runtime.evaluate', {expression, returnByValue: true, awaitPromise: true}); if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? 'page'); return r.result.value; };
let pageTarget;
for (let tries = 0; tries < 25 && !pageTarget; tries++) {
  const {targetInfos} = await send('Target.getTargets', {}, '');
  pageTarget = targetInfos.find((t) => t.type === 'page');
  if (!pageTarget) await sleep(200);
}
if (!pageTarget) throw Error('no page target from chrome');
sid = (await send('Target.attachToTarget', {targetId: pageTarget.targetId, flatten: true}, '')).sessionId;
for (const d of ['Page', 'Runtime', 'Performance', 'HeapProfiler', 'Profiler']) await send(`${d}.enable`);
await send('Emulation.setDeviceMetricsOverride', {width: W, height: H, deviceScaleFactor: 1, mobile: phone});
if (phone) await send('Emulation.setTouchEmulationEnabled', {enabled: true, maxTouchPoints: 5});
await send('Page.addScriptToEvaluateOnNewDocument', {source: `(${watch})()`});

await send('Page.navigate', {url: `http://127.0.0.1:${server.address().port}/?bot_books=fixed&seed=7&light=1${phone ? '&layout=compact_touch' : ''}`});

const ui = (a) => ev(`window.__artificers_ui.act(${JSON.stringify(a)})`), game = () => ev('window.__artificers_game.state()');
const until = async (x, what, ms = 60_000) => { for (const t = Date.now(); !(await ev(x).catch(() => false)); await sleep(200)) if (Date.now() - t > ms) throw Error(`timed out: ${what}`); };
const node = (i) => `window.__artificers_ui.snapshot().nodes['${i}']`;
const click = async (i) => { await until(`${node(i)}?.enabled`, i); await ui({Click: i}); await sleep(700); };
const select = async (i, option) => { await until(`${node(i)}?.enabled`, i); await ui({Select: {id: i, option}}); await sleep(700); };
const picture = async (name) => writeFile(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', {format: 'png'})).data, 'base64'));
/** Memory once everything that can be freed is. */
const memory = async () => {
  await send('HeapProfiler.collectGarbage');
  const {metrics} = await send('Performance.getMetrics'), m = Object.fromEntries(metrics.map((x) => [x.name, x.value]));
  const r = await ev(`(() => { const R = window.__rec, n = (k) => R.calls[k]?.[0] ?? 0;
    return {wasm: R.mem.buffer.byteLength / 1048576, textures: n('createTexture') - n('deleteTexture'), buffers: n('createBuffer') - n('deleteBuffer'), targets: n('createFramebuffer') - n('deleteFramebuffer')}; })()`);
  return {...r, js: +(m.JSHeapUsedSize / 1048576).toFixed(1), dom: m.Nodes, listeners: m.JSEventListeners};
};
// The same aims every time.
let dice = 7; const roll = () => (dice = (dice * 48271) % 2147483647) / 2147483647;

async function playLive(turn) {
  const s = await ev(`(() => { const n = window.__artificers_ui.snapshot().nodes; return [0,1,2,3,4,5,6].filter((i) => n['btn.hud.spell.' + i]?.enabled); })()`);
  if (!s.length) return;
  await ui({Click: `btn.hud.spell.${s[turn % s.length]}`});
  const x = Math.round(W * (0.25 + 0.4 * roll())), y = Math.round(H * (0.25 + 0.3 * roll()));
  if (phone) { await send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x, y}]}); await sleep(120); await send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []}); return; }
  for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) { await send('Input.dispatchMouseEvent', {type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1}); await sleep(60); }
  const key = turn % 2 ? {code: 'KeyA', key: 'a', windowsVirtualKeyCode: 65} : {code: 'KeyD', key: 'd', windowsVirtualKeyCode: 68};
  await send('Input.dispatchKeyEvent', {type: 'keyDown', ...key}); await sleep(500); await send('Input.dispatchKeyEvent', {type: 'keyUp', ...key});
}
let played = -1;
async function playTurn(st) {
  if (st.driver !== 'human' || st.phase !== 'Action' || st.turn === played) return;
  played = st.turn;
  for (let k = 0; k < 7; k++) {
    const slot = (st.turn + k) % 7, r = await ev(`window.__artificers_game.act({steps: [{cast: {slot: ${slot}, aim_deg: ${Math.round(30 + 120 * roll())}, power: 0.7, retreat: 'stay'}}]})`);
    if (!r?.error) return;
  }
}

try {
  await until('!!window.__artificers_ui && !document.getElementById("artificers-loading")', 'the game', 120_000); await sleep(2000);
  await click('btn.welcome.guest'); const lab = await memory();
  await click('station.hub.simulator'); await click('btn.title.quick_duel');
  await select('select.lobby.map', map); await select('select.lobby.play_style', 'Live Trial');
  for (let n; (n = (await game()).lobby) < seats;) { await click('btn.lobby.add_bot'); if ((await game()).lobby === n) throw Error(`no room for player ${n + 1}`); }
  if (style === 'turns') await select('select.lobby.play_style', 'Turn-Based');
  await send('Emulation.setCPUThrottlingRate', {rate: slow});
  const rows = [];
  for (let k = 1; k <= matches; k++) {
    if (k === 1) {
      if (!await ev(`${node('btn.lobby.start_match')}?.enabled`)) await click('btn.lobby.toggle_ready');
      await until(`${node('btn.lobby.start_match')}?.enabled`, 'start');
    } else await until(`${node('btn.post.rematch')}?.enabled`, 'the rematch button');
    const targets = shots.length ? shots : [300];
    await ev(`Object.assign(window.__rec, {frames: [], up: {}, grew: [], match:true, at:[], stopAt: ${targets[0]}, resumeCb: null}); for (const k of ["buffer", "texture"]) window.__rec.calls[k] = [0, 0]`);
    const before = await memory(), with_profile = profile && k === 1;
    if (with_profile) { await send('Profiler.setSamplingInterval', {interval: 1000}); await send('Profiler.start'); }
    const start = await ev('performance.now()'), track = []; await ui({Click: k === 1 ? 'btn.lobby.start_match' : 'btn.post.rematch'}); played = -1;
    await until('(() => { const s = window.__artificers_game.state(); return s.running && !s.outcome; })()', 'the match');
    let st, ti = 0;
    for (const t = Date.now(); Date.now() - t < max;) {
      await sleep(250);
      const count = await ev('window.__rec.frames.length');
      if (count >= targets[ti]) {
        await until('window.__rec.resumeCb !== null', `pause at ${targets[ti]}`, 10_000);
        await picture(`frame-${targets[ti]}`);
        ti++;
        if (ti >= targets.length) break;
        await ev(`(() => { const cb = window.__rec.resumeCb; window.__rec.resumeCb = null; window.__rec.stopAt = ${targets[ti]}; if (cb) window.requestAnimationFrame(cb); })()`);
      }
    }
    st=await game();
    console.log('markers',JSON.stringify(await ev('window.__rec.at')));
    const stop = await ev('performance.now()');
    if (with_profile) await writeFile(join(out, 'match-1.cpuprofile'), JSON.stringify({offset: (await send('Performance.getMetrics')).metrics.find((m) => m.name === 'Timestamp').value * 1000 - await ev('performance.now()'), ...(await send('Profiler.stop')).profile}));
    const after = await memory(), rec = await ev('(({frames, up, grew, calls,at}) => ({frames, up, grew, calls,at}))(window.__rec)');
    const f = rec.frames.map((x) => x[1]).sort((a, b) => a - b), q = (p) => f[Math.floor(p * (f.length - 1))], sum = f.reduce((a, b) => a + b, 0), secs = (stop - start) / 1000;
    const row = {k, outcome: st.outcome, tick: st.tick, cast: st.cast_seq, secs: Math.round(secs), frames: f.length, busy: +(sum / secs / 1000).toFixed(2), mean: +(sum / f.length).toFixed(1), p50: q(.5), p95: q(.95), p99: q(.99), worst: q(1),
      buffer_kb_frame: Math.round(rec.calls.buffer[1] / f.length / 1024), texture_kb_frame: Math.round(rec.calls.texture[1] / f.length / 1024), before, after};
    rows.push(row); console.log(JSON.stringify(row)); await writeFile(join(out, `match-${k}.json`), JSON.stringify({args, lab, start, stop, track, ...row, ...rec}));
  }
  await writeFile(join(out, 'summary.json'), JSON.stringify({args, lab, rows}, null, 1)); console.log('lab', JSON.stringify(lab)); await end(0);
} catch (e) { console.log(e.stack); await picture('fail').catch(() => {}); console.log(await ev('JSON.stringify(window.__artificers_ui.snapshot().active_screen)').catch(() => '')); await end(1); }
