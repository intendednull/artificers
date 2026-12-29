#!/usr/bin/env node
// Captures before/after screenshots for the fix/fresh-hints review pass:
// 2. Phone strip growth (640x360 with 59 px cutouts): short -> grown -> overflow shortening,
//    comparing previous fixed-height clipping (a0ad0f1a) vs auto-height + post-wrap shortening.
// 3. Desktop Runic Anvil at 2560x1080 with three simultaneous notices:
//    comparing a0ad0f1a vs fallback below books / newest-only queue.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { mkdir, mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { extname, join, resolve, sep } from 'node:path';
import { parseArgs } from 'node:util';
import { acceptWelcome } from './welcome-e2e.mjs';

const { values: opt } = parseArgs({
  options: {
    before: { type: 'string' },
    after: { type: 'string' },
    out: { type: 'string', default: 'pictures' },
  },
});
if (!opt.before || !opt.after) {
  console.error('usage: capture-fresh-hints.mjs --before DIST --after DIST [--out DIR]');
  process.exit(2);
}

const LONGEST_NOTICE =
  'You have 128 saved books, and that is all the space there is. Remove one of them to make room.';
const MIME = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
  '.css': 'text/css',
  '.json': 'application/json',
  '.ttf': 'font/ttf',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.webp': 'image/webp',
  '.ico': 'image/x-icon',
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const cleanups = [];
const cleanup = () => {
  while (cleanups.length) {
    try {
      cleanups.pop()();
    } catch {
      // already gone
    }
  }
};
process.on('exit', cleanup);
for (const sig of ['SIGINT', 'SIGTERM', 'SIGHUP']) {
  process.on(sig, () => process.exit(1));
}

async function startXvfb() {
  const bin = process.env.XVFB || 'Xvfb';
  const x = spawn(bin, ['-displayfd', '3', '-screen', '0', '2560x1440x24', '-nolisten', 'tcp'], {
    stdio: ['ignore', 'ignore', 'ignore', 'pipe'],
  });
  cleanups.push(() => x.kill());
  return new Promise((done, fail) => {
    x.stdio[3].once('data', (data) => done(`:${String(data).trim()}`));
    x.once('error', fail);
    x.once('exit', () => fail(Error('Xvfb did not start')));
  });
}

async function serve(dist) {
  const root = resolve(dist);
  const server = createServer(async (req, res) => {
    const path = join(root, decodeURIComponent(new URL(req.url, 'http://x').pathname));
    try {
      if (path !== root && !path.startsWith(root + sep)) throw Error('outside dist');
      const file = path.endsWith(sep) ? join(path, 'index.html') : path;
      res
        .writeHead(200, { 'content-type': MIME[extname(file)] ?? 'application/octet-stream' })
        .end(await readFile(file));
    } catch {
      res.writeHead(404).end();
    }
  });
  await new Promise((done) => server.listen(0, '127.0.0.1', done));
  cleanups.push(() => server.close());
  return `http://127.0.0.1:${server.address().port}/index.html`;
}

