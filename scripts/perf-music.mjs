// What does the soundtrack cost a player? Compares two browser builds.
//
//   nix develop -c node scripts/perf-music.mjs --check stall  --a OLD_DIST --b NEW_DIST --out stall.json
//   nix develop -c node scripts/perf-music.mjs --check memory --a OLD_DIST --b NEW_DIST --out memory.json
//     [--runs 2] [--turns 6] [--map "Sunken Orchard"] [--cores 4,5]
//
// stall:  a desktop bot duel. Reports the longest frame, the longest main-thread frame callback
//         and long tasks around the match start and each turn change, then opens the feedback
//         form and checks whether the match clock moves at all while it is open.
// memory: an emulated phone goes from the Lab to a lobby, a battle and Practice. Reports the
//         page process's own memory and the decoded music still alive, at the peak and settled.
//
// Builds take turns (a b b a), one browser at a time, muted but with audio running. Drawing is
// in software here, so frame times are far above a real computer's: compare the two builds,
// never the absolute numbers. Needs Linux and Xvfb.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { readFileSync, readdirSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { extname, join, resolve, sep } from 'node:path';
import { parseArgs } from 'node:util';
import { acceptWelcome } from './welcome-e2e.mjs';

const { values: opt } = parseArgs({ options: {
  check: { type: 'string' }, a: { type: 'string' }, b: { type: 'string' }, out: { type: 'string' },
  runs: { type: 'string', default: '2' }, turns: { type: 'string', default: '6' },
  map: { type: 'string', default: 'Sunken Orchard' }, cores: { type: 'string', default: '4,5' },
} });
if (!opt.a || !opt.b || !['stall', 'memory'].includes(opt.check)) {
  console.error('usage: perf-music.mjs --check stall|memory --a DIST --b DIST [--runs N] [--turns N] [--map NAME] [--out FILE]');
  process.exit(2);
}
const phone = opt.check === 'memory';
const [W, H] = phone ? [844, 390] : [1280, 720];
const MIB = 1024 * 1024;
const MIME = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.json': 'application/json',
  '.ttf': 'font/ttf', '.svg': 'image/svg+xml', '.opus': 'audio/ogg', '.m4a': 'audio/mp4', '.png': 'image/png' };
const sleep = ms => new Promise(done => setTimeout(done, ms));
const load = () => Number(readFileSync('/proc/loadavg', 'utf8').split(' ')[0]);
const cleanups = [];
const cleanup = () => { while (cleanups.length) try { cleanups.pop()(); } catch { /* already gone */ } };
process.on('exit', cleanup);
for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => process.exit(1));

// Runs in the page before the game: frame times, time spent inside frame callbacks, long tasks
// and every decoded buffer, held weakly so that the count falls when the game lets one go.
const PROBE = `(() => {
  const P = window.__music = { frames: [], tasks: [], decodes: [], buffers: [] };
  const raf = window.requestAnimationFrame.bind(window);
  let busy = 0, last = 0;
  window.requestAnimationFrame = cb => raf(t => { const s = performance.now(); try { cb(t); } finally { busy += performance.now() - s; } });
  const tick = t => { const now = performance.now(); if (last) P.frames.push([now, now - last, busy]); last = now; busy = 0; raf(tick); };
  raf(tick);
  try { new PerformanceObserver(l => { for (const e of l.getEntries()) P.tasks.push([e.startTime, e.duration]); }).observe({ type: 'longtask', buffered: true }); } catch {}
  const proto = (window.BaseAudioContext ?? window.AudioContext).prototype, decode = proto.decodeAudioData;
  proto.decodeAudioData = function (...a) {
    const start = performance.now();
    const p = decode.apply(this, a);
    p.then(b => { const bytes = b.length * b.numberOfChannels * 4;
      P.decodes.push({ start, ms: performance.now() - start, bytes }); P.buffers.push([new WeakRef(b), bytes]); }, () => {});
    return p;
  };
  P.alive = () => P.buffers.reduce((n, [ref, bytes]) => n + (ref.deref() ? bytes : 0), 0);
})()`;

