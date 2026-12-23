// Which of two browser builds needs more work to draw the same gas?
//
//   nix develop -c node scripts/perf-side-by-side.mjs --a DIST --b DIST [--mobile]
//     [--scene one|five] [--book CODE] [--swaps 12] [--secs 6] [--cores 4,5] [--shots DIR]
//     [--light on|off] [--out FILE.json]
//
// Both builds load the same practice scene, then one is paused while the other is
// measured, changing places every few seconds. Build A is first measured against
// itself: if that control is not near 0%, the comparison is not run.
//
// Lighting is fixed, on unless you pass `--light off`. Left alone, the game turns it off
// on slow page loads, and then two copies of one build differ by about 14%. The setting is
// read back from the game in both browsers and saved with the result.
//
// The main result is the user instructions per frame of the drawing (GPU) process.
// Mesa draws on the CPU here, so this counts shader work and barely depends on load.
// It is not the frame rate of a real phone. Needs Linux, `perf` and Xvfb.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { readFileSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { extname, join, resolve, sep } from 'node:path';
import { parseArgs } from 'node:util';
import { acceptWelcome } from './welcome-e2e.mjs';

// Gas in Acid, Oil, Slime, Hex Ooze, Flux, Gunpowder and Brimstone.
const GASES = 'arb2.02085370656c6c205141023c00410111023c00410110023c00410113023c00410115023c00410114023c0041010a023c0041010d04';
const { values: opt } = parseArgs({ options: {
  a: { type: 'string' }, b: { type: 'string' }, mobile: { type: 'boolean', default: false },
  scene: { type: 'string', default: 'five' }, book: { type: 'string', default: GASES },
  swaps: { type: 'string', default: '12' }, secs: { type: 'string', default: '6' },
  light: { type: 'string', default: 'on' }, out: { type: 'string' },
  cores: { type: 'string', default: '4,5' }, shots: { type: 'string' },
} });
if (!opt.a || !opt.b || !['one', 'five'].includes(opt.scene) || !['on', 'off'].includes(opt.light) || !(Number(opt.swaps) >= 2) || !(Number(opt.secs) >= 1)) {
  console.error('usage: perf-side-by-side.mjs --a DIST --b DIST [--mobile] [--scene one|five] [--light on|off] [--swaps N>=2] [--secs N>=1]');
  process.exit(2);
}
const [W, H] = opt.mobile ? [800, 360] : [1280, 720];
// Slot, then the aim from the middle of the arena as a share of its size.
const CASTS = [[0, 0.30, -0.02], [2, 0.30, -0.25], [3, 0.05, -0.40], [4, 0.30, 0.15], [1, 0.22, -0.12]];
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json', '.ttf': 'font/ttf', '.svg': 'image/svg+xml' };
const sleep = ms => new Promise(done => setTimeout(done, ms));
const load = () => Number(readFileSync('/proc/loadavg', 'utf8').split(' ')[0]);
const cleanups = [];
const cleanup = () => { while (cleanups.length) try { cleanups.pop()(); } catch { /* already gone */ } };
process.on('exit', cleanup);
for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => process.exit(1));

// Xvfb picks a free display, so two runs can never share one.
async function display() {
  const x = spawn('Xvfb', ['-displayfd', '3', '-screen', '0', '1280x800x24', '-nolisten', 'tcp'], { stdio: ['ignore', 'ignore', 'ignore', 'pipe'] });
  cleanups.push(() => x.kill());
  return new Promise((done, fail) => {
    x.stdio[3].once('data', data => done(`:${String(data).trim()}`));
    x.once('error', fail);
    x.once('exit', () => fail(Error('Xvfb did not start')));
  });
}

