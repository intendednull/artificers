#!/usr/bin/env node
// Pixel-by-pixel visual parity check between two built web dist/ directories (or two PNG folders).
//
//   node scripts/compare-frames.mjs --a dist-before --b dist-after --out tests/out/frame-diff \
//        [--size 640x360] [--seats 6] [--map "Sunken Orchard"] [--seed 7] \
//        [--frames 60] [--step 100] [--shots 12,24,40,56] [--fx "rain=0&grain=0"]
//
//   node scripts/compare-frames.mjs --compare-only dirA dirB
//
// Drives both builds through the same deterministic 6-seat Live Trial match with a stepped virtual
// clock (16 ms/frame through the lobby aligned to a fixed timestamp, then `--step` ms/frame during
// the match) and fixed cast inputs at explicit frame indices, with post-process grain and rain off
// by default. Captures PNGs at `--shots` and compares every RGBA pixel; exits non-zero on any diff.

import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateSync } from 'node:zlib';

function parseArgs(argv) {
  const opts = {};
  const pos = [];
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const k = a.slice(2);
      const next = argv[i + 1];
      if (next === undefined || next.startsWith('--')) opts[k] = '1';
      else {
        opts[k] = next;
        i++;
      }
    } else {
      pos.push(a);
    }
  }
  return { opts, pos };
}

/** Minimal spec-compliant PNG decoder for 8-bit RGB/RGBA non-interlaced screenshots. */
export function decodePng(buf) {
  const sig = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
  for (let i = 0; i < 8; i++) {
    if (buf[i] !== sig[i]) throw new Error('not a PNG');
  }
  let width = 0;
  let height = 0;
  let bitDepth = 0;
  let colorType = 0;
  const idat = [];
  let off = 8;
  while (off + 8 <= buf.length) {
    const len = buf.readUInt32BE(off);
    const type = buf.subarray(off + 4, off + 8).toString('ascii');
    const data = buf.subarray(off + 8, off + 8 + len);
    off += 12 + len;
    if (type === 'IHDR') {
      width = data.readUInt32BE(0);
      height = data.readUInt32BE(4);
      bitDepth = data[8];
      colorType = data[9];
      if (bitDepth !== 8 || (colorType !== 6 && colorType !== 2) || data[12] !== 0) {
        throw new Error(`unsupported PNG format: depth=${bitDepth} type=${colorType} interlace=${data[12]}`);
      }
    } else if (type === 'IDAT') {
      idat.push(data);
    } else if (type === 'IEND') {
      break;
    }
  }
  const bpp = colorType === 6 ? 4 : 3;
  const stride = width * bpp;
  const raw = inflateSync(Buffer.concat(idat));
  const recon = new Uint8Array(height * stride);
  const paeth = (a, b, c) => {
    const p = a + b - c;
    const pa = Math.abs(p - a);
    const pb = Math.abs(p - b);
    const pc = Math.abs(p - c);
    return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
  };
  for (let y = 0; y < height; y++) {
    const filter = raw[y * (stride + 1)];
    const src = y * (stride + 1) + 1;
    const dst = y * stride;
    for (let x = 0; x < stride; x++) {
      const val = raw[src + x];
      const a = x >= bpp ? recon[dst + x - bpp] : 0;
      const b = y > 0 ? recon[dst - stride + x] : 0;
      const c = x >= bpp && y > 0 ? recon[dst - stride + x - bpp] : 0;
      let out = val;
      if (filter === 1) out = (val + a) & 0xff;
      else if (filter === 2) out = (val + b) & 0xff;
      else if (filter === 3) out = (val + ((a + b) >> 1)) & 0xff;
      else if (filter === 4) out = (val + paeth(a, b, c)) & 0xff;
      else if (filter !== 0) throw new Error(`unsupported PNG filter ${filter}`);
      recon[dst + x] = out;
    }
  }
  const rgba = new Uint8Array(width * height * 4);
  if (bpp === 4) {
    rgba.set(recon);
  } else {
    for (let i = 0, j = 0; i < recon.length; i += 3, j += 4) {
      rgba[j] = recon[i];
      rgba[j + 1] = recon[i + 1];
      rgba[j + 2] = recon[i + 2];
      rgba[j + 3] = 255;
    }
  }
  return { width, height, rgba };
}

