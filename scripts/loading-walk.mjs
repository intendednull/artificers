#!/usr/bin/env node
// The loading screen (`#artificers-loading` in web/index.html) in a real browser: a slow download, a
// cached game, a download that is cut off (Chrome says nothing
// about that one: the page has to notice), a file that is missing, reduced motion and a phone.
//
//   Xvfb :90 & DISPLAY=:90 LIBGL_ALWAYS_SOFTWARE=1 nix develop -c node scripts/loading-walk.mjs [--dist DIR] [--shots DIR]
//
// The game blocks the page's script for seconds while it starts, so the page can't be asked whether
// anything moves. The browser's own frames (screencast) are: the ring has to look different in
// frames that came inside one block. Needs a release build with its `.br` files or without.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, readdir, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { dirname, extname, join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';

const args = process.argv.slice(2);
const opt = (name) => { const i = args.indexOf(`--${name}`); return i < 0 ? undefined : args[i + 1]; };
const DIST = resolve(opt('dist') ?? join(dirname(fileURLToPath(import.meta.url)), '..', 'dist'));
const SHOTS = opt('shots');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mime = { '.html': 'text/html', '.js': 'text/javascript', '.mjs': 'text/javascript', '.wasm': 'application/wasm',
  '.json': 'application/json', '.svg': 'image/svg+xml' };

