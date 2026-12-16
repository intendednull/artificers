#!/usr/bin/env node
// Cold-load timeline for the browser client: download, WASM compile/instantiate, first frame and
// interactive title. Raw CDP over the Playwright Chromium plumbing (no npm deps). Each run opens a
// fresh browser context with cache disabled and no-store responses; if a sibling `.br` exists it
// is served with `Content-Encoding: br` (as the relay does), otherwise the raw file is served.
//
//   nix develop --command node scripts/perf-load.mjs --dist dist --runs 3 \
//        --throttle-kbps 0 --out tests/out/load.json
//
// Reports per run: nav/dom/load, JS/WASM transfer bytes and response times (Resource Timing),
// WASM instantiateStreaming duration (streaming compile + instantiate), first rAF after WASM,
// UI title ready (window.__artificers_ui title snapshot), plus console errors/exceptions.
// `--throttle-kbps N` emulates a N kbps link (latency 40 ms) via CDP Network.emulateNetworkConditions.

import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, readFile, readdir, stat, writeFile } from 'node:fs/promises';
import { existsSync } from 'node:fs';
import { join, extname, dirname, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const args = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => {
    if (a.startsWith('--')) acc.push([a.slice(2), all[i + 1]?.startsWith('--') || all[i + 1] === undefined ? '1' : all[i + 1]]);
    return acc;
  }, []),
);
const DIST = resolve(args.dist ?? join(ROOT, 'dist'));
const OUT = resolve(args.out ?? join(ROOT, 'tests/out/load.json'));
const RUNS = Number(args.runs ?? 3);
const THROTTLE = Number(args['throttle-kbps'] ?? 0);
const TIMEOUT = Number(args.timeout ?? 60) * 1000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const INIT = `
(() => {
  const L = window.__LOAD = {
    wasm: [], raf: [], errors: [], firstRaf: null, firstRafAfterWasm: null,
  };
  const origRAF = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = function(cb) {
    return origRAF(function(ts) {
      const now = performance.now();
      if (L.firstRaf === null) L.firstRaf = now;
      if (L.firstRafAfterWasm === null && L.wasm.some((w) => w.t1 !== null)) L.firstRafAfterWasm = now;
      L.raf.push(now);
      if (L.raf.length > 200) L.raf.shift();
      return cb(ts);
    });
  };
  for (const name of ['instantiateStreaming', 'instantiate', 'compileStreaming', 'compile']) {
    const orig = WebAssembly[name];
    if (!orig) continue;
    WebAssembly[name] = function(...a) {
      const t0 = performance.now();
      const rec = { fn: name, t0, t1: null, error: null };
      L.wasm.push(rec);
      let r;
      try { r = orig.apply(this, a); } catch (e) { rec.t1 = performance.now(); rec.error = String(e); throw e; }
      if (r && typeof r.then === 'function') {
        return r.then((v) => { rec.t1 = performance.now(); return v; }, (e) => {
          rec.t1 = performance.now(); rec.error = String(e); throw e;
        });
      }
      rec.t1 = performance.now();
      return r;
    };
  }
  window.addEventListener('error', (e) => {
    L.errors.push(String((e && (e.message || e.error)) || 'window.error').slice(0, 300));
  });
  window.addEventListener('unhandledrejection', (e) => {
    L.errors.push(String((e && e.reason) || 'unhandledrejection').slice(0, 300));
  });
})();
`;

