#!/usr/bin/env node
// Drives the trunk build in headless Chromium over the DevTools protocol (no npm packages):
// serves dist/, opens the page with a query, echoes the page console, optionally screenshots,
// and exits when a console line matches --until (or on --timeout).
//
//   node scripts/web-bench.mjs --query 'bench=1' --until 'BENCH DONE' --timeout 240
//   node scripts/web-bench.mjs --query 'churn=low' --shot tests/out/c1-web.png --shot-at 4 --timeout 8
//   node scripts/web-bench.mjs --shots 'a.png@4,b.png@6.5' --actions '3:keydown:KeyD;3.5:keyup:KeyD;4:move:900,300'
//
//   node scripts/web-bench.mjs --script scripts/int1-duel.js --until 'INT1 DONE' --timeout 600
//
// --actions: `seconds:kind:arg` separated by `;`. Kinds: keydown/keyup CODE (e.g. KeyD, Space,
// Digit2, Enter), move X,Y, down X,Y / up X,Y (left button), rdown/rup X,Y (right), wheel DY,
// focus (give the canvas keyboard focus, as a user's first click would).
//
// Chromium comes from the flake's playwright browsers ($PLAYWRIGHT_BROWSERS_PATH). WebGL2 runs
// on SwiftShader (CPU), a pessimistic proxy for a real GPU. --gpu tries the host GPU instead.
// vsync and the frame-rate limit are disabled so frame times measure throughput, not 60 Hz.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { readFile, mkdtemp, writeFile, readdir } from 'node:fs/promises';
import { join, extname, dirname } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { acceptWelcome } from './welcome-e2e.mjs';

const args = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => {
    if (a.startsWith('--')) acc.push([a.slice(2), all[i + 1]?.startsWith('--') || all[i + 1] === undefined ? '1' : all[i + 1]]);
    return acc;
  }, []),
);
const root = args.dist ?? join(dirname(fileURLToPath(import.meta.url)), '..', 'dist');
const timeout = Number(args.timeout ?? 60) * 1000;
const [w, h] = (args.size ?? '1536x864').split('x').map(Number);

