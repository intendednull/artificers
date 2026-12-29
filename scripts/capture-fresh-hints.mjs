#!/usr/bin/env node
// Captures before/after screenshots for fix/fresh-hints:
// 1. Phone (844x390, safe area 0/44/16/44): holding a spell on cooldown while it finishes cooling.
// 2. Desktop Runic Anvil (1280x720 and 1920x1080): longest profile notice (95 chars).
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
  const x = spawn(bin, ['-displayfd', '3', '-screen', '0', '1920x1200x24', '-nolisten', 'tcp'], {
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
  const game = () => evaluate('window.__artificers_game.state()');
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
  const advance = (ms) => ui('cmd', { advance: ms });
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
  return { send, evaluate, until, ui, game, synced, touch, node, hit, on, advance, shot, close };
}

function overlap(a, b) {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

async function capturePhoneCase(tag, baseUrl, display, outDir) {
  const page = await openPage({
    label: `phone-${tag}`,
    baseUrl,
    width: 844,
    height: 390,
    mobile: true,
    display,
  });
  try {
    await page.ui('cmd', { safe_area: { top: 0, right: 44, bottom: 16, left: 44 } });
    await page.synced(2);
    await page.hit('station.hub.simulator');
    await page.hit('btn.title.sandbox');
    await page.on('screen.match_hud');
    await page.synced(4);

    // Turn cooldowns ON in Practice so casting puts the spell on a real live cooldown.
    let snap = await page.ui('snapshot');
    if (snap.nodes['toggle.sandbox.no_cooldowns']?.selected) {
      await page.ui('act', { Click: 'toggle.sandbox.no_cooldowns' });
      await page.synced(4);
    }
    await page.ui('cmd', { manual_clock: true });
    await page.synced(4);
    for (let i = 0; i < 4; i++) {
      await page.advance(100);
      await page.synced(1);
    }

    // Cast a spell that enters a multi-second cooldown (try slots 2, 1, 3, 4, 0).
    let spellId = null;
    let chipsCooling = [];
    for (const slot of [2, 1, 3, 4, 0]) {
      const id = `btn.hud.spell.${slot}`;
      snap = await page.ui('snapshot');
      if (!snap.nodes[id]?.enabled) continue;
      await page.hit(id);
      const beforeSeq = (await page.game()).cast_seq;
      const from = { x: 380, y: 110 };
      await page.touch('touchStart', [from]);
      await page.synced(1);
      await page.advance(32);
      await page.touch('touchMove', [{ x: from.x - 80, y: from.y + 10 }]);
      await page.synced(1);
      await page.advance(300);
      await page.touch('touchEnd', []);
      await page.synced(2);
      await page.until(async () => {
        if ((await page.game()).cast_seq > beforeSeq) return true;
        await page.advance(16);
        await page.synced(1);
      }, `${id} cast never fired`);
      await page.advance(32);
      await page.synced(2);
      const chips = (await page.ui('snapshot')).nodes[id]?.tooltip?.chips ?? [];
      if (chips.some((c) => /Ready in|Cooldown|Cooling/.test(c))) {
        spellId = id;
        chipsCooling = chips;
        break;
      }
    }
    if (!spellId) {
      throw Error(`phone-${tag}: no spell entered cooldown after casting`);
    }

    // Put finger DOWN on the cooling spell and hold until the mobile inspect strip opens.
    const bounds = (await page.ui('snapshot')).nodes[spellId].bounds;
    const holdPt = { x: bounds.x + bounds.w / 2, y: bounds.y + bounds.h / 2 };
    await page.touch('touchStart', [holdPt]);
    for (let i = 0; i < 60; i++) {
      await page.synced(1);
      const v = await page.ui('view');
      if (v.active_tooltip?.startsWith(`${spellId}:`)) break;
    }
    const v0 = await page.ui('view');
    if (!v0.active_tooltip?.startsWith(`${spellId}:`)) {
      throw Error(`phone-${tag}: inspect strip did not open for ${spellId} (got ${v0.active_tooltip})`);
    }
    await page.synced(3);
    const f0 = join(outDir, `case1-phone-${tag}-t0-cooling.png`);
    await page.shot(f0);

    // Keep finger DOWN while advancing sim time until the spell's cooldown finishes (Ready).
    let ready = false;
    for (let i = 0; i < 120; i++) {
      await page.advance(200);
      await page.synced(1);
      const chips = (await page.ui('snapshot')).nodes[spellId]?.tooltip?.chips ?? [];
      if (chips.includes('Ready')) {
        ready = true;
        break;
      }
    }
    if (!ready) {
      throw Error(`phone-${tag}: ${spellId} never returned to Ready`);
    }
    await page.synced(4);
    const v1 = await page.ui('view');
    const chipsReady = (await page.ui('snapshot')).nodes[spellId]?.tooltip?.chips ?? [];
    const f1 = join(outDir, `case1-phone-${tag}-t1-ready.png`);
    await page.shot(f1);
    await page.touch('touchEnd', []);

    return {
      spellId,
      active_t0: v0.active_tooltip,
      active_t1: v1.active_tooltip,
      chips_t0: chipsCooling,
      chips_t1: chipsReady,
      files: [f0, f1],
    };
  } finally {
    await page.close();
  }
}

async function captureAnvilCase(tag, baseUrl, width, height, display, outDir) {
  const page = await openPage({
    label: `anvil-${width}x${height}-${tag}`,
    baseUrl,
    width,
    height,
    mobile: false,
    display,
  });
  try {
    await page.hit('station.hub.crafting');
    await page.on('screen.spellcraft');
    await page.synced(4);
    await page.ui('act', { Profile: { Notice: LONGEST_NOTICE } });
    await page.synced(5);

    const snap = await page.ui('snapshot');
    const toast = snap.nodes['toast.profile.notice']?.bounds;
    if (!toast) throw Error(`anvil-${width}x${height}-${tag}: missing toast.profile.notice bounds`);

    const overlaps = [];
    for (const [id, n] of Object.entries(snap.nodes)) {
      if (id === 'toast.profile.notice' || !n.bounds) continue;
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
      if (prot && overlap(toast, n.bounds)) overlaps.push(id);
    }

    const file = join(outDir, `case2-anvil-${width}x${height}-${tag}.png`);
    await page.shot(file);
    if (tag === 'after' && overlaps.length > 0) {
      throw Error(`anvil-${width}x${height}-after overlapped: ${overlaps.join(', ')}`);
    }
    if (tag === 'before' && overlaps.length === 0) {
      throw Error(`anvil-${width}x${height}-before unexpectedly had 0 overlaps`);
    }
    return { toast, overlaps, file };
  } finally {
    await page.close();
  }
}

await mkdir(opt.out, { recursive: true });
const display = await startXvfb();
const beforeUrl = await serve(opt.before);
const afterUrl = await serve(opt.after);

const summary = {
  phone: {
    before: await capturePhoneCase('before', beforeUrl, display, opt.out),
    after: await capturePhoneCase('after', afterUrl, display, opt.out),
  },
  anvil: {
    '1280x720': {
      before: await captureAnvilCase('before', beforeUrl, 1280, 720, display, opt.out),
      after: await captureAnvilCase('after', afterUrl, 1280, 720, display, opt.out),
    },
    '1920x1080': {
      before: await captureAnvilCase('before', beforeUrl, 1920, 1080, display, opt.out),
      after: await captureAnvilCase('after', afterUrl, 1920, 1080, display, opt.out),
    },
  },
};

await writeFile(join(opt.out, 'summary.json'), JSON.stringify(summary, null, 2) + '\n');
console.log(JSON.stringify(summary, null, 2));