const downloads = new Map(); // music files this server had to send, since the last build opened
async function serve(dist) {
  downloads.clear();
  const root = resolve(dist);
  const server = createServer(async (req, res) => {
    const path = join(root, decodeURIComponent(new URL(req.url, 'http://x').pathname));
    try {
      if (path !== root && !path.startsWith(root + sep)) throw Error('outside the build');
      const file = path.endsWith(sep) ? join(path, 'index.html') : path;
      const body = await readFile(file), track = /\.(m4a|opus)$/.test(file);
      if (track) downloads.set(file, (downloads.get(file) ?? 0) + 1);
      // The relay marks music the same way, so a track the game let go of comes from the browser.
      res.writeHead(200, { 'content-type': MIME[extname(file)] ?? 'application/octet-stream',
        ...(track && { 'cache-control': 'public, max-age=31536000, immutable' }) }).end(body);
    } catch { res.writeHead(404).end(); }
  });
  await new Promise(done => server.listen(0, '127.0.0.1', done));
  cleanups.push(() => server.close());
  // Lighting is fixed: the game turns it off by itself on slow loads.
  return `http://127.0.0.1:${server.address().port}/index.html?bot_books=fixed&light=1${phone ? '&layout=compact_touch' : ''}`;
}

async function display() {
  const x = spawn('Xvfb', ['-displayfd', '3', '-screen', '0', '1280x800x24', '-nolisten', 'tcp'], { stdio: ['ignore', 'ignore', 'ignore', 'pipe'] });
  cleanups.push(() => x.kill());
  return new Promise((done, fail) => {
    x.stdio[3].once('data', data => done(`:${String(data).trim()}`));
    x.once('error', fail);
    x.once('exit', () => fail(Error('Xvfb did not start')));
  });
}

async function open(dist) {
  while (load() >= 9) await sleep(5000);
  const url = await serve(dist), screen = await display();
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  const chrome = join(browsers, (await readdir(browsers)).find(d => d.startsWith('chromium-')), 'chrome-linux64', 'chrome');
  const profile = await mkdtemp(join(tmpdir(), 'perf-music-'));
  const proc = spawn('nice', ['taskset', '-c', opt.cores, chrome, '--mute-audio', '--autoplay-policy=no-user-gesture-required',
    '--remote-debugging-port=0', `--user-data-dir=${profile}`, `--window-size=${W},${H}`, '--no-first-run', '--no-default-browser-check',
    '--disable-background-networking', '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
    '--disable-backgrounding-occluded-windows', '--ozone-platform=x11', '--use-gl=angle', '--use-angle=gl', '--enable-webgl',
    '--ignore-gpu-blocklist', '--disable-software-rasterizer', '--disable-gpu-compositing', '--num-raster-threads=1',
    '--renderer-process-limit=1', 'about:blank'],
  { env: { ...process.env, DISPLAY: screen, LIBGL_ALWAYS_SOFTWARE: '1', LP_NUM_THREADS: '1' }, stdio: ['ignore', 'ignore', 'pipe'], detached: true });
  cleanups.push(() => process.kill(-proc.pid, 'SIGKILL'));
  const socket = await new Promise((done, fail) => {
    let text = '';
    proc.stderr.on('data', data => { text += data; const at = text.match(/DevTools listening on (ws:\/\/\S+)/); if (at) done(at[1]); });
    proc.once('exit', () => fail(Error('the browser closed')));
  });
  const ws = new WebSocket(socket);
  await new Promise((done, fail) => { ws.onopen = done; ws.onerror = fail; });
  let next = 1, session;
  const waiting = new Map();
  ws.onmessage = ({ data }) => { const m = JSON.parse(data); waiting.get(m.id)?.(m); waiting.delete(m.id); };
  const send = (method, params = {}, sessionId = session) => new Promise((done, fail) => {
    const id = next++, late = setTimeout(() => fail(Error(`${method} timed out`)), 60000);
    waiting.set(id, m => { clearTimeout(late); m.error ? fail(Error(`${method}: ${m.error.message}`)) : done(m.result); });
    ws.send(JSON.stringify({ id, method, params, sessionId }));
  });
  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  ({ sessionId: session } = await send('Target.attachToTarget', { targetId, flatten: true }));
  await send('Runtime.enable');
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: phone });
  if (phone) await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await send('Page.addScriptToEvaluateOnNewDocument', { source: PROBE });
  await send('Page.navigate', { url });
  const evaluate = async expression => {
    const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    return r.result.value;
  };
  const until = async (test, why, ms = 60000) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(100)) { const v = await test(); if (v) return v; }
    throw Error(why);
  };
  const ui = (method, value) => evaluate(`window.__artificers_ui.${method}(${value === undefined ? '' : JSON.stringify(value)})`);
  const audio = () => evaluate('JSON.parse(window.__artificers_audio.snapshot())');
  const game = () => evaluate('window.__artificers_game.state()');
  const synced = async (frames = 2) => { const from = (await ui('view')).frame; await until(async () => { const v = await ui('view'); return v.synced && v.frame >= from + frames; }, 'the page stopped drawing'); };
  const mouse = (type, p) => send('Input.dispatchMouseEvent', { type, ...p, button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
  const touch = (type, points) => send('Input.dispatchTouchEvent', { type, touchPoints: points.map(p => ({ ...p, id: 1 })) });
  const tap = async p => {
    if (phone) await Promise.all([touch('touchStart', [p]), touch('touchEnd', [])]);
    else { await mouse('mouseMoved', p); await synced(); await mouse('mousePressed', p); await synced(); await mouse('mouseReleased', p); }
    await synced();
  };
  const centre = b => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });
  const node = id => until(async () => { const n = (await ui('snapshot')).nodes[id]; return n?.bounds && n.enabled && n; }, `${id} is missing`);
  const hit = async id => tap(centre((await node(id)).bounds));
  const on = id => until(async () => (await ui('snapshot')).active_screen === id, `never reached ${id}`);
  const key = async code => { for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, code, key: code, windowsVirtualKeyCode: code === 'Escape' ? 27 : 119 }); };

  await until(() => evaluate('!!window.__artificers_ui && !document.getElementById("artificers-loading")').catch(() => false), 'the game never started', 180000);
  await acceptWelcome({ send, evaluate, mobile: phone });
  await until(async () => (await audio()).ctx === 'running' && (await audio()).musicTrack, 'the menu music never started');
  const close = async () => { ws.close(); cleanup(); await sleep(300); await rm(profile, { recursive: true, force: true }).catch(() => {}); };
  return { send, evaluate, until, ui, audio, game, synced, mouse, tap, hit, node, on, key, centre, close, group: proc.pid };
}