async function openPage({ label, baseUrl, width, height, mobile, display }) {
  const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
  if (!browsers) throw Error('PLAYWRIGHT_BROWSERS_PATH unset');
  const chrome = join(
    browsers,
    (await readdir(browsers)).find((d) => d.startsWith('chromium-')),
    'chrome-linux64',
    'chrome',
  );
  const profile = await mkdtemp(join(tmpdir(), 'fresh-hints-'));
  const proc = spawn(
    chrome,
    [
      '--mute-audio',
      '--remote-debugging-port=0',
      `--user-data-dir=${profile}`,
      `--window-size=${width},${height}`,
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
      '--disable-software-rasterizer',
      '--disable-gpu-compositing',
      '--num-raster-threads=1',
      '--renderer-process-limit=2',
      'about:blank',
    ],
    {
      env: { ...process.env, DISPLAY: display, LIBGL_ALWAYS_SOFTWARE: '1', LP_NUM_THREADS: '3' },
      stdio: ['ignore', 'ignore', 'pipe'],
      detached: true,
    },
  );
  const killProc = () => {
    try {
      process.kill(-proc.pid, 'SIGKILL');
    } catch {
      // gone
    }
  };
  cleanups.push(killProc);

  const socket = await new Promise((done, fail) => {
    let text = '';
    proc.stderr.on('data', (d) => {
      text += d;
      const m = text.match(/DevTools listening on (ws:\/\/\S+)/);
      if (m) done(m[1]);
    });
    proc.once('exit', () => fail(Error(`${label}: browser exited:\n${text}`)));
  });

  const ws = new WebSocket(socket);
  await new Promise((done, fail) => {
    ws.onopen = done;
    ws.onerror = fail;
  });
  let next = 1;
  let session;
  const waiting = new Map();
  ws.onmessage = ({ data }) => {
    const m = JSON.parse(data);
    waiting.get(m.id)?.(m);
    waiting.delete(m.id);
  };
  const send = (method, params = {}, sessionId = session) =>
    new Promise((done, fail) => {
      const id = next++;
      const timer = setTimeout(() => fail(Error(`${label}: ${method} timed out`)), 60000);
      waiting.set(id, (m) => {
        clearTimeout(timer);
        m.error ? fail(Error(`${method}: ${m.error.message}`)) : done(m.result);
      });
      ws.send(JSON.stringify({ id, method, params, ...(sessionId ? { sessionId } : {}) }));
    });

  const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
  ({ sessionId: session } = await send('Target.attachToTarget', { targetId, flatten: true }));
  await send('Runtime.enable');
  await send('Page.enable');
  await send('Emulation.setDeviceMetricsOverride', {
    width,
    height,
    deviceScaleFactor: 1,
    mobile,
  });
  if (mobile) {
    await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  }
  const url = `${baseUrl}?bot_books=fixed${mobile ? '&layout=compact_touch' : ''}`;
  await send('Page.navigate', { url });

  const evaluate = async (expression) => {
    const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) {
      throw Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
    }
    return r.result.value;
  };
  const until = async (test, why, ms = 60000) => {
    for (const end = Date.now() + ms; Date.now() < end; await sleep(20)) {
      const v = await test();
      if (v) return v;
    }
    throw Error(`${label}: ${why}`);
  };
  const ui = (method, value) =>
    evaluate(`window.__artificers_ui.${method}(${value === undefined ? '' : JSON.stringify(value)})`);
  const synced = async (frames = 2) => {
    const from = (await ui('view')).frame;
    await until(async () => {
      const v = await ui('view');
      return v.synced && v.frame >= from + frames;
    }, 'page stopped drawing');
  };
  const mouse = (type, p) =>
    send('Input.dispatchMouseEvent', {
      type,
      ...p,
      button: type === 'mouseMoved' ? 'none' : 'left',
      buttons: type === 'mousePressed' ? 1 : 0,
      clickCount: 1,
    });
  const touch = (type, points) =>
    send('Input.dispatchTouchEvent', { type, touchPoints: points.map((p) => ({ ...p, id: 1 })) });
  const node = (id) =>
    until(async () => {
      const n = (await ui('snapshot')).nodes[id];
      return n?.bounds && n.enabled && n;
    }, `${id} missing`);
  const hit = async (id) => {
    const { x, y, w, h } = (await node(id)).bounds;
    const p = { x: x + w / 2, y: y + h / 2 };
    if (mobile) {
      await Promise.all([touch('touchStart', [p]), touch('touchEnd', [])]);
    } else {
      await mouse('mouseMoved', p);
      await synced(1);
      await mouse('mousePressed', p);
      await synced(1);
      await mouse('mouseReleased', p);
    }
    await synced(2);
  };
  const on = (screen) =>
    until(async () => (await ui('snapshot')).active_screen === screen, `never reached ${screen}`);
  const shot = async (file) => {
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    await writeFile(file, Buffer.from(data, 'base64'));
  };

  await until(
    () =>
      evaluate(
        '!!window.__artificers_ui && !document.getElementById("artificers-loading")',
      ).catch(() => false),
    'game never started',
    180000,
  );
  await acceptWelcome({ send, evaluate, mobile });
  await synced(3);

  const close = async () => {
    killProc();
    ws.close();
    await sleep(200);
    await rm(profile, { recursive: true, force: true }).catch(() => {});
  };
  return { send, evaluate, until, ui, synced, touch, node, hit, on, shot, close };
}