// Serves as the relay does: hashed files are cached for good, brotli where there is a sibling.
let fault = '';
const server = createServer(async (req, res) => {
  const { pathname } = new URL(req.url, 'http://x');
  const file = join(DIST, pathname === '/' ? 'index.html' : pathname);
  const wasm = pathname.endsWith('.wasm');
  try {
    if ((fault === 'missing' && wasm) || (fault === 'no script' && /\/client-[^/]*\.js$/.test(pathname))) throw Error('gone');
    const br = existsSync(`${file}.br`);
    const body = await readFile(br ? `${file}.br` : file);
    res.writeHead(200, { 'content-type': mime[extname(file)] ?? 'application/octet-stream', 'content-length': body.length,
      'cache-control': /\/client-/.test(pathname) && !fault ? 'public, max-age=31536000, immutable' : 'no-store',
      ...(br ? { 'content-encoding': 'br' } : {}) });
    if (fault === 'cut' && wasm) {
      res.write(body.subarray(0, body.length >> 1));
      setTimeout(() => res.destroy(), 1_500);
    } else res.end(body);
  } catch { res.writeHead(404).end('not found'); }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const url = `http://127.0.0.1:${server.address().port}/`;

const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
assert(browsers && process.env.DISPLAY, 'run inside nix develop, on a virtual display');
const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
const proc = spawn(join(browsers, dir, 'chrome-linux64', 'chrome'), ['--mute-audio', '--remote-debugging-port=0',
  `--user-data-dir=${await mkdtemp(join(tmpdir(), 'loading-walk-'))}`, '--no-first-run', '--no-default-browser-check',
  '--kiosk', '--window-size=1280,720', '--ozone-platform=x11', '--use-gl=angle', '--use-angle=gl', '--enable-webgl',
  '--ignore-gpu-blocklist', '--disable-software-rasterizer', '--disable-backgrounding-occluded-windows',
  'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
const kill = () => { try { process.kill(-proc.pid, 'SIGKILL'); } catch {} };
process.on('exit', kill);
for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(sig, () => process.exit(128));
const ws = new WebSocket(await new Promise((res, rej) => {
  let log = '';
  proc.stderr.on('data', (d) => { log += d; const m = log.match(/listening on (ws:\S+)/); if (m) res(m[1]); });
  proc.on('exit', () => rej(Error(`the browser stopped:\n${log}`)));
}));
await new Promise((r) => ws.addEventListener('open', r));
let id = 0, sid, frames = [];
const waiting = new Map();
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data);
  if (m.method === 'Page.screencastFrame') {
    frames.push({ at: m.params.metadata.timestamp * 1000, png: m.params.data });
    send('Page.screencastFrameAck', { sessionId: m.params.sessionId });
  } else if (m.id) { waiting.get(m.id)?.(m); waiting.delete(m.id); }
});
const send = (method, params = {}, session = sid) => new Promise((res, rej) => {
  waiting.set(++id, (m) => (m.error ? rej(Error(`${method}: ${m.error.message}`)) : res(m.result)));
  ws.send(JSON.stringify({ id, method, params, ...(session ? { sessionId: session } : {}) }));
});
const evaluate = async (expression) => {
  const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
  assert(!r.exceptionDetails, JSON.stringify(r.exceptionDetails));
  return r.result.value;
};
const { targetInfos } = await send('Target.getTargets', {}, '');
sid = (await send('Target.attachToTarget', { targetId: targetInfos.find((t) => t.type === 'page').targetId, flatten: true }, '')).sessionId;
await send('Page.enable');
await send('Network.enable');
await send('Page.addScriptToEvaluateOnNewDocument', { source: `(() => {
  const w = window.__walk = { blocks: [], stages: [], origin: performance.timeOrigin };
  new PerformanceObserver((l) => { for (const e of l.getEntries()) w.blocks.push([e.startTime, e.duration]); }).observe({ type: 'longtask', buffered: true });
  addEventListener('DOMContentLoaded', () => {
    const el = document.getElementById('artificers-loading');
    const at = (q) => { const r = el.querySelector(q).getBoundingClientRect(); return [r.x, r.y, r.width, r.height].map(Math.round); };
    w.ring = at('.ring');
    w.line = [0, at('.line')[1], innerWidth, at('.line')[3]];
    const note = () => w.stages.push({ at: performance.now(), stage: el.dataset.stage, bar: 'bar' in el.dataset,
      done: +(el.querySelector('.track').getAttribute('aria-valuenow') ?? 0), line: el.querySelector('.line').textContent });
    note();
    new MutationObserver(note).observe(el, { attributes: true, subtree: true });
  });
})()` });

/** Loads the page and films it until `until` is true in the page. */
async function load(name, { size = [1280, 720], kbps = 0, still = false, until = '!!window.__walk?.stages.length && !document.getElementById("artificers-loading")', secs = 45 } = {}) {
  await send('Page.navigate', { url: 'about:blank' });
  await send('Emulation.setDeviceMetricsOverride', { width: size[0], height: size[1], deviceScaleFactor: 1, mobile: size[1] < 500 });
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: still ? 'reduce' : 'no-preference' }] });
  await send('Network.emulateNetworkConditions', { offline: false, latency: kbps ? 40 : 0, downloadThroughput: kbps ? kbps * 125 : -1, uploadThroughput: -1 });
  if (kbps || fault) await send('Network.clearBrowserCache');
  frames = [];
  await send('Page.startScreencast', { format: 'png', everyNthFrame: 1 });
  await send('Page.navigate', { url });
  for (const end = Date.now() + secs * 1000; !(await evaluate(until)); await sleep(100)) assert(Date.now() < end, `${name}: timed out: ${JSON.stringify(await evaluate('window.__walk'))}`);
  await send('Page.stopScreencast');
  const got = await evaluate('window.__walk');
  const film = frames.map((f) => ({ ...f, at: f.at - got.origin }));
  const started = got.stages.find((s) => s.stage === 'start');
  console.log(`${name}: ${film.length} frames; ${got.stages.filter((s, i, a) => s.stage !== a[i - 1]?.stage).map((s) => `${s.stage} at ${Math.round(s.at)} ms`).join(', ')}; ` +
    `longest block ${Math.round(Math.max(0, ...got.blocks.map((b) => b[1])))} ms`);
  if (SHOTS) {
    await mkdir(SHOTS, { recursive: true });
    const pick = (at) => film.findLast((f) => f.at <= at) ?? film[0];
    for (const [what, at] of [['download', started ? started.at * 0.6 : 1e9], ['start', started ? started.at + 700 : 1e9]])
      await writeFile(join(SHOTS, `${name}-${what}.png`), Buffer.from(pick(at).png, 'base64'));
  }
  return { ...got, film, started, name };
}

