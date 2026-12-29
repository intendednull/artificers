#!/usr/bin/env node
// Pixel-by-pixel visual parity check between two built web dist/ directories (or two PNG folders).
//
//   node scripts/compare-frames.mjs --a dist-before --b dist-after --out tests/out/frame-diff \
//        [--size 640x360] [--seats 6] [--map "Sunken Orchard"] [--seed 7] \
//        [--shots 60,180,300] [--align 200] [--fx "light=1&rain=0&grain=0"]
//
//   node scripts/compare-frames.mjs --compare-only dirA dirB
//
// Drives both builds through the same deterministic 6-seat Live Trial match with post-process
// rain and grain switched off by default, aligning total rendered frame count before match start
// so fixed-dt builds share an identical shader clock, then pauses at each frame in `--shots` to
// capture PNGs and compare every RGBA pixel. Exits non-zero on any pixel difference.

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
  const booleans = new Set(['compare-only']);
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a.startsWith('--')) {
      const k = a.slice(2);
      const next = argv[i + 1];
      if (booleans.has(k) || next === undefined || next.startsWith('--')) opts[k] = '1';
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
      diff_pct: 100,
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

// Injected before any game script runs: counts rendered rAF frames without disturbing boot,
// and supports exact pause/resume at either a total frame count (to align shader time) or
// a match frame count (to capture exact frames).
function watchFrames() {
  const R = (window.__cmp = {
    totalFrames: 0,
    match: false,
    matchFrames: 0,
    pauseTotalAt: 0,
    pauseMatchAt: 0,
    resumeCb: null,
  });
  let draws = 0;
  const G = WebGL2RenderingContext.prototype;
  for (const k of ['drawElements', 'drawArrays', 'drawElementsInstanced', 'drawArraysInstanced']) {
    const orig = G[k];
    G[k] = function (...a) {
      draws++;
      return orig.apply(this, a);
    };
  }
  const origRAF = window.requestAnimationFrame.bind(window);
  window.requestAnimationFrame = (cb) =>
    origRAF((t) => {
      if (R.pauseTotalAt && R.totalFrames >= R.pauseTotalAt) {
        R.resumeCb = cb;
        return;
      }
      if (R.match && R.pauseMatchAt && R.matchFrames >= R.pauseMatchAt) {
        R.resumeCb = cb;
        return;
      }
      const d0 = draws;
      try {
        return cb(t);
      } finally {
        if (draws !== d0) {
          R.totalFrames++;
          if (R.match) R.matchFrames++;
        }
      }
    });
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
    const phone = cfg.h < 500;
    await send('Emulation.setDeviceMetricsOverride', {
      width: cfg.w,
      height: cfg.h,
      deviceScaleFactor: 1,
      mobile: phone,
    });
    if (phone) await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${watchFrames})()` });

    const query = `bot_books=fixed&seed=${cfg.seed}${phone ? '&layout=compact_touch' : ''}${cfg.fx ? `&${cfg.fx}` : ''}`;
    await send('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/?${query}` });

    const ui = (a) => ev(`window.__artificers_ui.act(${JSON.stringify(a)})`);
    const game = () => ev('window.__artificers_game.state()');
    const until = async (expr, what, ms = 120_000) => {
      for (const t = Date.now(); !(await ev(expr).catch(() => false)); await sleep(150)) {
        if (Date.now() - t > ms) throw new Error(`timed out: ${what}`);
      }
    };
    const node = (n) => `window.__artificers_ui.snapshot().nodes['${n}']`;
    const click = async (n) => {
      await until(`${node(n)}?.enabled`, n);
      await ui({ Click: n });
      await sleep(400);
    };
    const select = async (n, option) => {
      await until(`${node(n)}?.enabled`, n);
      await ui({ Select: { id: n, option } });
      await sleep(400);
    };

    await until('!!window.__artificers_ui && !document.getElementById("artificers-loading")', 'game boot', 120_000);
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
    await until(`${node('btn.lobby.start_match')}?.enabled`, 'start_match');

    // Pause both builds at the exact same total rendered frame count before starting the match
    // so fixed-dt builds have bit-identical `globals.time` across every shader pass.
    const preFrames = await ev('window.__cmp.totalFrames');
    const alignAt = Math.max(cfg.align, preFrames + 2);
    await ev(`window.__cmp.pauseTotalAt = ${alignAt}`);
    await until('window.__cmp.resumeCb !== null', `align at frame ${alignAt}`, 60_000);

    const targets = [...cfg.shots].sort((a, b) => a - b);
    await ui({ Click: 'btn.lobby.start_match' });
    await ev(`(() => {
      const R = window.__cmp;
      R.pauseTotalAt = 0;
      R.match = true;
      R.matchFrames = 0;
      R.pauseMatchAt = ${targets[0]};
      const cb = R.resumeCb;
      R.resumeCb = null;
      if (cb) window.requestAnimationFrame(cb);
    })()`);

    const meta = [];
    for (let i = 0; i < targets.length; i++) {
      const target = targets[i];
      await until(`window.__cmp.matchFrames >= ${target} && window.__cmp.resumeCb !== null`, `frame ${target}`, 120_000);
      await sleep(50);
      const st = await game();
      const totalFrames = await ev('window.__cmp.totalFrames');
      const png = Buffer.from((await send('Page.captureScreenshot', { format: 'png' })).data, 'base64');
      const name = `frame-${String(target).padStart(3, '0')}.png`;
      await writeFile(join(outDir, name), png);
      meta.push({
        frame: target,
        total_frames: totalFrames,
        file: name,
        tick: st.tick,
        state_hash: st.state_hash,
        cast_seq: st.cast_seq,
      });
      if (i + 1 < targets.length) {
        await ev(`(() => {
          const R = window.__cmp;
          R.pauseMatchAt = ${targets[i + 1]};
          const cb = R.resumeCb;
          R.resumeCb = null;
          if (cb) window.requestAnimationFrame(cb);
        })()`);
      }
    }
    return { pre_lobby_frames: preFrames, aligned_start_frame: alignAt, shots: meta };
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
  const shots = (opts.shots ?? '60,180,300').split(',').map(Number);
  const cfg = {
    w,
    h,
    seats: Number(opts.seats ?? 6),
    map: opts.map ?? 'Sunken Orchard',
    seed: Number(opts.seed ?? 7),
    shots,
    align: Number(opts.align ?? 250),
    fx: opts.fx ?? 'light=1&rain=0&grain=0',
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
