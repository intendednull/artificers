#!/usr/bin/env node
// Chaos perf profile (perf pass 2026-12-14, docs/perf/2026-12-14-playtest-perf.md): drives
// Quick Duel then Trial Lab Ultimates (Hellfire Deluge, Powder Keg Barrage, both again) in headless
// Chromium over raw CDP (no npm deps) and records per checkpoint: WASM heap pages, WebGL buffer
// creates / 144-byte uniform uploads / draw calls, rAF callback CPU and frame gaps (chaos p50/p95),
// audio costs, a mid-Hellfire screenshot, and the in-game perf report when the build has one.
// Derived from the cycle-2 QA deep profiler (QA-WasmMemory-DeepDive).
//
//   node scripts/web-bench.mjs ...   # or any static server for dist/, then:
//   TARGET_ORIGIN=http://127.0.0.1:8201 LABEL=main REPS=2 OUT_DIR=tests/out/perf node scripts/perf-chaos.mjs
//   QUERIES='?perf=1,?perf=1&juice=0'   one run per query;  UI=1 adds the desktop UI transition check
//
//   VOLLEYS=1 adds a fixed-tick Trial Lab comparison. VOLLEYS=only skips the free-running pass.
// Compare builds on the same host, back to back: SwiftShader frame times are only good as deltas.