async function serve(dist) {
  const root = resolve(dist);
  const server = createServer(async (req, res) => {
    const path = join(root, decodeURIComponent(new URL(req.url, 'http://x').pathname));
    try {
      if (path !== root && !path.startsWith(root + sep)) throw Error('outside the build');
      const file = path.endsWith(sep) ? join(path, 'index.html') : path;
      res.writeHead(200, { 'content-type': MIME[extname(file)] ?? 'application/octet-stream' }).end(await readFile(file));
    } catch { res.writeHead(404).end(); }
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  cleanups.push(() => server.close());
  return `http://127.0.0.1:${server.address().port}/index.html?bot_books=fixed&light=${opt.light === 'on' ? 1 : 0}${opt.mobile ? '&layout=compact_touch' : ''}`;
}

// Opens a build, casts the scene and leaves the game clock stopped.
async function open(name, dist) {
  while (load() >= 9) await sleep(5000);
  const url = await serve(dist), screen = await display();
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  const chrome = join(browsers, (await readdir(browsers)).find(d => d.startsWith('chromium-')), 'chrome-linux64', 'chrome');
  const profile = await mkdtemp(join(tmpdir(), 'side-by-side-'));
  const proc = spawn('nice', ['taskset', '-c', opt.cores, chrome, '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
    `--window-size=${W},${H}`, '--no-first-run', '--no-default-browser-check', '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding', '--disable-backgrounding-occluded-windows', '--ozone-platform=x11', '--use-gl=angle', '--use-angle=gl',
    '--enable-webgl', '--ignore-gpu-blocklist', '--disable-software-rasterizer', '--disable-gpu-compositing', '--num-raster-threads=1',
    '--renderer-process-limit=2', 'about:blank'],
  { env: { ...process.env, DISPLAY: screen, LIBGL_ALWAYS_SOFTWARE: '1', LP_NUM_THREADS: '1' }, stdio: ['ignore', 'ignore', 'pipe'], detached: true });
  const signal = s => process.kill(-proc.pid, s);
  cleanups.push(() => signal('SIGKILL'));
  const socket = await new Promise((done, fail) => {
    let text = '';
    proc.stderr.on('data', data => { text += data; const at = text.match(/DevTools listening on (ws:\/\/\S+)/); if (at) done(at[1]); });
    proc.once('exit', () => fail(Error(`${name}: the browser closed`)));
  });
  const ws = new WebSocket(socket);
  await new Promise((done, fail) => { ws.onopen = done; ws.onerror = fail; });
  let next = 1, session;
  const waiting = new Map();
  ws.onmessage = ({ data }) => { const m = JSON.parse(data); waiting.get(m.id)?.(m); waiting.delete(m.id); };
  const send = (method, params = {}, sessionId = session) => new Promise((done, fail) => {
    const id = next++, late = setTimeout(() => fail(Error(`${name}: ${method} timed out`)), 60000);
    waiting.set(id, m => { clearTimeout(late); m.error ? fail(Error(`${method}: ${m.error.message}`)) : done(m.result); });
    ws.send(JSON.stringify({ id, method, params, sessionId }));
  });
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  ({ sessionId: session } = await send('Target.attachToTarget', { targetId, flatten: true }));
  await send('Runtime.enable');
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: opt.mobile });
  if (opt.mobile) await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await send('Page.navigate', { url });
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const until = async (test, why, ms = 60000) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(20)) { const v = await test(); if (v) return v; }
    throw Error(`${name}: ${why}`);
  };
  const ui = (method, value) => evaluate(`window.__artificers_ui.${method}(${value === undefined ? '' : JSON.stringify(value)})`);
  const game = () => evaluate('window.__artificers_game.state()');
  const synced = async (frames = 2) => { const from = (await ui('view')).frame; await until(async () => { const v = await ui('view'); return v.synced && v.frame >= from + frames; }, 'the page stopped drawing'); };
  const mouse = (type, p) => send('Input.dispatchMouseEvent', { type, ...p, button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
  const touch = (type, points) => send('Input.dispatchTouchEvent', { type, touchPoints: points.map(p => ({ ...p, id: 1 })) });
  const node = id => until(async () => { const n = (await ui('snapshot')).nodes[id]; return n?.bounds && n.enabled && n; }, `${id} is missing`);
  const hit = async id => {
    const { x, y, w, h } = (await node(id)).bounds, p = { x: x + w / 2, y: y + h / 2 };
    // Both at once: a finger held while frames settle would be a long press.
    if (opt.mobile) await Promise.all([touch('touchStart', [p]), touch('touchEnd', [])]);
    else { await mouse('mouseMoved', p); await synced(); await mouse('mousePressed', p); await synced(); await mouse('mouseReleased', p); }
    await synced();
  };
  const on = id => until(async () => (await ui('snapshot')).active_screen === id, `never reached ${id}`);
  const advance = ms => ui('cmd', { advance: ms });
  const tickTo = async tick => { for (let now; (now = (await game()).tick) < tick;) { await advance(16 * Math.min(6, tick - now)); await synced(1); } };

  await until(() => evaluate('!!window.__artificers_ui && !document.getElementById("artificers-loading")').catch(() => false), 'the game never started', 180000);
  await acceptWelcome({ send, evaluate, mobile: opt.mobile });
  if (opt.mobile) await ui('cmd', { safe_area: { top: 0, right: 44, bottom: 16, left: 44 } });
  await hit('station.hub.simulator'); await hit('btn.title.sandbox'); await on('screen.match_hud');
  await hit('btn.sandbox.craft'); await on('screen.spellcraft');
  await hit('tab.craft.custom.0'); await hit('btn.craft.import'); await hit('input.import.code');
  await send('Input.insertText', { text: opt.book }); await synced();
  if ((await node('input.import.code')).value !== opt.book) {
    for (const key of opt.book) for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key, ...(type === 'keyDown' && { text: key }) });
    await synced();
  }
  await hit('btn.import.confirm'); await hit('btn.craft.save_back'); await on('screen.match_hud');

  // From here only this script moves the game clock. Start on a fresh tick, so
  // that both builds reach the same state.
  await ui('cmd', { manual_clock: true }); await synced(45);
  await hit('btn.sandbox.reset'); await synced(5);
  for (const { tick } = await game(); (await game()).tick === tick;) await advance(1);
  await tickTo(40);
  const arena = (await node('canvas.hud.world')).bounds;
  for (const [slot, ax, ay] of opt.scene === 'one' ? CASTS.slice(0, 1) : CASTS) {
    await hit(`btn.hud.spell.${slot}`);
    const before = (await game()).cast_seq;
    // The camera eases in real time. Let it settle, or the same screen point aims elsewhere.
    await synced(45);
    if (opt.mobile) {
      const from = { x: 380, y: 110 };
      await touch('touchStart', [from]); await synced(); await advance(32);
      await touch('touchMove', [{ x: from.x - 80, y: from.y - ay * 80 }]); await synced(); await advance(300); await touch('touchEnd', []);
    } else {
      const p = { x: arena.x + arena.w * (0.5 + ax), y: arena.y + arena.h * (0.5 + ay) };
      await mouse('mouseMoved', p); await synced(); await mouse('mousePressed', p); await synced();
      for (let i = 0; i < 80 && !(Number((await ui('snapshot')).nodes['hud.aim.power']?.value) >= 90); i++) { await advance(16); await synced(1); }
      await mouse('mouseReleased', p);
    }
    await synced();
    await until(async () => { if ((await game()).cast_seq > before) return true; await advance(16); await synced(1); }, `slot ${slot} never cast`);
    await tickTo((await game()).tick + 22);
  }
  await tickTo((await game()).tick + 8); await synced(5);
  const shot = async when => {
    if (!opt.shots) return;
    await mkdir(opt.shots, { recursive: true });
    await writeFile(join(opt.shots, `${name}-${when}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
  };
  await shot('start');
  // What the game is really using, not what the address asked for.
  const light = async () => {
    const perf = await until(() => evaluate('window.__artificers_perf'), 'the game never reported its lighting');
    if (perf.light !== (opt.light === 'on')) throw Error(`${name}: lighting is ${perf.light ? 'on' : 'off'}, not ${opt.light}`);
    return { on: perf.light, source: perf.quality_source };
  };
  const { tick, state_hash: hash } = await game();
  const close = async () => { signal('SIGKILL'); ws.close(); await sleep(300); await rm(profile, { recursive: true, force: true }).catch(() => {}); };
  return { name, pid: proc.pid, tick, hash, light: [await light()], checkLight: light, signal, shot, close, frame: async () => ({ frame: (await ui('view')).frame, at: Date.now() }) };
}

// The drawing process of a browser, then its others.
function processes(group) {
  const gpu = [], rest = [];
  for (const pid of readdirSync('/proc').filter(d => /^\d+$/.test(d))) {
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, 'utf8');
      if (Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[2]) !== group) continue;
      (readFileSync(`/proc/${pid}/cmdline`, 'utf8').includes('--type=gpu-process') ? gpu : rest).push(pid);
    } catch { /* the process ended */ }
  }
  if (gpu.length !== 1) throw Error(`expected one drawing process, found ${gpu.length}`);
  return [gpu, rest];
}

const instructions = pids => new Promise((done, fail) => {
  const perf = spawn('perf', ['stat', '-x,', '-e', 'instructions:u', '-p', pids.join(','), '--', 'sleep', opt.secs], { stdio: ['ignore', 'ignore', 'pipe'] });
  let text = '';
  perf.stderr.on('data', data => { text += data; });
  perf.once('error', fail);
  perf.once('close', () => { const n = text.split('\n').filter(l => /^\d+,.*instructions/.test(l)).reduce((sum, l) => sum + Number(l.split(',')[0]), 0); n ? done(n) : fail(Error(`perf counted nothing: ${text}`)); });
});

async function read(build) {
  build.signal('SIGCONT'); await sleep(800);
  const from = await build.frame();
  const [draw, rest] = await Promise.all(processes(build.pid).map(instructions));
  const to = await build.frame();
  build.signal('SIGSTOP');
  const ms = (to.at - from.at) / (to.frame - from.frame), frames = Number(opt.secs) * 1000 / ms;
  return { draw: draw / frames, all: (draw + rest) / frames, ms };
}

const results = [];
async function compare(title, a, b) {
  const builds = [];
  for (const [side, dist] of [['a', a], ['b', b]]) {
    const build = await open(`${title}-${side}`, dist);
    build.signal('SIGSTOP');
    builds.push(build);
  }
  if (builds[0].hash !== builds[1].hash) throw Error(`the builds hold different gas: ${builds.map(x => `${x.hash} at tick ${x.tick}`).join(', ')}`);
  const change = { draw: [], all: [], ms: [] }, loads = [], readings = [];
  for (let i = 0; i < Number(opt.swaps); i++) {
    const got = [];
    for (const side of i % 2 ? [1, 0] : [0, 1]) { got[side] = await read(builds[side]); loads.push(load()); readings.push({ swap: i, side: 'ab'[side], ...got[side], load: load() }); }
    for (const k of Object.keys(change)) change[k].push(100 * (got[1][k] / got[0][k] - 1));
  }
  for (const build of builds) { build.signal('SIGCONT'); await sleep(1000); build.light.push(await build.checkLight()); await build.shot('end'); await build.close(); }
  cleanup();
  const mean = x => x.reduce((s, v) => s + v, 0) / x.length;
  const error = x => Math.sqrt(x.reduce((s, v) => s + (v - mean(x)) ** 2, 0) / (x.length - 1) / x.length);
  const middle = x => { const s = [...x].sort((p, q) => p - q), n = s.length >> 1; return s.length % 2 ? s[n] : (s[n - 1] + s[n]) / 2; };
  const show = x => `${x > 0 ? '+' : ''}${x.toFixed(2)}%`;
  console.log(`${title}: same gas ${builds[0].hash}, load ${Math.min(...loads)} to ${Math.max(...loads)}`);
  console.log(`  drawing instructions per frame  ${show(mean(change.draw))} ± ${error(change.draw).toFixed(2)}  (main result)`);
  console.log(`  browser instructions per frame  ${show(mean(change.all))} ± ${error(change.all).toFixed(2)}`);
  console.log(`  time per frame, median          ${show(middle(change.ms))}`);
  const draws = [0, 1].map(side => middle(readings.filter(x => x.side === 'ab'[side]).map(x => x.draw)) / 1e6);
  console.log(`  millions per frame, a then b    ${draws.map(x => x.toFixed(1)).join(', ')}; lighting ${builds.map(x => x.light.map(l => (l.on ? 'on' : 'off')).join('-')).join(', ')} (start-end)`);
  results.push({ title, a, b, hash: builds[0].hash, light: builds.map(x => x.light), change_percent: mean(change.draw), error: error(change.draw), readings });
  if (opt.out) await writeFile(opt.out, JSON.stringify({ size: `${W}x${H}`, ...opt, results }, null, 1));
  return mean(change.draw);
}

console.log(`${opt.mobile ? 'phone' : 'desktop'} ${W}x${H}, ${opt.scene} cloud${opt.scene === 'one' ? '' : 's'}, lighting ${opt.light}, ${opt.swaps} swaps of ${opt.secs} s`);
const control = await compare('control', opt.a, opt.a);
if (Math.abs(control) > 1) { console.log('FAIL the control is more than 1% from zero, so the comparison was not run'); process.exit(1); }
await compare('comparison', opt.a, opt.b);
process.exit(0);