async function lobby(p) {
  await p.hit('station.hub.simulator');
  await p.hit('btn.title.quick_duel');
  await p.on('screen.lobby_room');
  await p.hit('select.lobby.map');
  const want = opt.map.toLowerCase();
  for (let page = 0; ; page++) {
    await p.synced(3);
    const found = (await p.ui('options', 'select.lobby.map')).find(o => o.label.toLowerCase().includes(want) && o.rect);
    if (found) { await p.tap(p.centre(found.rect)); break; }
    const next = (await p.ui('view')).arena_picker?.controls?.Next;
    if (!next || page > 8) throw Error(`no map called ${opt.map}`);
    await p.tap(p.centre(next));
  }
}

async function start(p) {
  await p.hit('btn.lobby.toggle_ready');
  await p.hit('btn.lobby.start_match');
  await p.on('screen.match_hud');
}

async function leaveMatch(p) {
  // The bot may have won already, and the results have no Pause.
  const over = async () => (await p.ui('snapshot')).open_modals.includes('modal.post_match');
  if (!await over()) try {
    await p.hit('btn.hud.pause');
    await p.hit('btn.pause.forfeit');
  } catch (e) { if (!await over()) throw e; }
  await p.until(async () => {
    const s = await p.ui('snapshot');
    for (const id of ['btn.forfeit.confirm', 'btn.post.main_menu']) if (s.nodes[id]?.enabled && s.nodes[id].bounds) await p.hit(id);
    return s.active_screen === 'screen.title' && !s.open_modals.length;
  }, 'never got back to the Lab', 90000);
}

const quantile = (list, q) => { const s = [...list].sort((x, y) => x - y); return s.length ? s[Math.min(s.length - 1, Math.floor(q * s.length))] : 0; };
const round = x => Math.round(x * 10) / 10;

// The longest frame, longest frame callback and long-task time between two page times.
function span(log, from, to) {
  const frames = log.frames.filter(f => f[0] >= from && f[0] <= to);
  const tasks = log.tasks.filter(t => t[0] + t[1] >= from && t[0] <= to);
  return {
    frames: frames.length, p50: round(quantile(frames.map(f => f[1]), 0.5)), longest: round(Math.max(0, ...frames.map(f => f[1]))),
    busyP50: round(quantile(frames.map(f => f[2]), 0.5)), busyLongest: round(Math.max(0, ...frames.map(f => f[2]))),
    longTasks: tasks.length, longTaskLongest: round(Math.max(0, ...tasks.map(t => t[1]))),
  };
}