export function compareImages(a, b) {
  if (a.width !== b.width || a.height !== b.height) {
    return {
      width: a.width,
      height: a.height,
      size_mismatch: `${a.width}x${a.height} vs ${b.width}x${b.height}`,
      total_pixels: a.width * a.height,
      diff_pixels: a.width * a.height,
      max_channel_delta: 255,
      first_diff: null,
    };
  }
  const total = a.width * a.height;
  let diff = 0;
  let maxDelta = 0;
  let first = null;
  for (let p = 0; p < total; p++) {
    const i = p * 4;
    const dr = Math.abs(a.rgba[i] - b.rgba[i]);
    const dg = Math.abs(a.rgba[i + 1] - b.rgba[i + 1]);
    const db = Math.abs(a.rgba[i + 2] - b.rgba[i + 2]);
    const da = Math.abs(a.rgba[i + 3] - b.rgba[i + 3]);
    const m = Math.max(dr, dg, db, da);
    if (m > 0) {
      diff++;
      if (m > maxDelta) maxDelta = m;
      if (!first) {
        first = {
          x: p % a.width,
          y: Math.floor(p / a.width),
          a: [a.rgba[i], a.rgba[i + 1], a.rgba[i + 2], a.rgba[i + 3]],
          b: [b.rgba[i], b.rgba[i + 1], b.rgba[i + 2], b.rgba[i + 3]],
        };
      }
    }
  }
  return {
    width: a.width,
    height: a.height,
    total_pixels: total,
    diff_pixels: diff,
    diff_pct: +((diff * 100) / total).toFixed(4),
    max_channel_delta: maxDelta,
    first_diff: first,
  };
}

// Injected before any game script runs: freezes wall-clock drift once the UI bridge exists,
// and lets the driver step one rAF frame at a time with exact deterministic dt.
function watchClock() {
  let now = 16;
  let stepMs = 16;
  let manual = false;
  let pending = [];
  let bootQueue = [];
  let bootScheduled = false;
  const baseDate = 1700000000000;
  const origRAF = window.requestAnimationFrame.bind(window);
  try {
    Object.defineProperty(performance, 'now', { value: () => now, configurable: true });
  } catch {
    Object.getPrototypeOf(performance).now = () => now;
  }
  Date.now = () => Math.floor(baseDate + now);

  window.__clock = {
    setStep(ms) {
      stepMs = ms;
    },
    setManual(on) {
      manual = on;
    },
    now: () => now,
    pending: () => pending.length,
    step(count = 1) {
      return new Promise((resolve) => {
        let left = count;
        const pump = () => {
          if (left <= 0) return resolve(now);
          if (!pending.length) {
            setTimeout(pump, 2);
            return;
          }
          const q = pending.splice(0, pending.length);
          now += stepMs;
          for (const cb of q) cb(now);
          left--;
          if (left > 0) setTimeout(pump, 0);
          else resolve(now);
        };
        pump();
      });
    },
  };

  window.requestAnimationFrame = (cb) => {
    if (!manual && window.__artificers_ui && !document.getElementById('artificers-loading')) {
      manual = true;
    }
    if (manual) {
      pending.push(cb);
      return pending.length;
    }
    bootQueue.push(cb);
    if (!bootScheduled) {
      bootScheduled = true;
      origRAF(() => {
        bootScheduled = false;
        const q = bootQueue.splice(0, bootQueue.length);
        now += stepMs;
        for (const fn of q) fn(now);
      });
    }
    return bootQueue.length;
  };
}

const MIME = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
  '.webp': 'image/webp',
  '.png': 'image/png',
  '.json': 'application/json',
  '.m4a': 'audio/mp4',
  '.opus': 'audio/ogg',
  '.ttf': 'font/ttf',
};

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