/** How many pixels in a part of the page differ between the first frame and each other one. */
const changes = (pngs, [x, y, w, h]) => evaluate(`(async () => {
  const out = [];
  let first;
  for (const png of ${JSON.stringify(pngs)}) {
    const img = await createImageBitmap(await (await fetch('data:image/png;base64,' + png)).blob());
    const d = new OffscreenCanvas(${w}, ${h}).getContext('2d');
    d.drawImage(img, ${-x}, ${-y});
    const px = d.getImageData(0, 0, ${w}, ${h}).data;
    if (!first) { first = px; continue; }
    let n = 0;
    for (let i = 0; i < px.length; i += 4) n += Math.abs(px[i] - first[i]) + Math.abs(px[i + 1] - first[i + 1]) > 24;
    out.push(n);
  }
  return out;
})()`);

/** While the game blocked the page's script, the browser showed "Starting up" and moved the ring. */
async function moves(run) {
  // The first long one after "Starting up": the later ones come after the game's first picture.
  const blocks = run.blocks.filter(([at, ms]) => ms >= 250 && at + ms > run.started.at);
  for (const [at, ms] of blocks) {
    const inside = run.film.filter((f) => f.at > Math.max(at, run.started.at) + 60 && f.at < at + ms);
    if (inside.length < 4) continue;
    const step = Math.max(1, Math.floor(inside.length / 8));
    const some = inside.filter((_, i) => i % step === 0).map((f) => f.png);
    const ring = await changes(some, run.ring);
    console.log(`  a block of ${Math.round(ms)} ms at ${Math.round(at)} ms: ${inside.length} frames drawn in it, ring pixels changed since its first: ${ring.join(' ')}`);
    // The slow pulse of reduced motion needs a few frames to show.
    assert(ring.filter((n) => n > 40).length >= ring.length * 0.75, `${run.name}: the ring stood still in a block of ${Math.round(ms)} ms`);
    const before = run.film.findLast((f) => f.at < run.started.at - 20);
    const [line] = await changes([before.png, some[0]], run.line);
    assert(line > 40, `${run.name}: "Starting up" was not on screen while the game started (${line} pixels)`);
    return;
  }
  assert.fail(`${run.name}: no block with frames in it: ${JSON.stringify(blocks)}`);
}

// `--only films` or `--only failures` runs one half.
if (opt('only') !== 'failures') {
  const slow = await load('slow', { kbps: 16_000 });
  const seen = slow.stages.filter((s) => s.stage === 'download').map((s) => s.done);
  assert(seen.length > 20 && seen.every((n, i) => !i || n >= seen[i - 1]) && seen.at(-1) >= 90, `the bar fills step by step: ${seen}`);
  assert(slow.stages.every((s) => s.done < 100 || s.stage !== 'download' || s.at > slow.started.at - 50), 'a full bar says "Starting up"');
  await moves(slow);

  const warm = await load('cached');
  assert(warm.stages.every((s) => !s.bar), 'a cached game shows no bar');
  const phone = await load('phone', { size: [800, 360], kbps: 40_000 });
  await moves(phone);
  await moves(await load('reduced-motion', { still: true }));
}
if (opt('only') !== 'films') {
  const failed = 'document.getElementById("artificers-loading")?.dataset.stage === "failed"';
  for (const [what, size] of [['cut', [1280, 720]], ['missing', [800, 360]], ['no script', [1280, 720]]]) {
    fault = what;
    await load(what, { until: failed, secs: 25, size });
    const { line, button, top } = await evaluate(`(() => {
      const el = document.getElementById('artificers-loading'), b = el.querySelector('button'), r = b.getBoundingClientRect();
      const hit = document.elementFromPoint(r.x + r.width / 2, r.y + r.height / 2);
      return { line: el.querySelector('.line').textContent, button: [r.x, r.y, r.right, r.bottom], top: hit === b };
    })()`);
    assert.match(line, /didn't download/);
    assert(top && button[1] > 0 && button[3] <= size[1], `${what}: the button is on screen and on top: ${button}`);
    if (SHOTS) await writeFile(join(SHOTS, `failed-${what.replace(' ', '-')}.png`), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
    fault = '';
    const [x, y] = [(button[0] + button[2]) / 2, (button[1] + button[3]) / 2];
    for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
    for (const end = Date.now() + 20_000; !(await evaluate('!!window.__artificers_ui && !document.getElementById("artificers-loading")').catch(() => false)); await sleep(100))
      assert(Date.now() < end, `${what}: "Reload" did not bring the game back`);
    console.log(`  "${line}" and Reload brought the game back`);
  }
}
console.log('loading: PASS');
process.exit(0);