function overlap(a, b) {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

async function capturePhoneGrowth(tag, baseUrl, display, outDir) {
  const page = await openPage({
    label: `phone-growth-${tag}`,
    baseUrl,
    width: 640,
    height: 360,
    mobile: true,
    display,
  });
  try {
    await page.ui('cmd', { safe_area: { top: 0, right: 59, bottom: 16, left: 59 } });
    await page.synced(2);
    await page.hit('station.hub.simulator');
    await page.hit('btn.title.sandbox');
    await page.on('screen.match_hud');
    await page.ui('cmd', { manual_clock: true });
    await page.synced(4);

    // Start with a short 1-line watcher tooltip, hold finger on btn.hud.watchers.
    await page.ui('act', { Watchers: ['Alice', 'Bob'] });
    await page.synced(4);
    const bounds = (await page.node('btn.hud.watchers')).bounds;
    const holdPt = { x: bounds.x + bounds.w / 2, y: bounds.y + bounds.h / 2 };
    await page.touch('touchStart', [holdPt]);
    for (let i = 0; i < 60; i++) {
      await page.synced(1);
      const v = await page.ui('view');
      if (v.tooltip?.startsWith('btn.hud.watchers:')) break;
    }
    const v0 = await page.ui('view');
    if (!v0.tooltip?.startsWith('btn.hud.watchers:')) {
      throw Error(`phone-growth-${tag}: inspect strip did not open (got ${v0.tooltip})`);
    }
    await page.synced(3);
    const fShort = join(outDir, `case2-phone-growth-${tag}-short.png`);
    await page.shot(fShort);

    // Grow text to 18 watchers while finger rests (old clips; new grows freely on the free side).
    const medium = [
      'Alice', 'Bob', 'Clara', 'Darius', 'Elena', 'Felix', 'Greta', 'Hector', 'Iris',
      'Jasper', 'Kira', 'Lukas', 'Maren', 'Nolan', 'Orla', 'Petra', 'Quinn', 'Rowan',
    ];
    await page.ui('act', { Watchers: medium });
    await page.synced(5);
    const fGrown = join(outDir, `case2-phone-growth-${tag}-grown.png`);
    await page.shot(fGrown);

    // Overflow the 360px screen with 90 watchers -> shortens after wrapping with "...".
    const huge = Array.from({ length: 90 }, (_, i) => `WatcherName${String(i + 1).padStart(2, '0')}`);
    await page.ui('act', { Watchers: huge });
    await page.synced(10);
    const fOverflow = join(outDir, `case2-phone-growth-${tag}-overflow.png`);
    await page.shot(fOverflow);
    await page.touch('touchEnd', []);

    return {
      tooltip: (await page.ui('view')).tooltip,
      files: [fShort, fGrown, fOverflow],
    };
  } finally {
    await page.close();
  }
}

async function captureAnvil2560(tag, baseUrl, display, outDir) {
  const page = await openPage({
    label: `anvil-2560x1080-${tag}`,
    baseUrl,
    width: 2560,
    height: 1080,
    mobile: false,
    display,
  });
  try {
    await page.hit('station.hub.crafting');
    await page.on('screen.spellcraft');
    await page.synced(4);

    await page.ui('act', '"LateReturn"');
    await page.ui('act', {
      ReplayImportFailed: 'Not a valid replay code (expected arrp1.… container)',
    });
    await page.ui('act', { Profile: { Notice: LONGEST_NOTICE } });
    await page.synced(8);

    const snap = await page.ui('snapshot');
    const toastIds = Object.keys(snap.nodes).filter((id) => id.startsWith('toast.'));
    if (toastIds.length !== 3) {
      throw Error(`anvil-2560x1080-${tag}: expected 3 active toasts, got ${toastIds.join(', ')}`);
    }
    const toasts = Object.entries(snap.nodes)
      .filter(([id, n]) => id.startsWith('toast.') && n.bounds)
      .map(([id, n]) => ({ id, bounds: n.bounds }));
    const testboxY = snap.nodes['canvas.craft.testbox']?.bounds?.y ?? 0;

    const overlaps = [];
    const aboveTestbox = [];
    for (const { id: tid, bounds: tb } of toasts) {
      if (tb.y + tb.h <= testboxY + 2) aboveTestbox.push({ id: tid, bounds: tb, testboxY });
      for (const [id, n] of Object.entries(snap.nodes)) {
        if (id.startsWith('toast.') || !n.bounds) continue;
        const prot =
          id.startsWith('card.craft.rune.') ||
          id.startsWith('slot.craft.rune.') ||
          id.startsWith('meter.craft.') ||
          id.startsWith('readout.craft.') ||
          id === 'canvas.craft.testbox' ||
          id === 'btn.craft.testbox_reset' ||
          id.startsWith('tab.craft.') ||
          id.startsWith('filter.craft.') ||
          id.startsWith('btn.craft.');
        if (prot && overlap(tb, n.bounds)) overlaps.push(`${tid} -> ${id}`);
      }
    }

    const file = join(outDir, `case3-anvil-2560x1080-3notices-${tag}.png`);
    await page.shot(file);
    if (tag === 'after') {
      if (toasts.length === 0) throw Error('anvil-2560x1080-after: no visible toasts');
      if (overlaps.length > 0) throw Error(`anvil-2560x1080-after overlaps: ${overlaps.join(', ')}`);
      if (aboveTestbox.length > 0) {
        throw Error(`anvil-2560x1080-after placed above testbox: ${JSON.stringify(aboveTestbox)}`);
      }
    }
    return { toasts, testboxY, overlaps, aboveTestbox, file };
  } finally {
    await page.close();
  }
}

await mkdir(opt.out, { recursive: true });
const display = await startXvfb();
const beforeUrl = await serve(opt.before);
const afterUrl = await serve(opt.after);

try {
  console.error('[capture] phone growth before (a0ad0f1a)...');
  const phoneBefore = await capturePhoneGrowth('before', beforeUrl, display, opt.out);
  console.error('[capture] phone growth after (HEAD)...');
  const phoneAfter = await capturePhoneGrowth('after', afterUrl, display, opt.out);
  console.error('[capture] anvil 2560x1080 3 notices before (a0ad0f1a)...');
  const anvilBefore = await captureAnvil2560('before', beforeUrl, display, opt.out);
  console.error('[capture] anvil 2560x1080 3 notices after (HEAD)...');
  const anvilAfter = await captureAnvil2560('after', afterUrl, display, opt.out);

  const summary = {
    phone_growth: { before: phoneBefore, after: phoneAfter },
    anvil_2560x1080_three_notices: { before: anvilBefore, after: anvilAfter },
  };
  await writeFile(join(opt.out, 'summary.json'), JSON.stringify(summary, null, 2) + '\n');
  console.log(JSON.stringify(summary, null, 2));
} finally {
  cleanup();
}
process.exit(0);