const mime = {
  '.html': 'text/html; charset=utf-8', '.js': 'text/javascript', '.wasm': 'application/wasm',
  '.css': 'text/css', '.json': 'application/json', '.ttf': 'font/ttf', '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon', '.opus': 'audio/ogg', '.m4a': 'audio/mp4', '.png': 'image/png',
};
const server = createServer(async (req, res) => {
  const pathname = decodeURIComponent(new URL(req.url, 'http://x').pathname);
  const path = join(DIST, pathname === '/' ? 'index.html' : pathname);
  try {
    let body = await readFile(path);
    const enc = (req.headers['accept-encoding'] ?? '').includes('br') && existsSync(`${path}.br`);
    if (enc) body = await readFile(`${path}.br`);
    res.writeHead(200, {
      'content-type': mime[extname(path)] ?? 'application/octet-stream',
      'cache-control': 'no-store',
      ...(enc ? { 'content-encoding': 'br' } : {}),
      'content-length': body.length,
    });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const origin = `http://127.0.0.1:${server.address().port}`;

async function launch() {
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset (run inside nix develop)');
  const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
  const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
  const profile = join(tmpdir(), `artificers-load-${process.pid}-${Date.now().toString(36)}`);
  await mkdir(profile, { recursive: true });
  const proc = spawn(chrome, [
    '--headless=new', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
    '--window-size=1280,720', '--no-first-run', '--no-default-browser-check',
    '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
    '--use-angle=swiftshader', '--enable-unsafe-swiftshader', 'about:blank',
  ], { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
  const kill = () => { try { process.kill(-proc.pid, 'SIGKILL'); } catch {} };
  process.on('exit', kill);
  for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(sig, () => { kill(); process.exit(128); });
  const wsUrl = await new Promise((res, rej) => {
    let buf = '';
    proc.stderr.on('data', (d) => {
      buf += d;
      const m = buf.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) res(m[1]);
    });
    proc.on('exit', () => rej(new Error(`chrome exited:\n${buf}`)));
  });
  const ws = new WebSocket(wsUrl);
  await new Promise((r, j) => { ws.addEventListener('open', r); ws.addEventListener('error', j); });
  let nextId = 1;
  const pending = new Map();
  const listeners = [];
  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
    else for (const l of listeners) l(msg);
  });
  const send = (method, params = {}, sid = '', timeoutMs = 60000) =>
    new Promise((res, rej) => {
      const id = nextId++;
      const timer = setTimeout(() => { pending.delete(id); rej(new Error(`CDP ${method} timed out`)); }, timeoutMs);
      pending.set(id, (m) => {
        clearTimeout(timer);
        if (m.error) rej(new Error(`${method}: ${m.error.message}`));
        else res(m.result);
      });
      ws.send(JSON.stringify({ id, method, params, ...(sid ? { sessionId: sid } : {}) }));
    });
  return { send, on: (fn) => { listeners.push(fn); return () => { const i = listeners.indexOf(fn); if (i >= 0) listeners.splice(i, 1); }; }, close: () => { try { ws.close(); } catch {} kill(); } };
}

async function runOnce(cdp) {
  const { browserContextId } = await cdp.send('Target.createBrowserContext', {});
  const { targetId } = await cdp.send('Target.createTarget', { url: 'about:blank', browserContextId });
  const { sessionId: sid } = await cdp.send('Target.attachToTarget', { targetId, flatten: true });
  await cdp.send('Runtime.enable', {}, sid);
  await cdp.send('Page.enable', {}, sid);
  await cdp.send('Network.enable', {}, sid);
  await cdp.send('Network.setCacheDisabled', { cacheDisabled: true }, sid);
  if (THROTTLE > 0) {
    const bps = THROTTLE * 1000 / 8;
    await cdp.send('Network.emulateNetworkConditions', {
      offline: false, latency: 40, downloadThroughput: bps, uploadThroughput: bps,
    }, sid);
  }
  await cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: INIT }, sid);
  const consoleErrors = [];
  const off = cdp.on((msg) => {
    if (msg.sessionId !== sid) return;
    if (msg.method === 'Runtime.exceptionThrown') {
      consoleErrors.push(String(msg.params.exceptionDetails?.exception?.description ?? msg.params.exceptionDetails?.text ?? '').slice(0, 300));
    } else if (msg.method === 'Runtime.consoleAPICalled' && msg.params.type === 'error') {
      consoleErrors.push(msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').slice(0, 300));
    }
  });
  const t0 = Date.now();
  await cdp.send('Page.navigate', { url: `${origin}/index.html` }, sid);
  const evalValue = async (expr) => {
    const r = await cdp.send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true }, sid);
    return r.result?.value;
  };
  let ready = false;
  let readyMs = null;
  const deadline = Date.now() + TIMEOUT;
  while (Date.now() < deadline) {
    const ok = await evalValue(`(() => {
      try {
        if (!window.__artificers_ui) return false;
        const s = window.__artificers_ui.snapshot();
        return s.active_screen === 'screen.title'
          && !!(s.nodes['btn.welcome.guest']?.bounds || s.nodes['station.hub.simulator']?.bounds);
      } catch { return false; }
    })()`);
    if (ok) { ready = true; readyMs = Date.now() - t0; break; }
    const crashed = await evalValue(`(window.__LOAD && window.__LOAD.errors.length) || 0`);
    if (crashed) break;
    await sleep(25);
  }
  await sleep(250);
  const data = await evalValue(`(() => {
    const L = window.__LOAD || {};
    const nav = performance.getEntriesByType('navigation')[0] || {};
    const res = performance.getEntriesByType('resource').map((r) => ({
      name: r.name.split('/').pop(), type: r.initiatorType, transfer: r.transferSize, encoded: r.encodedBodySize,
      decoded: r.decodedBodySize, start: r.startTime, responseEnd: r.responseEnd, duration: r.duration,
    }));
    return {
      now: performance.now(), nav: { domContentLoaded: nav.domContentLoadedEventEnd, load: nav.loadEventEnd, responseEnd: nav.responseEnd },
      wasm: L.wasm || [], firstRaf: L.firstRaf, firstRafAfterWasm: L.firstRafAfterWasm,
      rafCount: (L.raf || []).length, errors: L.errors || [], resources: res,
    };
  })()`);
  off();
  try { await cdp.send('Target.closeTarget', { targetId }, ''); } catch {}
  try { await cdp.send('Target.disposeBrowserContext', { browserContextId }, ''); } catch {}
  const wasmCalls = data.wasm.filter((w) => w.t1 !== null);
  const compileMs = wasmCalls.reduce((a, w) => a + (w.t1 - w.t0), 0);
  const wasmRes = data.resources.find((r) => r.name.endsWith('.wasm')) ?? {};
  const jsRes = data.resources.filter((r) => r.name.endsWith('.js'));
  const firstAfter = data.firstRafAfterWasm ?? null;
  return {
    ok: ready && consoleErrors.length === 0 && (data.errors ?? []).length === 0,
    ready_ms: readyMs,
    dom_content_loaded_ms: data.nav?.domContentLoaded ?? null,
    load_event_ms: data.nav?.load ?? null,
    wasm_calls: wasmCalls.map((w) => ({ fn: w.fn, ms: +(w.t1 - w.t0).toFixed(2) })),
    wasm_compile_instantiate_ms: +compileMs.toFixed(2),
    wasm_resource: wasmRes,
    js_bytes: jsRes.reduce((a, r) => a + (r.transfer || 0), 0),
    js_count: jsRes.length,
    first_raf_ms: data.firstRaf == null ? null : +data.firstRaf.toFixed(1),
    first_raf_after_wasm_ms: firstAfter == null ? null : +firstAfter.toFixed(1),
    console_errors: [...consoleErrors, ...(data.errors ?? [])].slice(0, 5),
  };
}