async function stall(p) {
  // The perf report's event times count from its own start. Its whole-second clock ticks over at
  // half seconds, which gives that start to within a few milliseconds.
  const zero = await p.evaluate(`new Promise(done => { const s = window.__artificers_perf_report().uptime_s; const id = setInterval(() => {
    const n = window.__artificers_perf_report().uptime_s; if (n !== s) { clearInterval(id); done(performance.now() - (n * 1000 - 500)); } }, 5); })`);
  await lobby(p);
  await start(p);
  const events = new Map();
  const collect = async () => { for (const e of await p.evaluate('window.__artificers_perf_report().events')) events.set(`${e.t} ${e.kind} ${e.detail}`, { ...e, t: e.t + zero }); };
  const turns = () => [...events.values()].filter(e => e.kind === 'phase' && e.detail === 'TurnIntro').length;
  const layers = [];
  const began = Date.now();
  while (turns() < Number(opt.turns) && Date.now() - began < 240000) {
    await collect();
    const a = await p.evaluate('[performance.now(), JSON.parse(window.__artificers_audio.snapshot())]');
    const now = JSON.stringify([a[1].musicTrack, a[1].musicLayers, a[1].musicIntensity]);
    if (layers.at(-1)?.state !== now) layers.push({ t: a[0], state: now });
    const s = await p.ui('snapshot');
    if (s.open_modals.length) break; // the duel is over
    if (s.nodes['btn.hud.spell.0']?.enabled && s.nodes['hud.phase']?.value?.toLowerCase().includes('action')) {
      const at = { x: W * 0.6, y: H * 0.3 };
      await p.mouse('mouseMoved', at); await p.synced(); await p.mouse('mousePressed', at); await sleep(500); await p.mouse('mouseReleased', at);
    }
    await sleep(300);
  }
  await collect();
  // The form: does the match move, and do frames keep coming?
  const form = {};
  for (const state of ['closed', 'open']) {
    if (state === 'open') { await p.key('F8'); await p.until(() => p.evaluate("!!document.querySelector('[data-qa=\"overlay.feedback\"]')"), 'the feedback form did not open'); await sleep(500); }
    const [from, before] = [await p.evaluate('performance.now()'), (await p.game()).tick];
    await sleep(6000);
    const [to, after] = [await p.evaluate('performance.now()'), (await p.game()).tick];
    form[state] = { ticks: after - before, seconds: round((to - from) / 1000), from, to };
  }
  const log = await p.evaluate('({ frames: __music.frames, tasks: __music.tasks, decodes: __music.decodes })');
  for (const state of Object.values(form)) Object.assign(state, span(log, state.from, state.to));
  const all = [...events.values()].sort((x, y) => x.t - y.t);
  const match = all.findLast(e => e.kind === 'match' && !e.detail.startsWith('gen 0'));
  const changes = all.filter(e => e.kind === 'phase' && e.detail === 'TurnIntro' && e.t > match.t + 3000);
  return {
    start: span(log, match.t - 250, match.t + 4000),
    turns: changes.map(e => span(log, e.t - 250, e.t + 2000)),
    between: span(log, match.t + 4000, form.closed.from),
    form, layers, decodes: log.decodes.filter(d => d.start > match.t - 5000), load: load(),
  };
}

// Memory only this browser's page process holds, from the kernel's own count.
function pageMemory(group) {
  let most = 0;
  for (const pid of readdirSync('/proc').filter(d => /^\d+$/.test(d))) {
    try {
      const stat = readFileSync(`/proc/${pid}/stat`, 'utf8');
      if (Number(stat.slice(stat.lastIndexOf(')') + 2).split(' ')[2]) !== group) continue;
      if (!readFileSync(`/proc/${pid}/cmdline`, 'utf8').includes('--type=renderer')) continue;
      const text = readFileSync(`/proc/${pid}/smaps_rollup`, 'utf8');
      const kib = [...text.matchAll(/^Private_(?:Clean|Dirty): +(\d+)/gm)].reduce((n, m) => n + Number(m[1]), 0);
      most = Math.max(most, kib * 1024);
    } catch { /* the process ended */ }
  }
  return most;
}

