#!/usr/bin/env node
// What a new player waits for: from opening the page to standing in the Lab, and from Start to the first turn.
//
//   nix develop -c node scripts/perf-wait.mjs --dist dist --runs 5 --device phone|desktop [--out DIR]
//        [--link party|room|spell --relay target/debug/relay] [--again 1] [--kbps 8100 --rtt 165] [--slow 4] [--profile 1] [--shots 1]
//
// Every run is a first visit with nothing cached; `--again 1` opens the page once more in the same browser, as a returning
// player with everything cached, and measures that. The phone is 800x360 with a quarter of the processor's speed on an
// 8.1 Mbit/s line, the desktop 1280x720 on 50 Mbit/s. Files are served as the relay does it, compressed where a `.br` file
// lies beside them (`brotli -q 11 -k`). With `--link` a real relay serves them, another page opens a party or a room, and
// the player comes by its link. Prints the medians and writes wait.json (and .cpuprofile files with `--profile 1`; a build
// with function names makes them readable). Needs a DISPLAY for Chromium. Drawing runs in software here: a real phone's
// times differ, so compare builds, taken in turn on a quiet computer.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { existsSync } from 'node:fs';
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';

const args = Object.fromEntries(process.argv.slice(2).join(' ').split('--').filter(Boolean).map((a) => a.trim().split(/ (.*)/)));
const phone = (args.device ?? 'phone') === 'phone', dist = resolve(args.dist ?? 'dist'), out = args.out ?? 'tests/out/perf-wait';
const [W, H] = phone ? [800, 360] : [1280, 720], slow = +(args.slow ?? (phone ? 4 : 1));
const kbps = +(args.kbps ?? (phone ? 8100 : 50000)), rtt = +(args.rtt ?? (phone ? 165 : 20));
const SPELL = '#spell=1.lobbed_bomb.on_impact.earth_pillar-Crystal';
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
await mkdir(out, { recursive: true });

// --- The server: files alone, or a relay for links.
const types = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.webp': 'image/webp', '.png': 'image/png',
  '.json': 'application/json', '.m4a': 'audio/mp4', '.opus': 'audio/ogg', '.ttf': 'font/ttf', '.svg': 'image/svg+xml' };