async function captureVariant(dist, outDir, cfg) {
  await mkdir(outDir, { recursive: true });
  const server = createServer(async (req, res) => {
    const p = new URL(req.url, 'http://x').pathname;
    const f = p === '/' ? '/index.html' : p;
    try {
      const b = await readFile(join(dist, f));
      res.writeHead(200, { 'content-type': MIME[extname(f)] ?? 'application/octet-stream' }).end(b);
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));

  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
  const home = await mkdtemp(join(process.env.PERF_TMP ?? tmpdir(), 'frame-cmp-'));
  const chrome = spawn(
    join(browsers, dir, 'chrome-linux64/chrome'),
    [
      '--mute-audio',
      '--remote-debugging-port=0',
      `--user-data-dir=${home}`,
      `--window-size=${cfg.w},${cfg.h}`,
      '--no-first-run',
      '--no-default-browser-check',
      '--disable-background-timer-throttling',
      '--disable-renderer-backgrounding',
      '--disable-backgrounding-occluded-windows',
      '--ozone-platform=x11',
      '--use-gl=angle',
      '--use-angle=gl',
      '--enable-webgl',
      '--ignore-gpu-blocklist',
      '--disable-gpu-compositing',
      '--autoplay-policy=no-user-gesture-required',
      'about:blank',
    ],
    { stdio: ['ignore', 'ignore', 'pipe'], detached: true },
  );

  const cleanup = async () => {
    try {
      process.kill(-chrome.pid, 'SIGKILL');
    } catch {}
    server.close();
    await sleep(300);
    await rm(home, { recursive: true, force: true }).catch(() => {});
  };

  try {
    const wsUrl = await new Promise((resolveUrl, rejectUrl) => {
      let buf = '';
      const timer = setTimeout(() => rejectUrl(new Error('chrome failed to start')), 30_000);
      chrome.stderr.on('data', (d) => {
        buf += d;
        const m = buf.match(/listening on (ws:\S+)/);
        if (m) {
          clearTimeout(timer);
          resolveUrl(m[1]);
        }
      });
    });
    const ws = new WebSocket(wsUrl);
    await new Promise((r) => ws.addEventListener('open', r));

    let id = 0;
    let sid = '';
    const wait = new Map();
    ws.addEventListener('message', (e) => {
      const m = JSON.parse(e.data);
      if (m.id) {
        wait.get(m.id)?.(m);
        wait.delete(m.id);
      }
    });
    const send = (method, params = {}, s = sid) =>
      new Promise((ok, no) => {
        wait.set(++id, (m) => (m.error ? no(new Error(`${method}: ${m.error.message}`)) : ok(m.result)));
        ws.send(JSON.stringify({ id, method, params, ...(s ? { sessionId: s } : {}) }));
      });
    const ev = async (expression) => {
      const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
      if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? 'eval error');
      return r.result.value;
    };

    let pageTarget = null;
    for (let i = 0; i < 60 && !pageTarget; i++) {
      const { targetInfos } = await send('Target.getTargets', {}, '');
      pageTarget = targetInfos.find((t) => t.type === 'page');
      if (!pageTarget) await sleep(100);
    }
    if (!pageTarget) throw new Error('no chrome page target');
    sid = (await send('Target.attachToTarget', { targetId: pageTarget.targetId, flatten: true }, '')).sessionId;

    for (const d of ['Page', 'Runtime']) await send(`${d}.enable`);
    await send('Emulation.setDeviceMetricsOverride', {
      width: cfg.w,
      height: cfg.h,
      deviceScaleFactor: 1,
      mobile: cfg.h < 500,
    });
    if (cfg.h < 500) await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${watchClock})()` });

    const phone = cfg.h < 500;
    const query = `bot_books=fixed&seed=${cfg.seed}${phone ? '&layout=compact_touch' : ''}${cfg.fx ? `&${cfg.fx}` : ''}`;
    await send('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/?${query}` });

    const ui = (a) => ev(`window.__artificers_ui.act(${JSON.stringify(a)})`);
    const game = () => ev('window.__artificers_game.state()');
    const step = (n = 1) => ev(`window.__clock.step(${n})`);

    // Wait for WASM boot to enter manual rAF mode.
    for (const t = Date.now(); !(await ev('!!window.__artificers_ui && !document.getElementById("artificers-loading")').catch(() => false)); ) {
      if (Date.now() - t > 120_000) throw new Error('timed out waiting for game boot');
      await sleep(150);
    }
    await ev('window.__clock.setManual(true); window.__clock.setStep(16);');
    await step(4);

    const stepUntil = async (expr, what, maxSteps = 200) => {
      for (let i = 0; i < maxSteps; i++) {
        if (await ev(expr).catch(() => false)) return;
        await step(1);
      }
      throw new Error(`timed out stepping for ${what}`);
    };
    const node = (n) => `window.__artificers_ui.snapshot().nodes['${n}']`;
    const click = async (n) => {
      await stepUntil(`${node(n)}?.enabled`, n);
      await ui({ Click: n });
      await step(4);
    };
    const select = async (n, option) => {
      await stepUntil(`${node(n)}?.enabled`, n);
      await ui({ Select: { id: n, option } });
      await step(4);
    };

    await click('btn.welcome.guest');
    await click('station.hub.simulator');
    await click('btn.title.quick_duel');
    await select('select.lobby.map', cfg.map);
    await select('select.lobby.play_style', 'Live Trial');
    for (let n; (n = (await game()).lobby) < cfg.seats; ) {
      await click('btn.lobby.add_bot');
      if ((await game()).lobby === n) throw new Error(`no room for seat ${n + 1}`);
    }
    if (!(await ev(`${node('btn.lobby.start_match')}?.enabled`))) await click('btn.lobby.toggle_ready');
    await stepUntil(`${node('btn.lobby.start_match')}?.enabled`, 'start_match');

    // Align virtual clock to an exact shared timestamp before starting the match so globals.time matches.
    const alignMs = 1600;
    while ((await ev('window.__clock.now()')) < alignMs) {
      await step(1);
    }
    const startClock = await ev('window.__clock.now()');
    await ui({ Click: 'btn.lobby.start_match' });
    await ev(`window.__clock.setStep(${cfg.step})`);
    await stepUntil('(() => { const s = window.__artificers_game.state(); return s.running && !s.outcome; })()', 'match start');

    let dice = 7;
    const roll = () => (dice = (dice * 48271) % 2147483647) / 2147483647;
    const shotSet = new Set(cfg.shots);
    const meta = [];

    for (let f = 1; f <= cfg.frames; f++) {
      // Deterministic player cast on every 10th frame to exercise particles, orbs, halos, arcs, scorch.
      if (f % 10 === 5) {
        const ready = await ev(`(() => { const n = window.__artificers_ui.snapshot().nodes; return [0,1,2,3,4,5,6].filter((i) => n['btn.hud.spell.' + i]?.enabled); })()`);
        if (ready.length) {
          const slot = ready[Math.floor(f / 10) % ready.length];
          await ui({ Click: `btn.hud.spell.${slot}` });
          const x = Math.round(cfg.w * (0.25 + 0.4 * roll()));
          const y = Math.round(cfg.h * (0.25 + 0.3 * roll()));
          if (phone) {
            await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y }] });
            await step(1);
            await send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
          } else {
            await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y, button: 'none', buttons: 0, clickCount: 1 });
            await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', buttons: 1, clickCount: 1 });
            await step(1);
            await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', buttons: 0, clickCount: 1 });
          }
        }
      }
      await step(1);
      if (shotSet.has(f)) {
        const st = await game();
        const now = await ev('window.__clock.now()');
        await sleep(50);
        const png = Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64');
        const name = `frame-${String(f).padStart(3, '0')}.png`;
        await writeFile(join(outDir, name), png);
        meta.push({ frame: f, file: name, clock_ms: now, tick: st.tick, cast_seq: st.cast_seq });
      }
    }
    return { start_clock_ms: startClock, shots: meta };
  } finally {
    await cleanup();
  }
}