async function memory(p) {
  const stages = [];
  const stage = async (name, act, secs) => {
    const seen = { name, page: 0, music: 0, cache: 0 };
    let watching = true;
    const watch = (async () => {
      while (watching) {
        const [alive, a] = await p.evaluate('[__music.alive(), JSON.parse(window.__artificers_audio.snapshot())]');
        seen.page = Math.max(seen.page, pageMemory(p.group)); seen.music = Math.max(seen.music, alive);
        seen.cache = Math.max(seen.cache, a.musicCacheBytes); seen.track = a.musicTrack; seen.cacheMax = a.musicCacheMax; seen.fallback = a.musicFallback;
        await sleep(250);
      }
    })();
    await act(); await sleep(secs * 1000);
    watching = false; await watch;
    await p.send('HeapProfiler.collectGarbage'); await sleep(1000);
    if (name === 'battle') seen.over = (await p.ui('snapshot')).open_modals.includes('modal.post_match');
    seen.settledPage = pageMemory(p.group); seen.settledMusic = await p.evaluate('__music.alive()');
    for (const k of ['page', 'music', 'cache', 'settledPage', 'settledMusic']) seen[k] = round(seen[k] / MIB);
    stages.push(seen);
    console.log(`    ${name.padEnd(9)} page peak ${seen.page} MiB, settled ${seen.settledPage}; music peak ${seen.music}, settled ${seen.settledMusic}; ${seen.track}${seen.over ? ' (the bot won early)' : ''}`);
  };
  await stage('Lab', async () => {}, 8);
  await stage('lobby', () => lobby(p), 15);
  await stage('battle', () => start(p), 30);
  await stage('Lab again', () => leaveMatch(p), 10);
  await stage('Practice', async () => { await p.hit('station.hub.simulator'); await p.hit('btn.title.sandbox'); await p.on('screen.match_hud'); }, 20);
  const decodes = await p.evaluate('__music.decodes'), sent = [...downloads.values()];
  console.log(`    ${decodes.length} decodes, ${sent.length} music files downloaded, ${sent.filter(n => n > 1).length} of them more than once`);
  return { stages, decodes, downloads: Object.fromEntries([...downloads].map(([f, n]) => [f.split(sep).at(-1), n])) };
}

const results = [];
const order = Array.from({ length: Number(opt.runs) }, (_, i) => (i % 2 ? ['b', 'a'] : ['a', 'b'])).flat();
console.log(`${opt.check}, ${W}x${H}, ${opt.map}, order ${order.join(' ')}`);
for (const build of order) {
  const p = await open(opt[build]);
  console.log(`  build ${build}, load ${load()}`);
  const result = await (opt.check === 'stall' ? stall : memory)(p);
  await p.close();
  results.push({ build, dist: opt[build], ...result });
  if (opt.out) await writeFile(opt.out, JSON.stringify({ ...opt, size: `${W}x${H}`, results }, null, 1));
}
const of = build => results.filter(r => r.build === build);
if (opt.check === 'stall') {
  for (const build of ['a', 'b']) {
    const runs = of(build), turns = runs.flatMap(r => r.turns), show = s => `longest frame ${s.longest} ms (usual ${s.p50}), longest callback ${s.busyLongest} ms (usual ${s.busyP50}), long tasks ${s.longTasks}`;
    console.log(`build ${build}`);
    for (const r of runs) console.log(`  match start    ${show(r.start)}`);
    console.log(`  ${turns.length} turn changes: longest frame median ${quantile(turns.map(t => t.longest), 0.5)} ms, worst ${Math.max(...turns.map(t => t.longest))} ms; longest callback median ${quantile(turns.map(t => t.busyLongest), 0.5)} ms, worst ${Math.max(...turns.map(t => t.busyLongest))} ms`);
    for (const r of runs) for (const state of ['closed', 'open']) console.log(`  form ${state.padEnd(6)}   match moved ${r.form[state].ticks} ticks in ${r.form[state].seconds} s; ${show(r.form[state])}`);
  }
} else {
  const peak = (build, k) => Math.max(...of(build).flatMap(r => r.stages.map(s => s[k])));
  for (const build of ['a', 'b']) console.log(`build ${build}: page peak ${peak(build, 'page')} MiB, decoded music peak ${peak(build, 'music')} MiB, settled music at most ${peak(build, 'settledMusic')} MiB`);
}
process.exit(0);
