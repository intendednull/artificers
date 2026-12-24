#!/usr/bin/env node
// Browser frame profiler: V8 CPU profile + Chrome trace + in-page rAF/WebGL counters over
// representative Artificers screens (title, Spellcraft, Quick Duel match, Trial Lab chaos, and
// world-only `?bench=1&bench_scene=...` maps). Raw CDP over the Playwright Chromium plumbing,
// no npm dependencies. SwiftShader runs WebGL on the CPU, so absolute GPU/frame times are not
// representative; CPU-side JS/wasm/layout/GC and upload deltas are.
//
//   node scripts/perf-frame.mjs --dist dist --out tests/out/frame.json \
//        --scenarios title,spellcraft,match,trial,bench-storm --secs 4
//
// Each scenario opens a fresh page, settles, then records a V8 sampling profile and a Chrome
// trace for `--secs` while collecting rAF callback/frame-gap and WebGL upload/draw counters.
// `cascade-<where>-<spell>` measures the most expensive spells (`harness::cascade`):
// <where> is `workshop` (the preview of the open spell), `aim` (the aim guide in practice) or `cast`
// (one cast in practice); <spell> is `oil-lake`, `oil-jets`, `oil-balls`, `split-jets`, `rebound`,
// `most-balls`, `chain-fire` or `ball` (a plain one, to compare). `--spell "ball bounce*3 ..."`
// replaces the recipe.
//
//   node scripts/perf-frame.mjs --secs 8 --scenarios cascade-cast-ball,cascade-cast-most-balls
//
// `cascade-still-<spell>` takes pictures instead: from the start of practice on, a clock that this
// script moves by three ticks at a time and fixed random numbers make every run draw the same frames.
// Two builds that draw alike give the same files (`--size 800x360` for a phone):
//
//   node scripts/perf-frame.mjs --dist dist --out tests/out/a/frame.json --scenarios cascade-still-ball
//
// The JSON has per-scenario: raf (frame count, gap/cb percentiles), gl deltas, wasm heap pages,
// cpu_profile (self ms by function, wasm/js grouped) and trace (per-thread exclusive event ms).