async function compareDirs(dirA, dirB) {
  const filesA = (await readdir(dirA)).filter((f) => f.endsWith('.png')).sort();
  const filesB = (await readdir(dirB)).filter((f) => f.endsWith('.png')).sort();
  if (JSON.stringify(filesA) !== JSON.stringify(filesB)) {
    throw new Error(`PNG file mismatch: ${filesA.join(',')} vs ${filesB.join(',')}`);
  }
  const results = [];
  for (const file of filesA) {
    const a = decodePng(await readFile(join(dirA, file)));
    const b = decodePng(await readFile(join(dirB, file)));
    results.push({ file, ...compareImages(a, b) });
  }
  return results;
}

if (fileURLToPath(import.meta.url) === resolve(process.argv[1] ?? '')) {
  const { opts, pos } = parseArgs(process.argv.slice(2));
  if (opts['compare-only']) {
    const [dirA, dirB] = pos;
    if (!dirA || !dirB) {
      console.error('usage: node scripts/compare-frames.mjs --compare-only dirA dirB');
      process.exit(2);
    }
    const results = await compareDirs(resolve(dirA), resolve(dirB));
    console.log(JSON.stringify(results, null, 2));
    process.exit(results.every((r) => r.diff_pixels === 0) ? 0 : 1);
  }

  if (!opts.a || !opts.b) {
    console.error('usage: node scripts/compare-frames.mjs --a distA --b distB --out outDir');
    process.exit(2);
  }
  const [w, h] = (opts.size ?? '640x360').split('x').map(Number);
  const out = resolve(opts.out ?? 'tests/out/frame-compare');
  const frames = Number(opts.frames ?? 60);
  const step = Number(opts.step ?? 100);
  const shots = (opts.shots ?? '12,24,40,56').split(',').map(Number);
  const cfg = {
    w,
    h,
    seats: Number(opts.seats ?? 6),
    map: opts.map ?? 'Sunken Orchard',
    seed: Number(opts.seed ?? 7),
    frames,
    step,
    shots,
    fx: opts.fx ?? 'rain=0&grain=0',
  };

  await mkdir(out, { recursive: true });
  const dirA = join(out, 'a');
  const dirB = join(out, 'b');
  const metaA = await captureVariant(resolve(opts.a), dirA, cfg);
  const metaB = await captureVariant(resolve(opts.b), dirB, cfg);
  const diffs = await compareDirs(dirA, dirB);
  const summary = { cfg, a: metaA, b: metaB, diffs };
  await writeFile(join(out, 'summary.json'), JSON.stringify(summary, null, 2));
  console.log(JSON.stringify(summary, null, 2));
  const ok = diffs.length > 0 && diffs.every((d) => d.diff_pixels === 0);
  process.exit(ok ? 0 : 1);
}
