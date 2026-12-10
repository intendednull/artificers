#!/usr/bin/env node
// Drives the trunk build in headless Chromium over the DevTools protocol (no npm packages):
// serves dist/, opens the page with a query, echoes the page console, optionally screenshots,
// and exits when a console line matches --until (or on --timeout).
//
//   node scripts/web-bench.mjs --query 'bench=1' --until 'BENCH DONE' --timeout 240
//   node scripts/web-bench.mjs --query 'churn=low' --shot tests/out/c1-web.png --shot-at 4 --timeout 8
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

const args = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => {
    if (a.startsWith('--')) acc.push([a.slice(2), all[i + 1]?.startsWith('--') || all[i + 1] === undefined ? '1' : all[i + 1]]);
    return acc;
  }, []),
);
const root = join(dirname(fileURLToPath(import.meta.url)), '..', 'dist');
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
  '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
  `--window-size=${w},${h}`, '--no-first-run', '--no-default-browser-check',
  ...(args.uncapped ? ['--disable-gpu-vsync', '--disable-frame-rate-limit'] : []),
  '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
  ...(args.gpu ? ['--enable-gpu', '--use-angle=vulkan', '--enable-features=Vulkan', '--ignore-gpu-blocklist']
              : ['--use-angle=swiftshader', '--enable-unsafe-swiftshader']),
  'about:blank',
];
const proc = spawn(chrome, flags, { stdio: ['ignore', 'ignore', 'pipe'] });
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
    if (until && until.test(text)) finish('until');
  } else if (msg.method === 'Runtime.exceptionThrown') {
    console.log(`[page exception] ${JSON.stringify(msg.params.exceptionDetails.exception?.description ?? msg.params.exceptionDetails.text)}`);
  }
});

const url = `http://127.0.0.1:${port}/index.html?${args.query ?? ''}`;
console.log(`web-bench: ${chrome.split('/').slice(-3).join('/')} ${args.gpu ? 'host GPU' : 'SwiftShader'} ${w}x${h} ${url}`);
await send('Page.navigate', { url }, sessionId);

if (args.shot) {
  setTimeout(async () => {
    const { result } = await send('Page.captureScreenshot', { format: 'png' }, sessionId);
    await writeFile(args.shot, Buffer.from(result.data, 'base64'));
    console.log(`web-bench: screenshot -> ${args.shot}`);
    if (!until) finish('shot');
  }, Number(args['shot-at'] ?? 4) * 1000);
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