await mkdir(dirname(OUT), { recursive: true });
const cdp = await launch();
const out = {
  schema: 'artificers.load.v1', timestamp: new Date().toISOString(), dist: DIST,
  throttle_kbps: THROTTLE, runs: [],
};
try {
  for (let i = 0; i < RUNS; i++) {
    process.stderr.write(`[perf-load] run ${i + 1}/${RUNS} throttle=${THROTTLE}kbps…\n`);
    const r = await runOnce(cdp);
    out.runs.push(r);
    process.stderr.write(`  ok=${r.ok} ready=${r.ready_ms}ms wasm_ci=${r.wasm_compile_instantiate_ms}ms wasm_transfer=${r.wasm_resource?.transfer ?? '?'}B first_raf_after_wasm=${r.first_raf_after_wasm_ms}ms errors=${r.console_errors.length}\n`);
  }
} finally {
  cdp.close();
  server.close();
}
const median = (xs) => {
  const s = xs.filter((x) => typeof x === 'number' && Number.isFinite(x)).sort((a, b) => a - b);
  return s.length ? s[Math.floor((s.length - 1) / 2)] : null;
};
out.medians = {
  ready_ms: median(out.runs.map((r) => r.ready_ms)),
  wasm_compile_instantiate_ms: median(out.runs.map((r) => r.wasm_compile_instantiate_ms)),
  wasm_transfer_bytes: median(out.runs.map((r) => r.wasm_resource?.transfer)),
  wasm_decoded_bytes: median(out.runs.map((r) => r.wasm_resource?.decoded)),
  first_raf_after_wasm_ms: median(out.runs.map((r) => r.first_raf_after_wasm_ms)),
  dom_content_loaded_ms: median(out.runs.map((r) => r.dom_content_loaded_ms)),
  load_event_ms: median(out.runs.map((r) => r.load_event_ms)),
};
await writeFile(OUT, JSON.stringify(out, null, 2));
console.log(JSON.stringify(out.medians));
process.exit(0);