let page, relay;
if (args.link === 'party' || args.link === 'room') {
  const port = 18000 + process.pid % 1000;
  relay = spawn(resolve(args.relay ?? 'target/debug/relay'), [], { stdio: 'ignore', env: { ...process.env, RELAY_STATIC_DIR: dist,
    RELAY_ADDR: `127.0.0.1:${port}`, RELAY_INTERNAL_ADDR: `127.0.0.1:${port + 1000}`, RELAY_MACHINE_ID: 'm-a' } });
  page = `http://127.0.0.1:${port}/`;
  for (let n = 0; !(await fetch(`${page}healthz`).catch(() => null))?.ok; n++) { if (n > 50) throw Error('the relay did not start'); await sleep(100); }
} else {
  const server = createServer(async (q, s) => {
    const p = new URL(q.url, 'http://x').pathname, f = join(dist, p === '/' ? 'index.html' : p), br = existsSync(`${f}.br`);
    try {
      const body = await readFile(br ? `${f}.br` : f);
      s.writeHead(200, { 'content-type': types[extname(f)] ?? 'application/octet-stream', 'content-length': body.length, ...(br ? { 'content-encoding': 'br' } : {}),
        'cache-control': p === '/' ? 'no-cache' : /-[0-9a-f]{8,}|\.opus$|\.m4a$/.test(p) ? 'public, max-age=31536000, immutable' : 'public, max-age=300' }).end(body);
    } catch { s.writeHead(404).end(); }
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  page = `http://127.0.0.1:${server.address().port}/`;
}

// Runs in the page before anything else.
function watch() {
  const w = window.__wait = { marks: {}, frames: [], phases: [], sound: [] };
  const mark = (k) => { w.marks[k] ??= Math.round(performance.now()); };
  let seen = false;
  addEventListener('pointerdown', () => mark('press'), true); // sound may start only after one
  new MutationObserver(() => {
    const e = document.getElementById('artificers-loading');
    if (!e) { if (seen) mark('loading_gone'); return; }
    seen = true;
    if (e.dataset.stage) mark({ start: 'game_in', done: 'loading_fades' }[e.dataset.stage] ?? e.dataset.stage);
  }).observe(document, { childList: true, subtree: true, attributes: true, attributeFilter: ['data-stage'] });
  const raf = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (cb) => raf((t) => {
    const s = performance.now();
    try { return cb(t); } finally {
      const e = performance.now();
      if (e - s > 50) w.frames.push([Math.round(s), Math.round(e - s)]);
      try {
        const a = !w.marks.music && window.__artificers_audio && JSON.parse(window.__artificers_audio.snapshot());
        if (a?.ctx === 'running' && a.musicTrack) mark('music');
      } catch {}
      if (w.start) {
        const g = window.__artificers_game.state(), p = g.running ? `${g.phase} ${g.driver}` : 'none';
        if (p !== w.last) { w.last = p; w.phases.push([Math.round(performance.now() - w.start), p]); }
      }
    }
  });
}

// --- One browser for each run.
async function browser() {
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH, dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
  const home = await mkdtemp(join(process.env.PERF_TMP ?? tmpdir(), 'perf-wait-'));
  const chrome = spawn(join(browsers, dir, 'chrome-linux64/chrome'), ['--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${home}`,
    `--window-size=${W},${H}`, '--no-first-run', '--no-default-browser-check', '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
    '--disable-backgrounding-occluded-windows', '--ozone-platform=x11', '--use-gl=angle', '--use-angle=gl', '--enable-webgl', '--ignore-gpu-blocklist',
    '--disable-gpu-compositing', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
  const stop = () => { try { process.kill(-chrome.pid, 'SIGKILL'); } catch {} };
  process.on('exit', stop);
  const ws = new WebSocket(await new Promise((r) => { let l = ''; chrome.stderr.on('data', (d) => { l += d; const m = l.match(/listening on (ws:\S+)/); if (m) r(m[1]); }); }));
  await new Promise((r) => ws.addEventListener('open', r));
  let id = 0; const waiting = new Map();
  ws.addEventListener('message', (e) => { const m = JSON.parse(e.data); if (m.id) { waiting.get(m.id)?.(m); waiting.delete(m.id); } });
  const send = (method, params = {}, sessionId) => new Promise((ok, no) => {
    waiting.set(++id, (m) => m.error ? no(Error(`${method}: ${m.error.message}`)) : ok(m.result)); ws.send(JSON.stringify({ id, method, params, sessionId }));
  });
  return { send, end: async () => { stop(); await sleep(400); await rm(home, { recursive: true, force: true }).catch(() => {}); } };
}

/** A tab with its own storage (`apart`), and the few things a player does in it. */
async function tab(b, { apart, watched }) {
  const own = apart ? await b.send('Target.createBrowserContext') : {};
  const { targetId } = await b.send('Target.createTarget', { url: 'about:blank', ...own });
  const { sessionId } = await b.send('Target.attachToTarget', { targetId, flatten: true });
  const send = (m, p) => b.send(m, p, sessionId);
  for (const d of ['Page', 'Runtime', 'Network', 'Profiler']) await send(`${d}.enable`);
  await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: phone });
  if (phone) await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  if (watched) {
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${watch})()` });
    await send('Emulation.setCPUThrottlingRate', { rate: slow });
    await send('Network.emulateNetworkConditions', { offline: false, latency: rtt, downloadThroughput: kbps * 125, uploadThroughput: kbps * 125 });
  }
  const read = async (expression) => { const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }); if (r.exceptionDetails) throw Error(r.exceptionDetails.exception?.description ?? 'page'); return r.result.value; };
  const node = (i) => `window.__artificers_ui.snapshot().nodes['${i}']`;
  const until = async (x, what, ms = 120_000) => { for (const t = Date.now(); ; await sleep(50)) { const v = await read(x).catch(() => null); if (v) return v; if (Date.now() - t > ms) throw Error(`timed out: ${what}`); } };
  const click = async (i) => { // a real press, because sound may start only after one
    const at = await until(`(() => { const n = ${node(i)}; return n?.enabled && n.bounds; })()`, i), x = at.x + at.w / 2, y = at.y + at.h / 2;
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: 1 });
  };
  const open = (path) => send('Page.navigate', { url: page + path });
  const shot = async (name) => writeFile(join(out, `${name}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
  return { send, read, until, click, open, shot, node, now: () => read('performance.now()') };
}

const ready = `window.__artificers_ui && !document.getElementById('artificers-loading')`;
const LAB = `(() => { const s = window.__artificers_ui.snapshot(); return s.active_screen === 'screen.title' && !s.open_modals.length && s.nodes['station.hub.simulator']?.enabled; })()`;
const query = `?bot_books=fixed&seed=7${phone ? '&layout=compact_touch' : ''}`;

/** Someone else opens a party or a room; then that page sleeps, connected. Returns the link and what tells that one is in. */
async function host(b, link) {
  if (link === 'spell') return [query + SPELL, `(() => { const s = window.__artificers_ui.snapshot(); return !s.open_modals.includes('modal.welcome') && (s.active_screen !== 'screen.title' || s.open_modals.length > 0); })()`];
  const t = await tab(b, { apart: true });
  await t.open(query); await t.until(ready, 'the host'); await t.click('btn.welcome.guest'); await t.until(LAB, "the host's Lab"); await t.click('station.hub.simulator');
  if (link === 'party') { await t.click('btn.party.open'); await t.click('btn.party.create'); } else { await t.click('btn.title.create_room'); await t.click('btn.create.confirm'); }
  const badge = link === 'party' ? 'readout.party.code' : 'badge.lobby.room_code', code = await t.until(`${t.node(badge)}?.value`, `the ${link}'s code`, 20_000);
  await t.send('Page.setWebLifecycleState', { state: 'frozen' });
  return link === 'party' ? [`${query}#p=${code}`, `${t.node('badge.party.code')}?.value === '${code}' && (${t.node('list.party.members')}?.value ?? '').split(' · ').length === 2`] : [`${query}&room=${code}`, `${t.node('badge.lobby.room_code')}?.value === '${code}'`];
}

async function run(n) {
  const b = await browser(), row = {}, shot = (t, name) => args.shots && n === 1 && t.shot(name);
  try {
    const [path, inside] = args.link ? await host(b, args.link) : [query, LAB], t = await tab(b, { watched: true });
    if (args.profile) { await t.send('Profiler.setSamplingInterval', { interval: 1000 }); await t.send('Profiler.start'); }
    await t.open(path);
    if (args.again) {
      await t.until(ready, 'the first visit'); await t.click('btn.welcome.guest'); await t.until(LAB, 'the Lab'); await sleep(8000);
      await t.open(`${path}&again=1`); await t.until('location.search.includes("again")', 'the second visit');
    } else {
      await t.until(ready, 'the game'); await t.until(`${t.node('btn.welcome.guest')}?.enabled`, 'the name question'); row.name_question = await t.now(); await shot(t, 'name');
      await sleep(500); row.named = await t.now(); await t.click('btn.welcome.guest');
      if (args.link === 'room') { await t.until(`${t.node('btn.join.confirm')}?.enabled`, 'the room to join'); await t.click('btn.join.confirm'); }
    }
    await t.until(`${ready} && ${inside}`, 'being there'); row.there = await t.now(); await shot(t, args.link ?? 'lab');
    if (args.profile) await writeFile(join(out, `load-${n}.cpuprofile`), JSON.stringify((await t.send('Profiler.stop')).profile));
    if (args.again) await t.click('station.hub.simulator'); // the first press of this visit
    await t.until('window.__wait.marks.music', 'the music', 60_000).catch(() => {});
    if (!args.link) {
      await sleep(1500); if (!args.again) await t.click('station.hub.simulator'); await t.click('btn.title.quick_duel'); await sleep(1500);
      if (!await t.read(`${t.node('btn.lobby.start_match')}?.enabled`)) await t.click('btn.lobby.toggle_ready');
      await t.until(`${t.node('btn.lobby.start_match')}?.enabled`, 'Start'); await sleep(500);
      await t.read('window.__wait.start = performance.now()'); await t.click('btn.lobby.start_match');
      await t.until(`window.__wait.phases.some((p) => p[1].startsWith('Action'))`, 'the first turn'); await shot(t, 'turn');
      await t.until(`window.__wait.phases.some((p) => p[1] === 'Action human')`, "the player's turn");
    }
    const w = await t.read('window.__wait'), at = (x) => w.phases.find((p) => p[1].startsWith(x))?.[0];
    const files = await t.read(`performance.getEntriesByType('resource').map((r) => [r.name.split('/').pop(), Math.round(r.startTime), Math.round(r.responseEnd), r.transferSize])`);
    const end = (x) => files.find((f) => x.test(f[0]))?.[2];
    Object.assign(row, { game_in: w.marks.game_in, music_in: end(/Menu.*opus/), picture_in: end(/^sluice/), loading_fades: w.marks.loading_fades, music_after_press: w.marks.music - w.marks.press,
      first_turn: at('Action'), own_turn: at('Action human'), frames: w.frames, files });
    for (const k in row) if (typeof row[k] === 'number') row[k] = Math.round(row[k]);
    return row;
  } finally { await b.end(); }
}

const rows = [], runs = +(args.runs ?? 3), names = ['game_in', 'music_in', 'picture_in', 'loading_fades', 'name_question', 'named', 'there', 'music_after_press', 'first_turn', 'own_turn'];
try {
  for (let n = 1; n <= runs; n++) { rows.push(await run(n)); console.log(names.filter((k) => rows.at(-1)[k] != null).map((k) => `${k} ${rows.at(-1)[k]}`).join(', ')); }
  const mid = Object.fromEntries(names.map((k) => [k, rows.map((r) => r[k]).filter((v) => v != null).sort((x, y) => x - y)]).filter(([, v]) => v.length).map(([k, v]) => [k, v[v.length >> 1]]));
  await writeFile(join(out, 'wait.json'), JSON.stringify({ args, W, H, slow, kbps, rtt, mid, rows }, null, 1));
  console.log('medians', JSON.stringify(mid));
} finally { relay?.kill(); }
process.exit(0);