import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, readFile, readdir, writeFile } from 'node:fs/promises';
import { readFileSync, readdirSync } from 'node:fs';
import { join, extname, dirname, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { acceptWelcome } from './welcome-e2e.mjs';

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const args = Object.fromEntries(
  process.argv.slice(2).reduce((acc, a, i, all) => {
    if (a.startsWith('--')) acc.push([a.slice(2), all[i + 1]?.startsWith('--') || all[i + 1] === undefined ? '1' : all[i + 1]]);
    return acc;
  }, []),
);
const DIST = resolve(args.dist ?? join(ROOT, 'dist'));
const OUT = resolve(args.out ?? join(ROOT, 'tests/out/frame.json'));
const SECS = Number(args.secs ?? 4);
const SIZE = (args.size ?? '1280x720').split('x').map(Number);
const UNCAP = args.uncapped === '1';
const ONLY = (args.scenarios ?? 'title,spellcraft,match,trial,bench-storm').split(',').map((s) => s.trim()).filter(Boolean);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const INIT_SCRIPT = `
(() => {
  if (window.__PF) return;
  const P = window.__PF = {
    phase: 'boot',
    wasmMem: null,
    raf: [],
    seq: 0,
    gl: { draws: 0, bufData: 0, bufDataBytes: 0, buf144: 0, texSub: 0, texSubBytes: 0, createBuf: 0, deleteBuf: 0, createTex: 0 },
  };
  const hookMem = (inst) => {
    const m = inst?.exports?.memory;
    if (m && m instanceof WebAssembly.Memory) P.wasmMem = m;
  };
  const origInst = WebAssembly.instantiate;
  WebAssembly.instantiate = async function(...a) {
    const r = await origInst.apply(this, a);
    hookMem(r?.instance ?? r);
    return r;
  };
  if (WebAssembly.instantiateStreaming) {
    const origStream = WebAssembly.instantiateStreaming;
    WebAssembly.instantiateStreaming = async function(...a) {
      const r = await origStream.apply(this, a);
      hookMem(r?.instance ?? r);
      return r;
    };
  }
  const realRAF = window.requestAnimationFrame.bind(window);
  // The hand-moved clock of the still pictures. Until \`still()\` the page runs as usual.
  let clock = null, waiting = [];
  const origRAF = (cb) => clock === null
    ? realRAF((ts) => { if (clock === null) cb(ts); else waiting.push(cb); })
    : waiting.push(cb);
  P.still = () => {
    clock = 120000;
    performance.now = () => clock;
    Date.now = () => 1.8e12 + clock;
    let seed = 1;
    const next = () => { seed = (seed * 48271) % 2147483647; return seed; };
    Math.random = () => next() / 2147483647;
    crypto.getRandomValues = (a) => { const b = new Uint8Array(a.buffer, a.byteOffset, a.byteLength); for (let i = 0; i < b.length; i++) b[i] = next(); return a; };
  };
  // \`n\` ticks, three for each frame drawn.
  P.step = (n) => { for (let i = 0; i < n; i += 3) { clock += 50; const now = waiting; waiting = []; for (const cb of now) cb(clock); } };
  let lastEnd = 0;
  window.requestAnimationFrame = function(cb) {
    return origRAF(function(ts) {
      const t0 = performance.now();
      const gap = lastEnd ? t0 - lastEnd : 0;
      const g0 = { ...P.gl };
      const pages0 = P.wasmMem ? (P.wasmMem.buffer.byteLength >>> 16) : 0;
      try {
        return cb(ts);
      } finally {
        const t1 = performance.now();
        lastEnd = t1;
        P.seq++;
        P.raf.push({
          seq: P.seq, phase: P.phase, t: t0, gap, cb: t1 - t0,
          dpg: (P.wasmMem ? (P.wasmMem.buffer.byteLength >>> 16) : 0) - pages0,
          draws: P.gl.draws - g0.draws,
          texSub: P.gl.texSub - g0.texSub,
          texBytes: P.gl.texSubBytes - g0.texSubBytes,
          bufData: P.gl.bufData - g0.bufData,
          bufBytes: P.gl.bufDataBytes - g0.bufDataBytes,
          b144: P.gl.buf144 - g0.buf144,
        });
        if (P.raf.length > 2000) P.raf.shift();
      }
    });
  };
  const glp = WebGL2RenderingContext.prototype;
  const wrap = (name, fn) => {
    const o = glp[name];
    if (o) glp[name] = function(...a) { fn(a); return o.apply(this, a); };
  };
  wrap('createBuffer', () => { P.gl.createBuf++; });
  wrap('deleteBuffer', () => { P.gl.deleteBuf++; });
  wrap('createTexture', () => { P.gl.createTex++; });
  wrap('bufferData', (a) => {
    const d = a[1];
    let bytes = 0;
    if (typeof d === 'number') bytes = d;
    else if (d && d.byteLength !== undefined) bytes = a.length !== undefined && a.length !== null ? a[4] ?? d.byteLength : d.byteLength;
    P.gl.bufData++;
    P.gl.bufDataBytes += bytes;
    if (bytes === 144) P.gl.buf144++;
  });
  wrap('texSubImage2D', (a) => {
    P.gl.texSub++;
    const src = a[8];
    const w = a[4] || 0, h = a[5] || 0;
    P.gl.texSubBytes += src && src.byteLength ? src.byteLength : w * h * 4;
  });
  for (const fn of ['drawElements', 'drawArrays', 'drawElementsInstanced', 'drawArraysInstanced', 'drawRangeElements']) {
    wrap(fn, () => { P.gl.draws++; });
  }
})();
`;

const mime = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css' };
const server = createServer(async (req, res) => {
  const path = join(DIST, decodeURIComponent(new URL(req.url, 'http://x').pathname));
  try {
    const body = await readFile(path.endsWith('/') ? join(path, 'index.html') : path);
    res.writeHead(200, { 'content-type': mime[extname(path)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const origin = `http://127.0.0.1:${server.address().port}`;

async function launchChrome() {
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset (run inside nix develop)');
  const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
  const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
  const profile = join(tmpdir(), `artificers-frame-${process.pid}-${Date.now().toString(36)}`);
  await mkdir(profile, { recursive: true });
  const flags = [
    '--headless=new', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
    `--window-size=${SIZE[0]},${SIZE[1]}`, '--no-first-run', '--no-default-browser-check',
    '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
    '--disable-backgrounding-occluded-windows', '--enable-precise-memory-info',
    ...(UNCAP ? ['--disable-gpu-vsync', '--disable-frame-rate-limit'] : []),
    '--use-angle=swiftshader', '--enable-unsafe-swiftshader', 'about:blank',
  ];
  const proc = spawn(chrome, flags, { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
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
  return { profile, send, on: (fn) => { listeners.push(fn); return () => { const i = listeners.indexOf(fn); if (i >= 0) listeners.splice(i, 1); }; }, close: () => { try { ws.close(); } catch {} kill(); } };
}

// Linux /proc CPU time (10 ms ticks) for the browser process tree, split by Chrome process type.
// Renderer main-thread CPU is immune to other tenants stealing wall time (SwiftShader GPU CPU is
// counted separately and excluded from the client CPU numbers).
function readCpu(profile) {
  const ticks = (statPath) => {
    try {
      const stat = readFileSync(statPath, 'utf8');
      const rest = stat.slice(stat.lastIndexOf(')') + 2).split(' ');
      return (Number(rest[11]) + Number(rest[12])) * 10; // utime + stime, ms (CLK_TCK=100)
    } catch { return 0; }
  };
  const out = { renderer_main: 0, renderer_total: 0, gpu: 0, browser: 0 };
  let pids = [];
  try { pids = readdirSync('/proc').filter((d) => /^\d+$/.test(d)); } catch { return out; }
  for (const pid of pids) {
    let cmd = '';
    try { cmd = readFileSync(`/proc/${pid}/cmdline`, 'utf8'); } catch { continue; }
    if (!cmd.includes(profile)) continue;
    const total = ticks(`/proc/${pid}/stat`);
    if (cmd.includes('--type=renderer')) {
      out.renderer_total += total;
      out.renderer_main += ticks(`/proc/${pid}/task/${pid}/stat`);
    } else if (cmd.includes('--type=gpu-process')) out.gpu += total;
    else out.browser += total;
  }
  return out;
}

class Page {
  constructor(cdp) {
    this.cdp = cdp;
    this.console = [];
  }
  async open() {
    const { browserContextId } = await this.cdp.send('Target.createBrowserContext', {});
    this.browserContextId = browserContextId;
    const { targetId } = await this.cdp.send('Target.createTarget', { url: 'about:blank', browserContextId });
    const { sessionId } = await this.cdp.send('Target.attachToTarget', { targetId, flatten: true });
    this.sid = sessionId;
    await this.cdp.send('Runtime.enable', {}, this.sid);
    await this.cdp.send('Page.enable', {}, this.sid);
    await this.cdp.send('Profiler.enable', {}, this.sid);
    this.targetId = targetId;
    await this.cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: INIT_SCRIPT }, this.sid);
    await this.cdp.send('Emulation.setDeviceMetricsOverride', {
      width: SIZE[0], height: SIZE[1], deviceScaleFactor: 1, mobile: false,
    }, this.sid);
    this.cdp.on((msg) => {
      if (msg.sessionId !== this.sid) return;
      if (msg.method === 'Runtime.consoleAPICalled') {
        const text = msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ');
        this.console.push(text);
      }
    });
  }
  async eval(expression, awaitPromise = true) {
    const r = await this.cdp.send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise }, this.sid);
    if (r.exceptionDetails) throw new Error(`eval: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
    return r.result?.value;
  }
  async goto(query) {
    await this.cdp.send('Page.navigate', { url: `${origin}/index.html?bot_books=fixed&${query}` }, this.sid);
    if (new URLSearchParams(query).has('bench')) return;
    await acceptWelcome({ send: this.cdp.send, evaluate: (e, sid) => this.eval(e), sid: this.sid });
  }
  async click(id) {
    const p = await this.eval(`(() => { const n = window.__artificers_ui.snapshot().nodes[${JSON.stringify(id)}]; if (!n?.bounds) throw new Error('missing ${id}'); return { x: Math.round(n.bounds.x + n.bounds.w / 2), y: Math.round(n.bounds.y + n.bounds.h / 2) }; })()`);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'none', buttons: 0 }, this.sid);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: p.x, y: p.y, button: 'left', buttons: 1, clickCount: 1 }, this.sid);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: p.x, y: p.y, button: 'left', buttons: 0, clickCount: 1 }, this.sid);
  }
  async ui(method, arg) {
    return this.eval(`window.__artificers_ui[${JSON.stringify(method)}](${JSON.stringify(arg)})`);
  }
  async warm(quietMs = 100, minFrames = 20, quietSpanMs = 1000, timeoutMs = 30000) {
    const start = await this.eval('window.__PF ? window.__PF.seq : 0');
    const t0 = Date.now();
    while (Date.now() - t0 < timeoutMs) {
      const r = await this.eval(`(() => { const P = window.__PF; if (!P) return null; const now = performance.now(); const rows = P.raf.filter(x => x.seq > ${start}); const slow = rows.filter(x => x.cb >= ${quietMs}); const lastSlow = slow.length ? slow[slow.length - 1].t : ${start ? '0' : '0'}; return { n: rows.length, sinceSlow: now - lastSlow, afterSlow: slow.length ? rows.filter(x => x.t > lastSlow).length : rows.length, lastSlowAge: rows.length ? (slow.length ? now - lastSlow : now - rows[0].t) : 0 }; })()`);
      if (r && r.afterSlow >= minFrames && r.lastSlowAge >= quietSpanMs) return true;
      await sleep(200);
    }
    process.stderr.write(`  warm timeout (quietMs=${quietMs})\n`);
    return false;
  }
  async waitFor(expr, timeoutMs = 30000) {
    const t0 = Date.now();
    while (Date.now() - t0 < timeoutMs) {
      const ok = await this.eval(`(() => { try { const snap = window.__artificers_ui.snapshot(); return !!(${expr}); } catch { return false; } })()`);
      if (ok) return;
      await sleep(50);
    }
    throw new Error(`waitFor timeout: ${expr}`);
  }
  async castAt(rx, ry, holdMs = 300) {
    const x = Math.round(SIZE[0] * rx), y = Math.round(SIZE[1] * ry);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'none', buttons: 0 }, this.sid);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', buttons: 1, clickCount: 1 }, this.sid);
    await sleep(holdMs);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', buttons: 0, clickCount: 1 }, this.sid);
  }
  async startMatch(btn) {
    await this.waitFor(`snap.active_screen === 'screen.title'`);
    await sleep(400);
    await this.ui('act', { Click: 'station.hub.simulator' });
    await this.waitFor(`snap.nodes?.[${JSON.stringify(btn)}]?.enabled`);
    await this.ui('act', { Click: btn });
    if (btn === 'btn.title.quick_duel') {
      await this.waitFor(`snap.active_screen === 'screen.lobby_room'`);
      await sleep(300);
      const start = await this.eval(`window.__artificers_ui.snapshot().nodes['btn.lobby.start_match']?.enabled`);
      if (!start) await this.ui('act', { Click: 'btn.lobby.toggle_ready' });
      await this.waitFor(`snap.nodes?.['btn.lobby.start_match']?.enabled`);
      await this.ui('act', { Click: 'btn.lobby.start_match' });
    }
    await this.waitFor(`snap.active_screen === 'screen.match_hud'`);
    await sleep(700);
  }
}

const quantile = (a, p) => {
  if (!a.length) return 0;
  const s = [...a].sort((x, y) => x - y);
  return s[Math.min(s.length - 1, Math.floor(p * s.length))];
};
const r3 = (x) => Math.round(x * 1000) / 1000;

function aggregateRaf(rows) {
  if (!rows.length) return { frames: 0 };
  const stat = (k) => {
    const v = rows.map((r) => r[k]);
    return { mean: r3(v.reduce((a, b) => a + b, 0) / v.length), p50: r3(quantile(v, 0.5)), p95: r3(quantile(v, 0.95)), max: r3(Math.max(...v)) };
  };
  return { frames: rows.length, gap_ms: stat('gap'), cb_ms: stat('cb'), draws: stat('draws'), tex_sub: stat('texSub'), tex_bytes: stat('texBytes'), buf_data: stat('bufData'), buf_bytes: stat('bufBytes'), b144: stat('b144'),
    slow: rows.filter((r) => r.cb > 80).slice(0, 20).map((r) => ({ seq: r.seq, t_ms: Math.round(r.t), gap: r3(r.gap), cb: r3(r.cb), draws: r.draws, texSub: r.texSub, bufData: r.bufData })) };
}

function wasmGroup(fn) {
  if (/sim\[|sim::|<sim|Sim>::/.test(fn)) return 'sim';
  if (/client\[|client::/.test(fn)) return 'client';
  if (/(^|[<:; ])(post|juice|sprites|ui_view|play|hub|game|world_render|audio|paint|camera|input|lifecycle|shell|party|anvil|replay|workshop|scene|palette|elements|quad_batch|config|fonts|churn|pointer|fuse|seat_storage|sprite_fix|profile_store)::/.test(fn)) return 'client';
  if (/ui\[|ui::|UiModel|UiSnapshot|UiNode/.test(fn)) return 'ui';
  if (/audio\[|audio::/.test(fn)) return 'audio';
  if (/bevy_|taffy|parley|cosmic|swash|fontique|skrifa|harfrust|accesskit|naga|glam|encase|bytemuck/.test(fn)) return 'bevy';
  if (/wgpu|gles|metal|glow/.test(fn)) return 'wgpu';
  if (/dlmalloc|__rdl|__rustc|hashbrown|alloc\[|core\[|std\[|compiler_builtins/.test(fn)) return 'alloc_std';
  if (/serde_json|postcard|\bron::/.test(fn)) return 'serde';
  return 'other_wasm';
}

function aggregateProfile(profile) {
  const nodes = new Map(profile.nodes.map((n) => [n.id, n]));
  const selfUs = new Map();
  for (let i = 0; i < profile.samples.length; i++) {
    const id = profile.samples[i];
    const dt = profile.timeDeltas?.[i] ?? 0;
    selfUs.set(id, (selfUs.get(id) ?? 0) + Math.max(0, dt));
  }
  const byKey = new Map();
  let total = 0;
  for (const [id, us] of selfUs) {
    const n = nodes.get(id);
    if (!n) continue;
    const cf = n.callFrame;
    const url = cf.url || '';
    const fn = cf.functionName || '(anonymous)';
    const kind = (url.startsWith('wasm:') || url.includes('.wasm')) ? 'wasm'
      : url.endsWith('.js') ? 'js'
      : (fn === '(idle)' || fn === '(program)') ? 'idle'
      : (!url && /^(colorMask|bindTexture|vertexAttribPointer|framebufferTexture2D|bufferSubData|flush|drawElements|drawArrays|createBuffer|deleteBuffer|createTexture|texSubImage2D|bufferData|useProgram|uniform|enable|disable|viewport|scissor|clear|blendFunc|activeTexture|bindBuffer|bindFramebuffer|createProgram|linkProgram|shaderSource|compileShader|getProgramParameter|getShaderParameter|getUniformLocation|uniformMatrix4fv|uniform1i|uniform2f|uniform3f|uniform4f|pixelStorei|texParameteri|texImage2D|readPixels|finish|beginQuery|endQuery|deleteTexture|deleteFramebuffer|createFramebuffer|bindVertexArray|vertexAttribDivisor|drawElementsInstanced|drawArraysInstanced|drawRangeElements|clearBufferfv|depthMask|stencilOpSeparate|samplerParameteri|fenceSync|getSyncParameter)$/.test(fn)) ? 'webapi'
      : 'other';
    const group = kind === 'wasm' ? wasmGroup(fn) : kind;
    const key = `${fn} @ ${url.split('/').pop() || url}`;
    const cur = byKey.get(key) ?? { key, fn, url, kind, group, self_ms: 0, hits: 0 };
    cur.self_ms += us / 1000;
    cur.hits += 1;
    byKey.set(key, cur);
    total += us;
  }
  const rows = [...byKey.values()].map((r) => ({ ...r, self_ms: r3(r.self_ms) })).sort((a, b) => b.self_ms - a.self_ms);
  const groups = { wasm: 0, js: 0, webapi: 0, idle: 0, other: 0 };
  const wasm_groups = {};
  for (const r of rows) {
    groups[r.kind] += r.self_ms;
    if (r.kind === 'wasm') wasm_groups[r.group] = r3((wasm_groups[r.group] ?? 0) + r.self_ms);
  }
  return { total_ms: r3(total / 1000), groups: Object.fromEntries(Object.entries(groups).map(([k, v]) => [k, r3(v)])), wasm_groups, top: rows.slice(0, 160) };
}

function aggregateTrace(events) {
  const byThread = new Map();
  for (const e of events) {
    if (e.ph !== 'X' || typeof e.dur !== 'number') continue;
    const key = `${e.pid}:${e.tid}`;
    if (!byThread.has(key)) byThread.set(key, []);
    byThread.get(key).push({ ts: e.ts, dur: e.dur, name: e.name, cat: e.cat || '' });
  }
  const threads = [];
  for (const [key, evs] of byThread) {
    evs.sort((a, b) => a.ts - b.ts || b.dur - a.dur);
    const exclusive = new Map();
    const totals = new Map();
    const st = [];
    for (const e of evs) {
      while (st.length && e.ts >= st[st.length - 1].end) {
        const n = st.pop();
        exclusive.set(n.name, (exclusive.get(n.name) ?? 0) + Math.max(0, n.self));
        totals.set(n.name, (totals.get(n.name) ?? 0) + n.dur / 1000);
      }
      if (st.length) {
        const p = st[st.length - 1];
        const overlap = Math.min(p.end, e.ts + e.dur) - e.ts;
        if (overlap > 0) p.self -= overlap / 1000;
      }
      st.push({ ts: e.ts, end: e.ts + e.dur, dur: e.dur, name: e.name, self: e.dur / 1000 });
    }
    while (st.length) {
      const n = st.pop();
      exclusive.set(n.name, (exclusive.get(n.name) ?? 0) + Math.max(0, n.self));
      totals.set(n.name, (totals.get(n.name) ?? 0) + n.dur / 1000);
    }
    const totalMs = [...exclusive.values()].reduce((a, b) => a + b, 0);
    const top = [...exclusive.entries()].map(([name, ms]) => ({ name, self_ms: r3(ms), total_ms: r3(totals.get(name) ?? ms) })).sort((a, b) => b.self_ms - a.self_ms).slice(0, 25);
    threads.push({ thread: key, events: evs.length, total_ms: r3(totalMs), top });
  }
  threads.sort((a, b) => b.total_ms - a.total_ms);
  return threads.slice(0, 8);
}

async function stabilize(cdp, page, secs = 1.2) {
  // Let one-time SwiftShader pipeline compiles triggered by tracing/profiling or a new screen
  // finish before the measured window.
  const off = cdp.on(() => {});
  await cdp.send('Tracing.start', { categories: 'devtools.timeline,v8.execute,blink.user_timing,disabled-by-default-devtools.timeline.frame,v8.gc', transferMode: 'ReportEvents' });
  await cdp.send('Profiler.setSamplingInterval', { interval: 200 }, page.sid);
  await cdp.send('Profiler.start', {}, page.sid);
  await sleep(secs * 1000);
  await cdp.send('Profiler.stop', {}, page.sid);
  await cdp.send('Tracing.end', {});
  await sleep(100);
  off();
}

async function record(cdp, page, secs) {
  const cpu0 = readCpu(cdp.profile);
  const before = await page.eval(`({ seq: window.__PF.seq, gl: { ...window.__PF.gl }, pages: window.__PF.wasmMem ? window.__PF.wasmMem.buffer.byteLength >>> 16 : 0 })`);
  if (args['no-profile']) {
    await sleep(secs * 1000);
    const after = await page.eval(`(() => { const P = window.__PF; return { seq: P.seq, gl: { ...P.gl }, pages: P.wasmMem ? P.wasmMem.buffer.byteLength >>> 16 : 0, raf: P.raf.filter(r => r.seq > ${before.seq}) }; })()`);
    const cpu1 = readCpu(cdp.profile);
    const cpu_ms = {}; for (const k of Object.keys(cpu0)) cpu_ms[k] = Math.max(0, cpu1[k] - cpu0[k]);
    const gl = {}; for (const k of Object.keys(before.gl)) gl[k] = after.gl[k] - before.gl[k];
    return { secs, cpu_ms, cpu_main_ms_per_frame: r3(cpu_ms.renderer_main / Math.max(1, after.seq - before.seq)), frames: after.seq - before.seq, wasm_pages_before: before.pages, wasm_pages_after: after.pages, wasm_mib_after: r3(after.pages / 16), gl_delta: gl, raf: aggregateRaf(after.raf), cpu_profile: { total_ms: 0, groups: {}, top: [] }, trace_threads: [], trace_event_count: 0 };
  }
  const traceEvents = [];
  const onTrace = (msg) => {
    if (msg.method === 'Tracing.dataCollected') for (const e of msg.params.value) traceEvents.push(e);
    if (msg.method === 'Tracing.tracingComplete') traceDone();
  };
  const offTrace = cdp.on(onTrace);
  let traceDone;
  const done = new Promise((r) => (traceDone = r));
  await cdp.send('Tracing.start', {
    categories: 'devtools.timeline,v8.execute,blink.user_timing,disabled-by-default-devtools.timeline.frame,v8.gc',
    transferMode: 'ReportEvents',
  }, page.sid);
  await cdp.send('Profiler.setSamplingInterval', { interval: 200 }, page.sid);
  await cdp.send('Profiler.start', {}, page.sid);
  await sleep(secs * 1000);
  const { profile } = await cdp.send('Profiler.stop', {}, page.sid);
  await cdp.send('Tracing.end', {}, page.sid);
  const completed = await Promise.race([done.then(() => true), sleep(5000).then(() => false)]);
  offTrace();
  const after = await page.eval(`(() => {
    const P = window.__PF;
    return {
      seq: P.seq, gl: { ...P.gl }, pages: P.wasmMem ? P.wasmMem.buffer.byteLength >>> 16 : 0,
      raf: P.raf.filter(r => r.seq > ${before.seq}),
      consoleTail: [],
    };
  })()`);
  const cpu1 = readCpu(cdp.profile);
  const cpu_ms = {};
  for (const k of Object.keys(cpu0)) cpu_ms[k] = Math.max(0, cpu1[k] - cpu0[k]);
  const gl = {};
  for (const k of Object.keys(before.gl)) gl[k] = after.gl[k] - before.gl[k];
  return {
    secs,
    cpu_ms,
    cpu_main_ms_per_frame: r3(cpu_ms.renderer_main / Math.max(1, after.seq - before.seq)),
    frames: after.seq - before.seq,
    wasm_pages_before: before.pages,
    wasm_pages_after: after.pages,
    wasm_mib_after: r3(after.pages / 16),
    gl_delta: gl,
    raf: aggregateRaf(after.raf),
    cpu_profile: aggregateProfile(profile),
    trace_threads: aggregateTrace(traceEvents),
    trace_event_count: traceEvents.length,
    trace_completed: completed,
  };
}

// The spells of `harness::cascade::WORST`; its test compares them. `bounce*3` is three Bounces.
const CASCADES = {
  'oil-lake': 'ball bounce*3 on_bounce ball bounce*3 on_bounce ball explosive*2 bounce*3 on_bounce ball bounce*3 on_bounce range_up*4 ball bounce*3 on_bounce ball bounce*3 on_bounce liquid:Oil range_up size_up range_up*4 split range_up*10',
  'oil-jets': 'ball range_up size_up bounce*3 on_bounce ball bounce*3 on_bounce ball explosive bounce*3 on_bounce ball bounce range_up bounce*2 on_bounce bounce*2 ball bounce on_bounce ball bounce*3 on_bounce liquid:Oil explosive range_up duration_up range_up*14',
  'oil-balls': 'ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball bounce*3 on_bounce ball element:Oil explosive trail split size_up*3',
  'split-jets': 'ball bounce*3 on_bounce ball bounce*4 on_bounce ball bounce*3 on_bounce ball bounce*4 on_bounce ball bounce*3 explosive*2 bounce on_bounce liquid:Oil explosive split*4 range_up*6 explosive range_up*17',
  'rebound': 'ball range_up*2 shatter bounce*4 trail duration_up*2 transmute:Oil*6 duration_up trail*2 bounce power_up repulsion bounce*3 explosive size_up element:Brimstone*3 element:Acid size_up*3 split_ring range_up size_up*3 range_up*2 size_up*2 split size_up split_ring size_up*4 on_bounce split_ring*4 trail explosive',
  'most-balls': 'ball bounce*3 split_ring on_bounce ball bounce*3 split_ring on_bounce ball bounce*3 split_ring on_bounce ball bounce*3 split_ring on_bounce ball split_ring*20',
  'chain-fire': 'ball bounce*3 split on_bounce ball bounce*3 split on_bounce ball bounce*3 split on_bounce ball bounce*3 split on_bounce ball element:Oil explosive trail split*13',
  ball: 'ball',
};
const writtenOut = (short) => short.split(' ').flatMap((word) => { const [rune, n] = word.split('*'); return Array(Number(n ?? 1)).fill(rune); }).join(' ');

/** Opens a spell from its link, puts it on the first shortcut and goes as far as `where`. */
async function openCascade(page, where, spell) {
  if (!args.spell && !CASCADES[spell]) throw new Error(`unknown cascade ${spell}`);
  const recipe = writtenOut(args.spell ?? CASCADES[spell]);
  await page.goto('');
  await page.waitFor(`snap.active_screen === 'screen.title' && snap.nodes['station.hub.crafting']?.bounds`);
  await sleep(800);
  await page.eval(`location.hash = '#spell=1.${recipe.replaceAll(':', '-').split(' ').join('.')}'`);
  await page.waitFor(`snap.nodes['btn.combo.use']?.enabled`);
  await page.ui('act', { Click: 'btn.combo.use' });
  await page.waitFor(`snap.active_screen === 'screen.spellcraft' && snap.nodes['slot.craft.rune.0']`);
  await sleep(300);
  // The spell takes the whole book, so the other shortcuts go.
  for (let n = 0; n < 7; n++) {
    const tab = `tab.craft.spell.${n}`;
    if (await page.eval(`window.__artificers_ui.snapshot().nodes['${tab}'].selected`) && !openCascade.own) { openCascade.own = tab; continue; }
    await page.ui('act', { Click: tab });
    await sleep(60);
    if (await page.eval(`!!window.__artificers_ui.snapshot().nodes['btn.craft.clear_spell']?.enabled`)) await page.ui('act', { Click: 'btn.craft.clear_spell' });
    await sleep(60);
  }
  await page.ui('act', { Click: openCascade.own });
  await page.waitFor(`snap.nodes['btn.craft.save_back']?.enabled`);
  await sleep(300);
  const have = await page.eval(`window.__artificers_ui.snapshot().nodes['meter.craft.spell_budget']?.value`);
  process.stderr.write(`  ${spell}: ${have}\n`);
  if (where === 'workshop') return;
  await page.ui('act', { Click: 'btn.craft.save_back' });
  await page.startMatch('btn.title.sandbox');
  await page.waitFor(`snap.nodes?.['hud.phase']?.value === 'sandbox'`);
  await sleep(1500);
}

/** One cast in practice, photographed at fixed ticks. Every wait counts ticks, not seconds. */
async function stills(page, spell) {
  await openCascade(page, 'workshop', spell);
  await page.ui('act', { Click: 'btn.craft.save_back' });
  await page.waitFor(`snap.active_screen === 'screen.title'`);
  await sleep(1500);
  await page.eval('window.__PF.still()');
  await sleep(200);
  const step = (n) => page.eval(`window.__PF.step(${n})`);
  const until = async (expr) => {
    for (let i = 0; i < 1200; i++) {
      await step(3);
      if (await page.eval(`(() => { const snap = window.__artificers_ui.snapshot(); return !!(${expr}); })()`)) return;
    }
    throw new Error(`still: never ${expr}`);
  };
  await page.ui('act', { Click: 'station.hub.simulator' });
  await until(`snap.nodes?.['btn.title.sandbox']?.enabled`);
  await page.ui('act', { Click: 'btn.title.sandbox' });
  await until(`snap.nodes?.['hud.phase']?.value === 'sandbox'`);
  await step(120);
  const mouse = (type, buttons) => page.cdp.send('Input.dispatchMouseEvent', { type, x: Math.round(SIZE[0] * 0.5), y: Math.round(SIZE[1] * 0.3), button: buttons || type === 'mouseReleased' ? 'left' : 'none', buttons, clickCount: type === 'mouseMoved' ? 0 : 1 }, page.sid);
  await mouse('mouseMoved', 0);
  await step(6);
  await mouse('mousePressed', 1);
  await step(42);
  await mouse('mouseReleased', 0);
  const files = [];
  let at = 0;
  for (const frame of (args.frames ?? '21,45,81,120,180,300').split(',').map(Number)) {
    await step(frame - at);
    at = frame;
    await sleep(400);
    const { data } = await page.cdp.send('Page.captureScreenshot', { format: 'png' }, page.sid);
    const file = join(dirname(OUT), `${spell}-${SIZE.join('x')}-${String(frame).padStart(3, '0')}.png`);
    await writeFile(file, Buffer.from(data, 'base64'));
    files.push(file);
  }
  return files;
}

async function runScenario(cdp, name) {
  const page = new Page(cdp);
  await page.open();
  try {
    if (name === 'title') {
      await page.goto('');
      await page.waitFor(`snap.active_screen === 'screen.title' && snap.nodes['station.hub.simulator']?.bounds`);
      await sleep(800);
      await page.warm(200, 20, 1000);
    } else if (name === 'spellcraft') {
      await page.goto('');
      await page.waitFor(`snap.active_screen === 'screen.title' && snap.nodes['station.hub.crafting']?.bounds`);
      await sleep(800);
      await page.warm(200, 20, 1000);
      await page.ui('act', { Click: 'station.hub.crafting' });
      await page.waitFor(`snap.active_screen === 'screen.spellcraft'`);
      await sleep(500);
      await page.warm(200, 20, 1000);
    } else if (name === 'match' || name === 'trial' || name === 'chaos') {
      await page.goto('');
      await page.startMatch(name === 'trial' || name === 'chaos' ? 'btn.title.sandbox' : 'btn.title.quick_duel');
      if (name === 'trial' || name === 'chaos') {
        await page.waitFor(`snap.nodes?.['hud.phase']?.value === 'sandbox'`);
      }
      await sleep(500);
      await page.warm(200, 20, 1000);
    } else if (name.startsWith('bench-')) {
      const scene = name.slice('bench-'.length);
      await page.goto(`bench=1&bench_scene=${encodeURIComponent(scene)}&secs=30`);
      await sleep(1200);
      await page.warm(400, 20, 1000, 20000);
    } else if (name.startsWith('cascade-still-')) {
      return { stills: await stills(page, name.slice('cascade-still-'.length)) };
    } else if (name.startsWith('cascade-')) {
      const [, where, spell] = name.match(/^cascade-(workshop|aim|cast)-(.+)$/) ?? [];
      if (!where) throw new Error(`unknown scenario ${name}`);
      await openCascade(page, where, spell);
      if (where === 'aim') await page.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: Math.round(SIZE[0] * 0.5), y: Math.round(SIZE[1] * 0.3), button: 'none', buttons: 0 }, page.sid);
    } else {
      throw new Error(`unknown scenario ${name}`);
    }
    let castWork = null;
    if (name.startsWith('cascade-cast-')) castWork = page.castAt(0.5, 0.3, 700);
    if (name.startsWith('cascade-aim-')) {
      // The guide is worked out again whenever the aim moves.
      castWork = (async () => {
        for (let t = 0; t < SECS * 1000; t += 50) {
          await page.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: Math.round(SIZE[0] * (0.5 + 0.1 * Math.sin(t / 300))), y: Math.round(SIZE[1] * 0.3), button: 'none', buttons: 0 }, page.sid);
          await sleep(50);
        }
      })();
    }
    if (name === 'chaos') {
      // Cast Hellfire Deluge then Powder Keg Barrage while the trace runs.
      const shots = [
        ['btn.hud.spell.5', 0.62, 0.36, 300],
        ['btn.hud.spell.6', 0.58, 0.38, 300],
      ];
      castWork = (async () => {
        for (const [btn, rx, ry, hold] of shots) {
          await page.ui('act', { Click: btn });
          await page.castAt(rx, ry, hold);
          await sleep(900);
        }
      })();
    }
    const result = await record(cdp, page, SECS);
    if (castWork) await castWork.catch(() => {});
    return result;
  } finally {
    try { await cdp.send('Target.closeTarget', { targetId: page.targetId }, ''); } catch {}
    try { await cdp.send('Target.disposeBrowserContext', { browserContextId: page.browserContextId }, ''); } catch {}
  }
}

await mkdir(dirname(OUT), { recursive: true });
const out = { schema: 'artificers.frame.v1', timestamp: new Date().toISOString(), uncapped: UNCAP, size: SIZE, scenarios: {} };
try {
  for (const name of ONLY) {
    process.stderr.write(`[perf-frame] ${name} (${SECS}s)…\n`);
    const cdp = await launchChrome();
    try {
      out.scenarios[name] = await runScenario(cdp, name);
    } finally {
      cdp.close();
    }
    await writeFile(OUT, JSON.stringify(out, null, 2));
    const s = out.scenarios[name];
    if (s.stills) { process.stderr.write(`  ${s.stills.length} pictures\n`); continue; }
    process.stderr.write(`  frames=${s.frames} cpu_main=${s.cpu_ms?.renderer_main}ms (${s.cpu_main_ms_per_frame}ms/fr) gpu_cpu=${s.cpu_ms?.gpu}ms rAF cb p50=${s.raf.cb_ms?.p50}ms gap p50=${s.raf.gap_ms?.p50}ms profile=${s.cpu_profile.total_ms}ms wasm=${s.cpu_profile.groups.wasm}ms js=${s.cpu_profile.groups.js}ms trace=${s.trace_event_count} events\n`);
  }
} finally {
  server.close();
}
process.exit(0);