import { spawn } from 'node:child_process';
import { mkdir, readdir, writeFile } from 'node:fs/promises';
import { rmSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { tmpdir } from 'node:os';
import { acceptWelcome } from './welcome-e2e.mjs';

const ORIGIN = (process.env.TARGET_ORIGIN || 'https://artificers.fly.dev').replace(/\/+$/, '');
const OUT_DIR = resolve(process.env.OUT_DIR || 'tests/out/perf');
const OUT_PATH = join(OUT_DIR, process.env.OUT_NAME || 'prof.json');
const UI_BRIDGE = '__artificers_ui';
const GAME_BRIDGE = '__artificers_game';
const AUDIO_BRIDGE = '__artificers_audio';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const log = (msg) => console.log(`[prof2 ${new Date().toISOString().slice(11, 23)}] ${msg}`);

const INIT_SCRIPT = `
(() => {
  if (window.__p2_installed) return;
  window.__p2_installed = true;

  const P = window.__P2 = {
    phase: 'boot',
    wasmMem: null,
    lastPages: 0,
    memGrowth: [],
    gl: {
      createBuf: 0,
      deleteBuf: 0,
      bufDataCalls: 0,
      bufData144: 0,
      draws: 0,
      bufDataBytes: 0,
      createTex: 0,
      texSubCalls: 0,
      texSubBytes: 0,
      texSubEvents: [],
    },
    audio: {
      activeDecodes: 0,
      decodeCalls: [],
      slowCalls: [],
      createBuf: [],
      counts: { waveShaper: 0, biquad: 0, osc: 0, bufSrc: 0 },
    },
    raf: [],
    rafSeq: 0,
    checkMem(where) {
      if (!P.wasmMem) return;
      const pages = P.wasmMem.buffer.byteLength >>> 16;
      if (pages > P.lastPages) {
        P.memGrowth.push({
          t: +performance.now().toFixed(1),
          phase: P.phase,
          where,
          prev: P.lastPages,
          pages,
          dpg: pages - P.lastPages,
          mib: +(pages / 16).toFixed(2),
          b144: P.gl.bufData144,
          createBuf: P.gl.createBuf,
          deleteBuf: P.gl.deleteBuf,
        });
        P.lastPages = pages;
      }
    },
  };

  const hookMem = (inst) => {
    const m = inst?.exports?.memory;
    if (m && m instanceof WebAssembly.Memory) {
      P.wasmMem = m;
      P.checkMem('wasm_init');
    }
  };
  const origInst = WebAssembly.instantiate;
  WebAssembly.instantiate = async function(...args) {
    const res = await origInst.apply(this, args);
    hookMem(res?.instance ?? res);
    return res;
  };
  if (WebAssembly.instantiateStreaming) {
    const origStream = WebAssembly.instantiateStreaming;
    WebAssembly.instantiateStreaming = async function(...args) {
      const res = await origStream.apply(this, args);
      hookMem(res?.instance ?? res);
      return res;
    };
  }

  const origRAF = window.requestAnimationFrame.bind(window);
  let lastEnd = 0;
  window.requestAnimationFrame = function(cb) {
    return origRAF(function(ts) {
      const t0 = performance.now();
      const gap = lastEnd ? +(t0 - lastEnd).toFixed(1) : 0;
      const p0 = P.wasmMem ? (P.wasmMem.buffer.byteLength >>> 16) : 0;
      const b0 = P.gl.bufData144;
      const creates = P.gl.createBuf;
      const d0 = P.gl.draws;
      const ts0 = P.gl.texSubCalls;
      const dec0 = P.audio.activeDecodes;
      try {
        return cb(ts);
      } finally {
        const t1 = performance.now();
        lastEnd = t1;
        const p1 = P.wasmMem ? (P.wasmMem.buffer.byteLength >>> 16) : 0;
        P.checkMem('raf');
        P.rafSeq++;
        P.raf.push({
          seq: P.rafSeq,
          phase: P.phase,
          t: +t0.toFixed(1),
          gap,
          cb: +(t1 - t0).toFixed(1),
          dpg: p1 - p0,
          mib: +(p1 / 16).toFixed(2),
          b144: P.gl.bufData144 - b0,
          creates: P.gl.createBuf - creates,
          draws: P.gl.draws - d0,
          texSub: P.gl.texSubCalls - ts0,
          decActive: dec0 || P.audio.activeDecodes,
        });
        if (P.raf.length > 600) P.raf.shift();
      }
    });
  };

  const glp = WebGL2RenderingContext.prototype;
  const origCB = glp.createBuffer;
  glp.createBuffer = function() { P.gl.createBuf++; return origCB.apply(this, arguments); };
  const origDB = glp.deleteBuffer;
  glp.deleteBuffer = function() { P.gl.deleteBuf++; return origDB.apply(this, arguments); };
  const origBD = glp.bufferData;
  glp.bufferData = function(target, srcData, usage, srcOffset, length) {
    let bytes = 0;
    if (typeof srcData === 'number') bytes = srcData;
    else if (srcData && srcData.byteLength !== undefined) {
      bytes = length !== undefined ? length * (srcData.BYTES_PER_ELEMENT || 1) : srcData.byteLength;
    }
    P.gl.bufDataCalls++;
    P.gl.bufDataBytes += bytes;
    if (bytes === 144) P.gl.bufData144++;
    P.checkMem('gl_bufData');
    return origBD.apply(this, arguments);
  };
  for (const fn of ['drawElements', 'drawArrays', 'drawElementsInstanced', 'drawArraysInstanced', 'drawRangeElements']) {
    const o = glp[fn];
    if (o) glp[fn] = function() { P.gl.draws++; return o.apply(this, arguments); };
  }
  const origCT = glp.createTexture;
  glp.createTexture = function() { P.gl.createTex++; return origCT.apply(this, arguments); };
  const origTSI = glp.texSubImage2D;
  glp.texSubImage2D = function() {
    let w = 0, h = 0, bytes = 0;
    if (arguments.length >= 9) {
      w = arguments[4] || 0;
      h = arguments[5] || 0;
      const src = arguments[8];
      bytes = src && src.byteLength ? src.byteLength : w * h * 4;
    }
    P.gl.texSubCalls++;
    P.gl.texSubBytes += bytes;
    if (P.phase.startsWith('ui_') && P.gl.texSubEvents.length < 150) {
      P.gl.texSubEvents.push({ t: +performance.now().toFixed(1), phase: P.phase, w, h, bytes });
    }
    P.checkMem('gl_texSub');
    return origTSI.apply(this, arguments);
  };

  const acp = (window.AudioContext || window.webkitAudioContext)?.prototype;
  if (acp) {
    const map = [
      ['createWaveShaper', 'waveShaper'],
      ['createBiquadFilter', 'biquad'],
      ['createOscillator', 'osc'],
      ['createBufferSource', 'bufSrc'],
    ];
    for (const [fn, key] of map) {
      const orig = acp[fn];
      if (!orig) continue;
      acp[fn] = function() {
        const t0 = performance.now();
        const r = orig.apply(this, arguments);
        const dt = +(performance.now() - t0).toFixed(2);
        P.audio.counts[key]++;
        if (dt >= 0.8) {
          P.audio.slowCalls.push({ t: +t0.toFixed(1), phase: P.phase, fn, ms: dt, decActive: P.audio.activeDecodes });
        }
        return r;
      };
    }
    const origBuf = acp.createBuffer;
    acp.createBuffer = function(ch, len, sr) {
      const t0 = performance.now();
      const r = origBuf.apply(this, arguments);
      P.audio.createBuf.push({ t: +t0.toFixed(1), phase: P.phase, ch, len, sr, ms: +(performance.now() - t0).toFixed(2) });
      return r;
    };
    const origDec = acp.decodeAudioData;
    acp.decodeAudioData = function(buf, ok, err) {
      const t0 = performance.now();
      const inBytes = buf ? buf.byteLength : 0;
      const ph = P.phase;
      P.audio.activeDecodes++;
      const done = (ab) => {
        P.audio.activeDecodes = Math.max(0, P.audio.activeDecodes - 1);
        P.audio.decodeCalls.push({
          t0: +t0.toFixed(1),
          t1: +performance.now().toFixed(1),
          phase: ph,
          in_bytes: inBytes,
          dur_s: ab ? +ab.duration.toFixed(1) : 0,
          wall_ms: +(performance.now() - t0).toFixed(1),
        });
      };
      const p = origDec.call(this, buf);
      p.then(ab => { done(ab); if (ok) ok(ab); }, e => { done(null); if (err) err(e); });
      return p;
    };
  }
})();
`;

async function launchChrome() {
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset');
  const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
  const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
  const profile = join(tmpdir(), `qa-wasm-prof2-${process.pid}-${Date.now().toString(36)}`);
  await mkdir(profile, { recursive: true });

  const args = [
    '--headless=new',
    '--mute-audio',
    '--remote-debugging-port=0',
    `--user-data-dir=${profile}`,
    '--window-size=1280,720',
    '--no-first-run',
    '--no-default-browser-check',
    '--disable-background-timer-throttling',
    '--disable-renderer-backgrounding',
    '--disable-backgrounding-occluded-windows',
    '--enable-precise-memory-info',
    '--use-angle=swiftshader',
    '--enable-unsafe-swiftshader',
    'about:blank',
  ];

  const proc = spawn(chrome, args, { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
  const cleanup = () => {
    try { process.kill(-proc.pid, 'SIGKILL'); } catch {}
    try { rmSync(profile, { recursive: true, force: true }); } catch {}
  };

  const wsUrl = await new Promise((res, rej) => {
    let buf = '';
    proc.stderr.on('data', (d) => {
      buf += d;
      const m = buf.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) res(m[1]);
    });
    proc.on('exit', () => rej(new Error(`chrome exited early:\n${buf}`)));
  });

  const ws = new WebSocket(wsUrl);
  await new Promise((r, j) => {
    ws.addEventListener('open', r);
    ws.addEventListener('error', (e) => j(new Error(`CDP ws error: ${e.message ?? e}`)));
  });

  let nextId = 1;
  const pending = new Map();
  ws.addEventListener('message', (ev) => {
    const msg = JSON.parse(ev.data);
    if (msg.id && pending.has(msg.id)) {
      pending.get(msg.id)(msg);
      pending.delete(msg.id);
    }
  });

  const send = (method, params = {}, sid = '', timeoutMs = 60_000) =>
    new Promise((res, rej) => {
      const id = nextId++;
      const timer = setTimeout(() => {
        pending.delete(id);
        rej(new Error(`CDP ${method} timed out`));
      }, timeoutMs);
      pending.set(id, (m) => {
        clearTimeout(timer);
        if (m.error) rej(new Error(`${method}: ${m.error.message}`));
        else res(m.result);
      });
      ws.send(JSON.stringify({ id, method, params, ...(sid ? { sessionId: sid } : {}) }));
    });

  const evaluate = async (expression, sid) => {
    const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }, sid);
    if (r.exceptionDetails) {
      throw new Error(`eval: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
    }
    return r.result?.value;
  };

  return { send, evaluate, close: async () => { try { ws.close(); } catch {} cleanup(); } };
}

class Page {
  constructor(cdp, w = 1280, h = 720, dpr = 1, mobile = false) {
    this.cdp = cdp;
    this.w = w;
    this.h = h;
    this.dpr = dpr;
    this.mobile = mobile;
    this.sid = null;
    this.ctxId = null;
  }

  async open() {
    const { browserContextId } = await this.cdp.send('Target.createBrowserContext', {}, '');
    this.ctxId = browserContextId;
    const { targetId } = await this.cdp.send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
    const { sessionId } = await this.cdp.send('Target.attachToTarget', { targetId, flatten: true }, '');
    this.sid = sessionId;
    await this.cdp.send('Runtime.enable', {}, this.sid);
    await this.cdp.send('Page.enable', {}, this.sid);
    await this.cdp.send('Page.addScriptToEvaluateOnNewDocument', { source: INIT_SCRIPT }, this.sid);
    await this.cdp.send('Emulation.setDeviceMetricsOverride', {
      width: this.w, height: this.h, deviceScaleFactor: this.dpr, mobile: this.mobile,
    }, this.sid);
    if (this.mobile) {
      await this.cdp.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 }, this.sid);
    }
  }

  async close() {
    if (this.ctxId) {
      try { await this.cdp.send('Target.disposeBrowserContext', { browserContextId: this.ctxId }, ''); } catch {}
    }
  }

  async eval(expr) { return this.cdp.evaluate(expr, this.sid); }
  async setPhase(p) { return this.eval(`window.__P2.phase = ${JSON.stringify(p)}`); }
  async snapshot() { return this.eval(`window[${JSON.stringify(UI_BRIDGE)}].snapshot()`); }
  async view() { return this.eval(`window[${JSON.stringify(UI_BRIDGE)}].view()`); }

  async goto(url) {
    await this.cdp.send('Page.navigate', { url }, this.sid);
    await acceptWelcome({send:this.cdp.send, evaluate:this.cdp.evaluate, sid:this.sid, mobile:this.mobile});
    const t0 = Date.now();
    while (Date.now() - t0 < 45_000) {
      const ok = await this.eval(`!!(window[${JSON.stringify(UI_BRIDGE)}] && window[${JSON.stringify(UI_BRIDGE)}].view().synced && window[${JSON.stringify(UI_BRIDGE)}].snapshot().nodes['btn.title.quick_duel']?.bounds)`);
      if (ok) break;
      await sleep(50);
    }
    await sleep(400);
  }

  async synced(minDelta = 2) {
    const f0 = (await this.view()).frame;
    const t0 = Date.now();
    while (Date.now() - t0 < 10_000) {
      const v = await this.view();
      if (v.synced && v.frame >= f0 + minDelta) return v;
      await sleep(10);
    }
    return this.view();
  }

  async nodeCenter(id) {
    const snap = await this.snapshot();
    const n = snap.nodes?.[id];
    if (!n?.bounds) throw new Error(`missing bounds for ${id}`);
    return { x: Math.round(n.bounds.x + n.bounds.w / 2), y: Math.round(n.bounds.y + n.bounds.h / 2) };
  }

  async click(id) {
    const p = await this.nodeCenter(id);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'none', buttons: 0 }, this.sid);
    await this.synced(1);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: p.x, y: p.y, button: 'left', buttons: 1, clickCount: 1 }, this.sid);
    await this.synced(1);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: p.x, y: p.y, button: 'left', buttons: 0, clickCount: 1 }, this.sid);
    await this.synced(2);
  }

  async castAt(rx, ry, holdMs = 340) {
    const x = Math.round(this.w * rx);
    const y = Math.round(this.h * ry);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'none', buttons: 0 }, this.sid);
    await this.synced(1);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', buttons: 1, clickCount: 1 }, this.sid);
    await sleep(holdMs);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', buttons: 0, clickCount: 1 }, this.sid);
    await this.synced(2);
  }

  async waitFor(expr, timeoutMs = 20_000) {
    const t0 = Date.now();
    while (Date.now() - t0 < timeoutMs) {
      const ok = await this.eval(`(() => { const snap = window[${JSON.stringify(UI_BRIDGE)}].snapshot(); return !!(${expr}); })()`);
      if (ok) { await this.synced(1); return; }
      await sleep(30);
    }
    throw new Error(`waitFor timeout: ${expr}`);
  }

  async checkpoint(label) {
    return this.eval(`(() => {
      const P = window.__P2;
      const pages = P.wasmMem ? (P.wasmMem.buffer.byteLength >>> 16) : 0;
      const g = window[${JSON.stringify(GAME_BRIDGE)}] ? window[${JSON.stringify(GAME_BRIDGE)}].state() : {};
      const a = window[${JSON.stringify(AUDIO_BRIDGE)}] ? JSON.parse(window[${JSON.stringify(AUDIO_BRIDGE)}].snapshot()) : {};
      const rec = P.raf.slice(-15);
      const avgCb = rec.length ? +(rec.reduce((s, r) => s + r.cb, 0) / rec.length).toFixed(1) : 0;
      const maxCb = rec.length ? Math.max(...rec.map(r => r.cb)) : 0;
      const maxB144 = rec.length ? Math.max(...rec.map(r => r.b144)) : 0;
      return {
        label: ${JSON.stringify(label)},
        pages,
        mib: +(pages / 16).toFixed(2),
        tick: g.tick ?? null,
        phase: g.phase ?? null,
        createBuf: P.gl.createBuf,
        deleteBuf: P.gl.deleteBuf,
        retainedBuf: P.gl.createBuf - P.gl.deleteBuf,
        bufData144: P.gl.bufData144,
        avgDrawsPerFrame: rec.length ? Math.round(rec.reduce((s, r) => s + r.draws, 0) / rec.length) : 0,
        maxDrawsPerFrame: rec.length ? Math.max(...rec.map(r => r.draws)) : 0,
        maxB144PerFrame: maxB144,
        avgRafCbMs: avgCb,
        maxRafCbMs: maxCb,
        texSubCalls: P.gl.texSubCalls,
        audioJsMaxUs: a.cost ? Math.round(a.cost.js_max) : null,
        audioRustMaxUs: a.cost ? Math.round(a.cost.rust_max) : null,
        audioDecoded: a.musicDecoded ?? null,
      };
    })()`);
  }

  async measureTransition(phaseName, btnId, checkExpr, opts = {}) {
    const p = await this.nodeCenter(btnId);
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'none', buttons: 0 }, this.sid);
    await this.synced(1);
    if (opts.takeShotFirst) {
      await this.cdp.send('Page.captureScreenshot', { format: 'png' }, this.sid);
    }
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mousePressed', x: p.x, y: p.y, button: 'left', buttons: 1, clickCount: 1 }, this.sid);
    await this.synced(1);

    const before = await this.eval(`(() => {
      const P = window.__P2;
      const v = window[${JSON.stringify(UI_BRIDGE)}].view();
      return {
        frame: v.frame,
        rafSeq: P.rafSeq,
        pages: P.wasmMem ? (P.wasmMem.buffer.byteLength >>> 16) : 0,
        texSubLen: P.gl.texSubEvents.length,
        texSubCalls: P.gl.texSubCalls,
        createTex: P.gl.createTex,
        decLen: P.audio.decodeCalls.length,
        decActive: P.audio.activeDecodes,
      };
    })()`);
    await this.setPhase(phaseName);
    const t0 = performance.now();
    await this.cdp.send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: p.x, y: p.y, button: 'left', buttons: 0, clickCount: 1 }, this.sid);

    let tState = null, tPainted = null, framesDelta = 0, nodes = 0;
    const deadline = performance.now() + 15_000;
    while (performance.now() < deadline) {
      const r = await this.eval(`(() => {
        const ui = window[${JSON.stringify(UI_BRIDGE)}];
        const snap = ui.snapshot();
        const v = ui.view();
        return { matched: !!(${checkExpr}), synced: !!v.synced, frame: v.frame, nodes: Object.keys(snap.nodes || {}).length };
      })()`);
      const now = performance.now();
      if (r.matched) {
        if (tState === null) tState = +(now - t0).toFixed(1);
        if (r.synced && r.frame > before.frame) {
          tPainted = +(now - t0).toFixed(1);
          framesDelta = r.frame - before.frame;
          nodes = r.nodes;
          break;
        }
      }
      await sleep(2);
    }
    await this.synced(1);
    const after = await this.eval(`((b) => {
      const P = window.__P2;
      const pages = P.wasmMem ? (P.wasmMem.buffer.byteLength >>> 16) : 0;
      return {
        dpg: pages - b.pages,
        mib: +(pages / 16).toFixed(2),
        rafs: P.raf.filter(r => r.seq > b.rafSeq),
        texSubs: P.gl.texSubEvents.slice(b.texSubLen),
        createTexDelta: P.gl.createTex - b.createTex,
        texSubDelta: P.gl.texSubCalls - b.texSubCalls,
        decs: P.audio.decodeCalls.slice(b.decLen),
        decActiveAfter: P.audio.activeDecodes,
      };
    })(${JSON.stringify(before)})`);
    return { phase: phaseName, state_ms: tState, painted_ms: tPainted, frames: framesDelta, nodes, decActiveBefore: before.decActive, ...after };
  }
}

// Evaluate the renderer with real spells held at repeatable checkpoints.
// Only the simulation is paused. Glow animation, cameras, UI and rendering
// keep running. Count frames with actual draws, excluding unrelated rAFs.
async function measureProjectiles(cdp, name) {
  const page = new Page(cdp, 960, 540);
  await page.open();
  try {
    await page.goto(ORIGIN + '/?perf=1');
    await page.eval('location.hash="#spell=1.cluster_nova.bouncy.rune_mine"');
    await page.waitFor('snap.nodes?.["btn.combo.use"]?.enabled');
    await page.click('btn.combo.use');
    await page.click('btn.craft.save_back');
    await page.waitFor('snap.active_screen === "screen.title"');
    await page.eval('window.' + UI_BRIDGE + '.cmd({manual_clock:true})');
    await page.click('btn.hub.simulator');
    await page.click('btn.title.sandbox');
    await page.eval('window.' + UI_BRIDGE + '.cmd({advance:100})');
    await page.waitFor('snap.nodes?.["hud.phase"]?.value === "sandbox"');
    await page.click('btn.hud.spell.0');
    const current = (await page.snapshot()).nodes['btn.hud.spell.0'];
    if (!JSON.stringify(current).toLowerCase().includes('mine')) throw Error('Trial did not equip the five-shot recipe');
    await page.cdp.send('Input.dispatchMouseEvent', {
      type:'mouseMoved', x:535, y:150, button:'none', buttons:0,
    },page.sid);
    await page.synced(3);
    const out = [];
    const idleTick = await page.eval('window.' + GAME_BRIDGE + '.state().tick');
    let fired = 0;
    for (const count of [0,1,4,16]) {
      for (; fired < count; fired++) {
        // A single real UI cast followed by just over one tick, then
        // present the new positions before adding another volley.
        await page.eval('(()=>{const u=window.' + UI_BRIDGE +
          ';u.act({Canvas:{id:"canvas.hud.world",op:{ClickAt:{x:320,y:100}}}});u.cmd({advance:17})})()');
        await page.synced(2);
      }
      const state = await page.eval('window.'+GAME_BRIDGE+'.state()');
      if (state.cast_seq !== count || !state.player_alive) throw Error('Expected '+count+' casts, saw '+state.cast_seq);
      if (state.tick !== idleTick + count) throw Error('Trial clock mismatch at volley '+count);
      const n = out.length;
      const phase = 'volley-'+count;
      await page.setPhase('settle');
      await page.synced(5);
      await page.setPhase(phase);
      await page.synced(30);
      await page.setPhase('rest');
      const frames = await page.eval('window.__P2.raf.filter(f=>f.phase==='+JSON.stringify(phase)+' && f.draws>0)');
      if (frames.length < 20) throw Error('Not enough rendered frames in '+phase+' ('+frames.length+')');
      const stats = (key) => {
        const values = frames.map(f=>f[key]).sort((a,b)=>a-b);
        return {median:values[Math.floor(values.length/2)], p95:values[Math.floor(values.length*0.95)],
                mean: +(values.reduce((x,y)=>x+y,0)/values.length).toFixed(2)};
      };
      const sample = {count, frames:frames.length, tick:state.tick, draws:stats('draws'), uniforms:stats('b144'),
                      bufferCreates:stats('creates'), cpuMs:stats('cb'), mib:stats('mib')};
      out.push(sample);
      log(name+' '+phase+' '+JSON.stringify(sample));
      if (n===3) {
        const shot = await page.cdp.send('Page.captureScreenshot',{ format:'png' },page.sid);
        await writeFile(join(OUT_DIR,name+'-volleys.png'), Buffer.from(shot.data,'base64'));
      }
    }
    return out;
  } finally { await page.close(); }
}

async function runMemoryAblation(cdp, name, query) {
  log(`ablation start: ${name} (${query})`);
  const page = new Page(cdp, 1280, 720);
  await page.open();
  try {
    await page.goto(`${ORIGIN}/${query}`);
    const steps = [];
    steps.push(await page.checkpoint('01_title'));

    await page.setPhase('02_qd_lobby');
    await page.click('btn.title.quick_duel');
    await page.waitFor(`snap.active_screen === 'screen.lobby_room'`);
    steps.push(await page.checkpoint('02_qd_lobby'));

    await page.setPhase('03_qd_start_match');
    const ls = await page.snapshot();
    if (!ls.nodes?.['btn.lobby.start_match']?.enabled) await page.click('btn.lobby.toggle_ready');
    await page.click('btn.lobby.start_match');
    await page.waitFor(`snap.active_screen === 'screen.match_hud' && snap.nodes?.['hud.phase']?.value === 'action'`);
    await sleep(500);
    steps.push(await page.checkpoint('03_qd_match_idle'));

    await page.setPhase('04_qd_cast_spell1');
    await page.click('btn.hud.spell.1');
    await page.castAt(0.60, 0.36, 350);
    await sleep(1600);
    steps.push(await page.checkpoint('04_qd_after_spell1'));

    await page.setPhase('05_qd_exit');
    await page.click('btn.hud.pause');
    await page.waitFor(`snap.open_modals?.includes('modal.pause')`);
    await page.click('btn.pause.forfeit');
    await sleep(200);
    const s1 = await page.snapshot();
    if ((s1.open_modals || []).includes('modal.confirm_forfeit')) {
      await page.click('btn.forfeit.confirm');
    }
    await page.waitFor(`snap.active_screen === 'screen.title' || snap.open_modals?.includes('modal.post_match')`);
    const s2 = await page.snapshot();
    if ((s2.open_modals || []).includes('modal.post_match')) {
      await page.click('btn.post.main_menu');
      await page.waitFor(`snap.active_screen === 'screen.title' && snap.open_modals.length === 0`);
    }
    steps.push(await page.checkpoint('05_qd_exited'));

    await page.setPhase('06_tl_enter');
    await page.click('btn.hub.simulator');
    await page.click('btn.title.sandbox');
    await page.waitFor(`snap.active_screen === 'screen.match_hud'`);
    await sleep(600);
    steps.push(await page.checkpoint('06_tl_idle'));

    await page.setPhase('07_tl_hellfire');
    await page.click('btn.hud.spell.5');
    await page.castAt(0.62, 0.36, 300);
    await sleep(Number(process.env.SHOT_DELAY_MS || 700));
    {
      const shot = await page.cdp.send('Page.captureScreenshot', { format: 'png' }, page.sid);
      await writeFile(join(OUT_DIR, `${name}-hellfire.png`), Buffer.from(shot.data, 'base64'));
    }
    await sleep(Math.max(0, 2200 - Number(process.env.SHOT_DELAY_MS || 700)));
    steps.push(await page.checkpoint('07_tl_after_hellfire'));

    await page.setPhase('08_tl_powderkeg');
    await page.click('btn.hud.spell.6');
    await page.castAt(0.58, 0.38, 300);
    await sleep(2200);
    steps.push(await page.checkpoint('08_tl_after_powderkeg'));

    await page.setPhase('09_tl_rapid');
    await page.click('btn.hud.spell.5');
    await page.castAt(0.54, 0.36, 200);
    await sleep(300);
    await page.click('btn.hud.spell.6');
    await page.castAt(0.60, 0.36, 200);
    await sleep(2000);
    steps.push(await page.checkpoint('09_tl_after_rapid'));

    const extra = await page.eval(`({
      memGrowthCount: window.__P2.memGrowth.length,
      memGrowthTail: window.__P2.memGrowth.slice(-25),
      chaos: (() => {
        const q = (a, p) => { if (!a.length) return 0; const s = [...a].sort((x, y) => x - y); return s[Math.min(s.length - 1, Math.floor(p * s.length))]; };
        const r = window.__P2.raf.filter(f => /^0[789]_tl/.test(f.phase));
        const cb = r.map(f => f.cb), gap = r.map(f => f.gap).filter(g => g != null), dr = r.map(f => f.draws);
        return { frames: r.length, cb_p50: q(cb, .5), cb_p95: q(cb, .95), cb_max: Math.max(0, ...cb),
                 gap_p50: q(gap, .5), gap_p95: q(gap, .95), gap_max: Math.max(0, ...gap),
                 jank_gt100: gap.filter(g => g > 100).length, draws_p50: q(dr, .5), draws_max: Math.max(0, ...dr) };
      })(),
      audio: window.__P2.audio,
      gl: {
        draws: window.__P2.gl.draws,
        createBuf: window.__P2.gl.createBuf,
        deleteBuf: window.__P2.gl.deleteBuf,
        bufDataCalls: window.__P2.gl.bufDataCalls,
        bufData144: window.__P2.gl.bufData144,
        bufDataBytes: window.__P2.gl.bufDataBytes,
        texSubCalls: window.__P2.gl.texSubCalls,
        createTex: window.__P2.gl.createTex,
      },
    })`);
    const report = await page.eval(`window.__artificers_perf_report ? JSON.stringify(window.__artificers_perf_report()) : null`);
    if (report) await writeFile(join(OUT_DIR, `${name}-perf-report.json`), report);
        log(`ablation done: ${name} -> peak=${steps[steps.length - 1].mib} MiB, buf144=${extra.gl.bufData144}, createBuf=${extra.gl.createBuf}`);
    return { name, query, steps, ...extra };
  } finally {
    await page.close();
  }
}

async function runUiDeepCheck(cdp) {
  log('ui deep check start');
  const out = { desktop: {}, phone: {} };

  // Desktop
  const page = new Page(cdp, 1280, 720, 1, false);
  await page.open();
  try {
    await page.goto(`${ORIGIN}/?perf=1`);
    await sleep(1400); // let boot music decode finish
    out.desktop.title_to_spellcraft_cold = await page.measureTransition('ui_spellcraft_cold', 'btn.title.spellcraft', `snap.active_screen === 'screen.spellcraft'`);
    await sleep(800);
    out.desktop.spellcraft_to_title = await page.measureTransition('ui_spellcraft_back', 'btn.craft.save_back', `snap.active_screen === 'screen.title'`);
    await sleep(800);
    out.desktop.title_to_spellcraft_warm = await page.measureTransition('ui_spellcraft_warm', 'btn.title.spellcraft', `snap.active_screen === 'screen.spellcraft'`);
    await sleep(800);
    await page.click('btn.craft.save_back');
    await page.waitFor(`snap.active_screen === 'screen.title'`);
    await sleep(900);

    out.desktop.title_to_wardrobe = await page.measureTransition('ui_wardrobe_open', 'btn.title.wardrobe', `snap.active_screen === 'screen.pixel_wardrobe'`);
    await sleep(1100);
    out.desktop.wardrobe_to_title_clean = await page.measureTransition('ui_wardrobe_back_clean', 'btn.wardrobe.save_back', `snap.active_screen === 'screen.title'`);
    await sleep(900);
    await page.click('btn.title.wardrobe');
    await page.waitFor(`snap.active_screen === 'screen.pixel_wardrobe'`);
    await sleep(150);
    out.desktop.wardrobe_to_title_busy = await page.measureTransition('ui_wardrobe_back_busy', 'btn.wardrobe.save_back', `snap.active_screen === 'screen.title'`, { takeShotFirst: true });

    out.desktop.audioDecodeAll = await page.eval(`window.__P2.audio.decodeCalls`);
  } finally {
    await page.close();
  }

  // Phone skipped in UI_ONLY fast pass (already measured by QA-Perf-Wasm & code-audited in spawn_forge_right_compact)
  log('ui deep check done');
  return out;
}

await mkdir(OUT_DIR, { recursive: true });
const cdp = await launchChrome();
try {
  const out = { timestamp: new Date().toISOString(), origin: ORIGIN, label: process.env.LABEL || '', runs: [] };
  const queries = (process.env.QUERIES || '?perf=1').split(',');
  const reps = Number(process.env.REPS || 1);
  if (process.env.VOLLEYS) out.volleys = [];
  for (let k = 0; k < reps; k++) {
    if (process.env.VOLLEYS) {
      out.volleys.push(await measureProjectiles(cdp, (process.env.LABEL || 'run') + '-' + k));
      await writeFile(OUT_PATH,JSON.stringify(out,null,2));
      if (process.env.VOLLEYS === 'only') continue;
    }
    for (const q of queries) {
      out.runs.push(await runMemoryAblation(cdp, `${process.env.LABEL || 'run'}-${k}-${q.replace(/[^a-z0-9]+/gi, '_')}`, q));
      await writeFile(OUT_PATH, JSON.stringify(out, null, 2));
    }
  }
  if (process.env.UI) out.ui = await runUiDeepCheck(cdp);
  await writeFile(OUT_PATH, JSON.stringify(out, null, 2));
  log('WROTE ' + OUT_PATH);
} finally {
  await cdp.close();
}
