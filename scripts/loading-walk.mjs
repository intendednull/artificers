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
  '.json': 'application/json', '.svg': 'image/svg+xml', '.webp': 'image/webp' };

// Serves as the relay does: hashed files are cached for good, brotli where there is a sibling.
let fault = '', asked = [];
const server = createServer(async (req, res) => {
  const { pathname } = new URL(req.url, 'http://x');
  const file = join(DIST, pathname === '/' ? 'index.html' : pathname);
  const wasm = pathname.endsWith('.wasm');
  const picture = /\/sluice[^/]*\.(webp|png)$/.exec(pathname)?.[1];
  if (picture) asked.push(picture);
  try {
    if ((fault === 'missing' && wasm) || (fault === 'no picture' && picture) || (fault === 'no script' && /\/client-[^/]*\.js$/.test(pathname))) throw Error('gone');
    const br = existsSync(`${file}.br`);
    const spoiled = picture === 'webp' ? /unreadable/.test(fault) : fault === 'both unreadable';
    const body = picture && spoiled ? Buffer.from('not a picture') : await readFile(br ? `${file}.br` : file);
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
let id = 0, sid, frames = [], said = [];
const waiting = new Map();
ws.addEventListener('message', (ev) => {
  const m = JSON.parse(ev.data);
  if (m.method === 'Page.screencastFrame') {
    frames.push({ at: m.params.metadata.timestamp * 1000, png: m.params.data });
    send('Page.screencastFrameAck', { sessionId: m.params.sessionId });
  } else if (m.method === 'Runtime.consoleAPICalled') {
    said.push(`${m.params.type}: ${m.params.args.map((a) => a.value ?? a.description ?? '').join(' ')}`);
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
await send('Runtime.enable');
await send('Network.enable');
await send('Page.addScriptToEvaluateOnNewDocument', { source: `(() => {
  const w = window.__walk = { blocks: [], stages: [], origin: performance.timeOrigin, longest: 0 };
  // The first backing store can be much larger than the final one.
  const gl = WebGL2RenderingContext.prototype;
  for (const method of ['renderbufferStorage', 'renderbufferStorageMultisample', 'texStorage2D']) {
    const allocate = gl[method];
    gl[method] = function (...args) {
      if (this.canvas.id === 'artificers') {
        const size = [this.canvas.width, this.canvas.height];
        if (!w.largest || size[0] * size[1] > w.largest[0] * w.largest[1]) w.largest = size;
      }
      return allocate.apply(this, args);
    };
  }
  // The longest wait for a frame once the game is on its own.
  let last = 0;
  requestAnimationFrame(function frame() {
    const now = performance.now();
    if (w.stages.at(-1)?.stage === 'done') w.longest = Math.max(w.longest, last && now - last);
    last = now;
    requestAnimationFrame(frame);
  });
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
    new MutationObserver(() => { if (!el.isConnected) w.gone ??= performance.now(); }).observe(el.parentNode, { childList: true });
  });
})()` });

/** Loads the page and films it until `until` is true in the page. */
async function load(name, { size = [1280, 720], kbps = 0, still = false, hash = '', query = '', meanwhile, until = '!!window.__walk?.stages.length && !document.getElementById("artificers-loading")', secs = 45 } = {}) {
  await send('Page.navigate', { url: 'about:blank' });
  await send('Emulation.setDeviceMetricsOverride', { width: size[0], height: size[1], deviceScaleFactor: 1, mobile: size[1] < 500 });
  await send('Emulation.setEmulatedMedia', { features: [{ name: 'prefers-reduced-motion', value: still ? 'reduce' : 'no-preference' }] });
  await send('Network.emulateNetworkConditions', { offline: false, latency: kbps ? 40 : 0, downloadThroughput: kbps ? kbps * 125 : -1, uploadThroughput: -1 });
  if (kbps || fault) await send('Network.clearBrowserCache');
  frames = [];
  await send('Page.startScreencast', { format: 'png', everyNthFrame: 1 });
  await send('Page.navigate', { url: url + query + hash });
  const beside = meanwhile?.();
  for (const end = Date.now() + secs * 1000; !(await evaluate(until)); await sleep(100)) assert(Date.now() < end, `${name}: timed out: ${JSON.stringify(await evaluate('window.__walk'))}`);
  await beside;
  if (until.includes("!document")) await sleep(2_400);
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
  return { ...got, film, started, name, size };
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

/** Nothing of the game shows before it is finished, and the first picture after this screen is whole. */
async function handsOver(run) {
  const done = run.stages.find((s) => s.stage === 'done').at;
  const [w, h] = run.size, corner = [8, h - 48, 160, 40], all = [0, 0, w, h];
  const under = run.film.filter((f) => f.at > run.started.at && f.at < done - 20).map((f) => f.png);
  const step = Math.ceil(under.length / 12);
  const seen = await changes(under.filter((_, i) => i % step === 0), corner);
  assert(seen.every((n) => n === 0), `${run.name}: the game showed through: ${seen}`);
  const after = run.film.filter((f) => f.at > run.gone + 900).map((f) => f.png);
  if (SHOTS) for (const [i, png] of [after[0], after.at(-1)].entries()) await writeFile(join(SHOTS, `${run.name}-game-${i + 1}.png`), Buffer.from(png, 'base64'));
  const [late] = await changes([after[0], after.at(-1)], all);
  console.log(`  up for ${Math.round(done - run.started.at)} ms of start-up; ${(late * 100 / (w * h)).toFixed(1)}% of the game's picture changed after that, longest wait for a frame ${Math.round(run.longest)} ms`);
  assert(run.longest < 700, `${run.name}: the game froze for ${Math.round(run.longest)} ms after this screen left`);
  assert(late < w * h * 0.1, `${run.name}: the game's first picture was not finished`);
}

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

// `--only films`, `--only failures` or `--only picture` runs one part.
const part = (name) => !opt('only') || opt('only') === name;
if (part('films')) {
  const slow = await load('slow', { kbps: 16_000 });
  const seen = slow.stages.filter((s) => s.stage === 'download').map((s) => s.done);
  assert(seen.length > 20 && seen.every((n, i) => !i || n >= seen[i - 1]), `the bar fills step by step: ${seen}`);
  // The last piece can be a big one.
  assert(seen.at(-1) >= 80, `the bar was at ${seen.at(-1)}% when the download ended`);
  assert(slow.stages.every((s) => s.done < 100 || s.stage !== 'download' || s.at > slow.started.at - 50), 'a full bar says "Starting up"');
  await moves(slow);

  await handsOver(slow);

  // Someone who starts at once: clicks where the game's buttons will be, and types a name.
  const early = async () => {
    for (const end = Date.now() + 30_000; !(await evaluate('!!window.__artificers_ui && !!document.getElementById("artificers-loading")').catch(() => false)); await sleep(20))
      assert(Date.now() < end, 'the loading screen left before the game was there');
    for (const [x, y] of [[495, 565], [700, 565], [640, 360]])
      for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
    for (const text of 'Zed') await send('Input.dispatchKeyEvent', { type: 'keyDown', text, key: text, code: `Key${text.toUpperCase()}` });
  };
  const warm = await load('cached', { meanwhile: early });
  assert(warm.stages.every((s) => !s.bar), 'a cached game shows no bar');
  await handsOver(warm);
  const { name, focus, screen } = await evaluate(`(() => { const s = window.__artificers_ui.snapshot();
    return { name: s.nodes['input.welcome.name']?.value, focus: document.activeElement?.id, screen: s.open_modals.join() }; })()`);
  assert.deepEqual({ name, focus }, { name: 'Zed', focus: 'artificers' }, `typed early, on ${screen}`);
  console.log(`  a name typed early arrived (${name}), the clicks did nothing (${screen}) and the game has the keys`);

  // Pictures of the page itself: the browser's frames hold the whole window, not a phone's.
  const page = async () => {
    const at = (what) => evaluate(what).catch(() => false);
    for (const end = Date.now() + 20_000; Date.now() < end && !(await at('+document.querySelector("#artificers-loading .track").getAttribute("aria-valuenow") > 40')); await sleep(20));
    if (SHOTS) await writeFile(join(SHOTS, 'phone-page.png'), Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64'));
  };
  const phone = await load('phone', { size: [800, 360], kbps: 16_000, meanwhile: page });
  await moves(phone);
  await handsOver(phone);
  assert.deepEqual(await evaluate('window.__walk.largest'), [800, 360], 'oversized startup targets');
  await handsOver(await load('invite', { hash: '#p=ABCDEFGHJKMNP' }));
  const still = await load('reduced-motion', { still: true });
  await moves(still);
  await handsOver(still);
}
if (part('failures')) {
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

/** The graphics side is lost (a driver restart, a phone short of memory): "Reload" brings the picture back too. */
async function contextLost() {
  const button = `document.querySelector('[data-qa="btn.shell.context_lost.reload"]')`;
  await evaluate(`window.__old = true, document.getElementById('artificers').getContext('webgl2').getExtension('WEBGL_lose_context').loseContext()`);
  for (const end = Date.now() + 5_000; !(await evaluate(`!!${button}?.getBoundingClientRect().width`)); await sleep(50)) assert(Date.now() < end, 'no way back after the graphics side was lost');
  const [x, y] = await evaluate(`(() => { const r = ${button}.getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()`);
  for (const type of ['mousePressed', 'mouseReleased']) await send('Input.dispatchMouseEvent', { type, x, y, button: 'left', clickCount: 1 });
  for (const end = Date.now() + 20_000; !(await evaluate('!window.__old && !!window.__artificers_ui').catch(() => false)); await sleep(100)) assert(Date.now() < end, 'the page did not reload');
  const drawn = await practiceDrawn('after a lost context');
  assert(drawn > 0.5, `after a lost context: ${Math.round(drawn * 100)}% of Practice's sky is painted`);
  console.log(`  the graphics side was lost: Reload brought the game back with ${Math.round(drawn * 100)}% of the sky painted`);
}

// Practice's picture, which the page decodes: nothing the game can't do without. The game's own errors
// and warnings reach the console, where the walks look for them.
const heard = (what, start) => assert(said.some((l) => l.startsWith(start)), `${what} did not reach the console: ${JSON.stringify(said)}`);
/** Goes from the Lab to Practice, which works without the picture too: how much of the sky there is painted. */
async function practiceDrawn(what) {
  const until = async (expression, why) => {
    for (const end = Date.now() + 20_000; !(await evaluate(expression)); await sleep(100)) assert(Date.now() < end, `${what}: ${why}`);
  };
  const node = (id) => `window.__artificers_ui.snapshot().nodes['${id}']`;
  await until('!!window.__artificers_ui && !document.getElementById("artificers-loading")', 'the game did not start');
  // The welcome comes once, on a browser's first visit.
  const first = await evaluate('window.__artificers_ui.snapshot().open_modals.includes("modal.welcome")');
  for (const id of [...(first ? ['btn.welcome.guest'] : []), 'station.hub.simulator', 'btn.title.sandbox']) {
    await until(`!!${node(id)}?.enabled`, `no ${id}`);
    if (id.startsWith('station')) assert(await evaluate('window.__artificers_ui.view().hub.active'), `${what}: the Lab is not there`);
    await evaluate(`window.__artificers_ui.act({ Click: '${id}' })`);
    await sleep(300);
  }
  await until(`!!${node('toggle.sandbox.no_cooldowns')}`, 'Practice did not open');
  await sleep(1_500);
  const { data } = await send('Page.captureScreenshot', { format: 'png' });
  if (SHOTS) await writeFile(join(SHOTS, `practice-${what.replaceAll(' ', '-')}.png`), Buffer.from(data, 'base64'));
  // The upper middle of the arena: sky, moon and islands in the picture, near black without it.
  return evaluate(`(async () => {
    const img = await createImageBitmap(await (await fetch('data:image/png;base64,${data}')).blob());
    const [x, y, w, h] = [0.3, 0.2, 0.35, 0.3].map((f, i) => Math.round(f * (i % 2 ? img.height : img.width)));
    const d = new OffscreenCanvas(w, h).getContext('2d');
    d.drawImage(img, -x, -y);
    const px = d.getImageData(0, 0, w, h).data;
    let lit = 0;
    for (let i = 0; i < px.length; i += 4) lit += Math.max(px[i], px[i + 1], px[i + 2]) > 50;
    return lit / (w * h);
  })()`);
}

if (part('picture')) {
  for (const [what, wanted, wrong] of [['fine', ['webp'], null], ['no picture', ['webp'], '404 for assets/sluice-'],
    ['webp unreadable', ['webp', 'png'], null], ['both unreadable', ['webp', 'png'], '']]) {
    fault = what === 'fine' ? '' : what;
    [said, asked] = [[], []];
    await send('Network.clearBrowserCache');
    await load(what, { query: '?no_such_option=1' });
    assert.deepEqual(asked, wanted, `${what}: the page asked for ${asked}`);
    const errors = said.filter((l) => /^error|ERROR|panicked/.test(l) && !/Failed to load resource/.test(l));
    if (wrong === null) assert.deepEqual(errors, [], what);
    else heard(`${what}: the reason`, `error: ERROR client::hub::picture: the Lab's picture: ${wrong ? `Error: ${wrong}` : ''}`);
    heard('a warning', 'warning: WARN client::config: unknown option no_such_option=1');
    heard('information', 'log: INFO ');
    // The game file has all of the line to itself: the Lab's music and the picture come after it.
    const [game, music, picture] = await evaluate(`['_bg.wasm', '.opus', '.webp'].map((n) => performance.getEntriesByType('resource').find((r) => r.name.endsWith(n)))
      .map((r) => [r.startTime, r.responseEnd].map(Math.round))`);
    assert(music[0] >= game[1] && picture[0] >= game[1], `game in at ${game[1]} ms, music asked for at ${music[0]}, picture at ${picture[0]}`);
    const drawn = await practiceDrawn(what);
    assert(what === 'no picture' || what === 'both unreadable' ? drawn < 0.05 : drawn > 0.5,
      `${what}: ${Math.round(drawn * 100)}% of Practice's sky is painted`);
    console.log(`  the page asked for ${asked.join(', then ')}; ${errors[0]?.slice(0, 160) ?? 'no errors'}; game in at ${game[1]} ms, picture asked for at ${picture[0]} ms; ${Math.round(drawn * 100)}% of the sky painted`);
    if (what === 'fine') await contextLost();
  }
}
fault = '';
console.log('loading: PASS');
process.exit(0);