const mime = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css' };
const server = createServer(async (req, res) => {
  const path = join(root, decodeURIComponent(new URL(req.url, 'http://x').pathname));
  try {
    const body = await readFile(path.endsWith('/') ? join(path, 'index.html') : path);
    res.writeHead(200, { 'content-type': mime[extname(path)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const port = server.address().port;

const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
const profile = await mkdtemp(join(tmpdir(), 'c1-chrome-'));
const flags = [
  '--headless=new', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
  `--window-size=${w},${h}`, '--no-first-run', '--no-default-browser-check',
  ...(args.uncapped ? ['--disable-gpu-vsync', '--disable-frame-rate-limit'] : []),
  '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
  ...(args.gpu ? ['--enable-gpu', '--use-angle=vulkan', '--enable-features=Vulkan', '--ignore-gpu-blocklist']
              : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader']),
  'about:blank',
];
const proc = spawn(chrome, flags, { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
// Always take the whole browser process group down: on normal exit, an uncaught throw, or a signal
// (a thrown top-level error used to leave Chromium running, orphaned to the user's systemd).
const killBrowser = () => { try { process.kill(-proc.pid, 'SIGKILL'); } catch {} };
process.on('exit', killBrowser);
for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(sig, () => process.exit(128 + (sig === 'SIGINT' ? 2 : sig === 'SIGTERM' ? 15 : 1)));
const wsUrl = await new Promise((resolve, reject) => {
  let buf = '';
  proc.stderr.on('data', (d) => {
    buf += d;
    const m = buf.match(/DevTools listening on (ws:\/\/\S+)/);
    if (m) resolve(m[1]);
  });
  proc.on('exit', () => reject(new Error(`chrome exited:\n${buf}`)));
});

const ws = new WebSocket(wsUrl);
await new Promise((r) => ws.addEventListener('open', r));
let nextId = 1;
const pending = new Map();
const listeners = [];
ws.addEventListener('message', (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  } else listeners.forEach((l) => l(msg));
});
const send = (method, params = {}, sessionId) =>
  new Promise((resolve) => {
    const id = nextId++;
    pending.set(id, resolve);
    ws.send(JSON.stringify({ id, method, params, sessionId }));
  });

const { result: { targetId } } = await send('Target.createTarget', { url: 'about:blank' });
const { result: { sessionId } } = await send('Target.attachToTarget', { targetId, flatten: true });
await send('Runtime.enable', {}, sessionId);
await send('Page.enable', {}, sessionId);

let finish;
const finished = new Promise((r) => (finish = r));
const until = args.until ? new RegExp(args.until) : null;
listeners.push((msg) => {
  if (msg.method === 'Runtime.consoleAPICalled') {
    const text = msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').replace(/%c/g, '');
    console.log(`[page] ${text}`);
    // A --script can ask for a screenshot: console.log('web-bench:shot <path>').
    const shot = /^web-bench:shot (\S+)/.exec(text);
    if (shot) {
      send('Page.captureScreenshot', { format: 'png' }, sessionId)
        .then(({ result }) => writeFile(shot[1], Buffer.from(result.data, 'base64')))
        .then(() => console.log(`web-bench: screenshot -> ${shot[1]}`));
    }
    if (until && until.test(text)) finish('until');
  } else if (msg.method === 'Runtime.exceptionThrown') {
    console.log(`[page exception] ${JSON.stringify(msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text)}`);
  }
});

const url = `http://127.0.0.1:${port}/index.html?bot_books=fixed&${args.query ?? ''}`;
console.log(`web-bench: ${chrome.split('/').slice(-3).join('/')} ${args.gpu ? 'host GPU' : 'SwiftShader'} ${w}x${h} ${url}`);
await send('Page.navigate', { url }, sessionId);

// Timed actions and in-page gameplay scripts expect an interactive Lab.
// Leave raw startup screenshots and non-interactive renderer benchmarks alone.
const query = new URL(url).searchParams;
if ((args.actions || args.script) && !query.has('bench') && !query.has('headless')) {
  const dispatch = async (method, params, sid) => {
    const reply = await send(method, params, sid);
    if (reply.error) throw Error('CDP failed during welcome: ' + method);
    return reply.result;
  };
  await acceptWelcome({
    send:dispatch, sid:sessionId,
    async evaluate(expression, sid) {
      const response = await dispatch('Runtime.evaluate', {expression, returnByValue:true}, sid);
      if (response.exceptionDetails) throw Error('Page error during welcome');
      return response.result.value;
    },
  });
}

const keyText = (code) => (code.startsWith('Key') ? code.slice(3).toLowerCase() : code.startsWith('Digit') ? code.slice(5) : code === 'Space' ? ' ' : '');
let mouse = { x: w / 2, y: h / 2 };
for (const step of (args.actions ?? '').split(';').filter(Boolean)) {
  const [at, kind, arg = ''] = step.split(':');
  setTimeout(async () => {
    const [ax, ay] = arg.split(',').map(Number);
    if (kind === 'keydown' || kind === 'keyup') {
      const key = keyText(arg) || arg;
      await send('Input.dispatchKeyEvent', { type: kind === 'keydown' ? 'keyDown' : 'keyUp', code: arg, key, text: kind === 'keydown' ? keyText(arg) : undefined }, sessionId);
    } else if (kind === 'move') {
      mouse = { x: ax, y: ay };
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: ax, y: ay }, sessionId);
    } else if (kind === 'down' || kind === 'up' || kind === 'rdown' || kind === 'rup') {
      mouse = { x: ax, y: ay };
      const button = kind.startsWith('r') ? 'right' : 'left';
      const type = kind.endsWith('down') ? 'mousePressed' : 'mouseReleased';
      await send('Input.dispatchMouseEvent', { type, x: ax, y: ay, button, clickCount: 1 }, sessionId);
    } else if (kind === 'focus') {
      await send('Runtime.evaluate', { expression: "document.querySelector('canvas').focus()" }, sessionId);
    } else if (kind === 'wheel') {
      await send('Input.dispatchMouseEvent', { type: 'mouseWheel', x: mouse.x, y: mouse.y, deltaX: 0, deltaY: Number(arg) }, sessionId);
    }
    console.log(`web-bench: t=${at}s ${kind} ${arg}`);
  }, Number(at) * 1000);
}

// --script FILE: page-side JavaScript evaluated at --script-at seconds (default 3), e.g. a
// bridge-driven scenario (`window.__artificers_ui` / `window.__artificers_game`).
if (args.script) {
  const code = await readFile(args.script, 'utf8');
  setTimeout(async () => {
    const r = await send('Runtime.evaluate', { expression: code, awaitPromise: false }, sessionId);
    if (r.result?.exceptionDetails) console.log(`web-bench: script threw ${JSON.stringify(r.result.exceptionDetails.exception?.description)}`);
    else console.log(`web-bench: script started (${args.script})`);
  }, Number(args['script-at'] ?? 3) * 1000);
}

const shots = (args.shots ?? '').split(',').filter(Boolean).map((s) => s.split('@'));
if (args.shot) shots.push([args.shot, args['shot-at'] ?? 4]);
let shotsLeft = shots.length;
for (const [path, at] of shots) {
  setTimeout(async () => {
    const { result } = await send('Page.captureScreenshot', { format: 'png' }, sessionId);
    await writeFile(path, Buffer.from(result.data, 'base64'));
    console.log(`web-bench: screenshot -> ${path}`);
    if (--shotsLeft === 0 && !until) finish('shot');
  }, Number(at) * 1000);
}
const renderer = setTimeout(async () => {
  const { result } = await send('Runtime.evaluate', {
    expression: `(() => { const g = document.createElement('canvas').getContext('webgl2'); const d = g && g.getExtension('WEBGL_debug_renderer_info'); return d ? g.getParameter(d.UNMASKED_RENDERER_WEBGL) : 'n/a'; })()`,
    returnByValue: true,
  }, sessionId);
  console.log(`web-bench: WebGL2 renderer = ${result.result.value}`);
}, 1000);
const timer = setTimeout(() => finish('timeout'), timeout);
const why = await finished;
clearTimeout(timer);
clearTimeout(renderer);
console.log(`web-bench: finished (${why})`);
ws.close();
proc.kill();
server.close();
process.exit(why === 'timeout' && until ? 1 : 0);
