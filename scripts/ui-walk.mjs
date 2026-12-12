#!/usr/bin/env node
// Browser UI walker (tech §10.2): runs tests/ui/suite_*.json against the trunk build in headless
// Chromium, acting through REAL pointer and keyboard events at each node's on-screen rect (read
// from window.__brimstroke_ui), and checking expectations with the same Rust `walk::check` the
// headless walker uses. No npm packages: Chrome DevTools Protocol over the built-in WebSocket.
//
//   scripts/ui-walk.mjs                                  all suites, 1280x720
//   scripts/ui-walk.mjs --size 1920x1080 tests/ui/suite_a_title_settings.json
//   scripts/ui-walk.mjs --shots tests/out/ui             screenshot every new screen/modal/error state
//   scripts/ui-walk.mjs --mobile [--size WxH] [--safe-area t,r,b,l]   mobile CompactTouch suites (844x390 & 800x360)
//   scripts/ui-walk.mjs --relay                          tests/ui/relay/ suites against the real relay
//   scripts/ui-walk.mjs --e2e [--shots DIR] [--full]     two browser contexts play a relay match
//   scripts/ui-walk.mjs --p2p [--shots DIR]              two browser contexts play a serverless P2P match
//
// --relay / --e2e start scripts/relay-local.sh (two relays + the fly-replay dev proxy on :18080,
// serving dist/) unless one already answers on :18080, and load the page from the proxy so the
// client's relay URL (the page origin) is the real one. --e2e: one page creates a room, the other
// joins by code, they play over the relay (casting through the game bridge), the guest's socket
// is dropped mid-match and must reconnect, then the guest forfeits (--full: play to the natural
// end); both pages must end with the same outcome and confirmed turn hash.
//
// Needs `trunk build` first (dist/), and $PLAYWRIGHT_BROWSERS_PATH from the flake (`nix develop`).
//
// Time: the walker takes the model clock (`cmd({manual_clock: true})`) so `tick` and `wait`
// advance simulated time exactly as the headless walker does; input is still real.
// Reports per suite: pass/fail with the failing step, then UI-2 coverage, UI-8 layout findings
// (bounds outside the viewport, overlapping actionable nodes) and UI-10 console errors.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { readFile, mkdtemp, writeFile, readdir, mkdir } from 'node:fs/promises';
import { join, extname, dirname, basename } from 'node:path';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..');
const argv = process.argv.slice(2);
const opt = {};
const files = [];
for (let i = 0; i < argv.length; i++) {
  if (argv[i].startsWith('--')) {
    const k = argv[i].slice(2);
    const v = argv[i + 1] && !argv[i + 1].startsWith('--') ? argv[++i] : '1';
    opt[k] = v;
  } else files.push(argv[i]);
}
const [W, H] = (opt.size ?? (opt.mobile ? '844x390' : '1280x720')).split('x').map(Number);
const shotDir = opt.shots ?? null;
const STEP_TIMEOUT = Number(opt['step-timeout'] ?? 20) * 1000;
const FRAME_MS = 16;
const WAIT_TIMEOUT_MS = 5000;
const mobile = !!opt.mobile;
const e2e = !!opt.e2e;
const p2p = !!opt.p2p;
const relay = !!opt.relay || e2e;
const safeArea = opt['safe-area']
  ? (() => {
      const [top = 0, right = 0, bottom = 0, left = 0] = opt['safe-area'].split(',').map(Number);
      return { top, right, bottom, left };
    })()
  : { top: 0, right: 0, bottom: 0, left: 0 };
// RELAY_ORIGIN points --relay/--e2e at an already-running relay (e.g. https://<app>.fly.dev for the post-deploy
// check); CHROME_HOST_RULES (e.g. "MAP <app>.fly.dev 1.2.3.4") pins DNS for Chromium when the local resolver lags.
const RELAY = process.env.RELAY_ORIGIN ?? 'http://127.0.0.1:18080';
const external = !!process.env.RELAY_ORIGIN;

if (files.length === 0 && mobile) {
  for (const f of (await readdir(join(repo, 'tests/ui/mobile'))).sort())
    if (/^suite_.*\.json$/.test(f)) files.push(join(repo, 'tests/ui/mobile', f));
} else if (files.length === 0 && relay) {
  for (const f of (await readdir(join(repo, 'tests/ui/relay'))).sort())
    if (/^suite_.*\.json$/.test(f)) files.push(join(repo, 'tests/ui/relay', f));
} else if (files.length === 0) {
  for (const f of (await readdir(join(repo, 'tests/ui'))).sort())
    if (/^suite_.*\.json$/.test(f)) files.push(join(repo, 'tests/ui', f));
  // Real services (local RoomCore + lockstep sim + bots): browser-only suites.
  for (const f of (await readdir(join(repo, 'tests/ui/real'))).sort())
    if (/^suite_.*\.json$/.test(f)) files.push(join(repo, 'tests/ui/real', f));
}

// --- Static server for dist/.
const root = join(repo, 'dist');
const mime = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css' };
const server = createServer(async (req, res) => {
  const path = join(root, decodeURIComponent(new URL(req.url, 'http://x').pathname));
  try {
    const file = path.endsWith('/') ? join(path, 'index.html') : path;
    const body = await readFile(file);
    res.writeHead(200, { 'content-type': mime[extname(file)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const port = server.address().port;

// --- The real relay (tech §4.5 local verification).
const healthy = () => fetch(`${RELAY}/healthz`).then((r) => r.ok, () => false);
let relayProc = null;
if (relay && !external && !(await healthy())) {
  relayProc = spawn(join(repo, 'scripts/relay-local.sh'), [], { cwd: repo, stdio: ['ignore', 'inherit', 'inherit'], detached: true });
  const t0 = Date.now();
  while (!(await healthy())) {
    if (relayProc.exitCode !== null) throw new Error('relay-local.sh exited');
    if (Date.now() - t0 > 600_000) throw new Error('relay never became healthy on :18080');
    await new Promise((r) => setTimeout(r, 500));
  }
}
const stopRelay = () => { if (relayProc) try { process.kill(-relayProc.pid, 'SIGTERM'); } catch {} };
process.on('exit', stopRelay);
const baseUrl = relay ? `${RELAY}/index.html` : `http://127.0.0.1:${port}/index.html`;
const pageUrl = mobile ? `${baseUrl}?layout=compact_touch` : baseUrl;

// --- Chromium over CDP.
const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset: run inside `nix develop`');
const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
const profile = await mkdtemp(join(tmpdir(), 'ui-walk-'));
const chromeArgs = [
  '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
  `--window-size=${W},${H}`, '--no-first-run', '--no-default-browser-check',
  '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
  '--disable-backgrounding-occluded-windows',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader',
];
if (p2p && !opt.mdns) chromeArgs.push('--disable-features=WebRtcHideLocalIpsWithMdns');
if (process.env.CHROME_HOST_RULES) chromeArgs.push(`--host-resolver-rules=${process.env.CHROME_HOST_RULES}`);
const proc = spawn(chrome, [...chromeArgs, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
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
const consoleErrors = [];
ws.addEventListener('message', (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  } else if (msg.method === 'Runtime.consoleAPICalled') {
    const text = msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').replace(/%c/g, '');
    if (msg.params.type === 'error' || /panicked|^\s*ERROR\b/.test(text)) consoleErrors.push(text.slice(0, 400));
    if (opt.verbose) console.log(`[page] ${text}`);
  } else if (msg.method === 'Runtime.exceptionThrown') {
    const d = msg.params.exceptionDetails;
    const text = d.exception?.description ?? d.text;
    // winit uses an exception for control flow on the web; not an error.
    if (!/Using exceptions for control flow/.test(text)) consoleErrors.push(`exception: ${text}`.slice(0, 400));
  }
});
let session;
const send = (method, params = {}, sid = session) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    const t = setTimeout(() => reject(new Error(`CDP ${method} timed out`)), STEP_TIMEOUT);
    pending.set(id, (m) => {
      clearTimeout(t);
      m.error ? reject(new Error(`${method}: ${m.error.message}`)) : resolve(m.result);
    });
    ws.send(JSON.stringify({ id, method, params, ...(sid ? { sessionId: sid } : {}) }));
  });

const { targetId } = await send('Target.createTarget', { url: 'about:blank' });
({ sessionId: session } = await send('Target.attachToTarget', { targetId, flatten: true }));
await send('Runtime.enable');
await send('Page.enable');
await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false });
if (!e2e && !p2p) await send('Page.navigate', { url: pageUrl });

const evaluate = async (expr, sid = session) => {
  const r = await send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true }, sid);
  if (r.exceptionDetails) throw new Error(`page: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
  return r.result.value;
};
const ui = (method, arg) =>
  evaluate(`window.__brimstroke_ui.${method}(${arg === undefined ? '' : JSON.stringify(arg)})`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

if (e2e) {
  const { runE2e } = await import('./relay-e2e.mjs');
  let code = 1;
  try {
    code = await runE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H });
  } finally {
    ws.close();
    proc.kill();
    server.close();
    stopRelay();
  }
  process.exit(code);
}
if (p2p) {
  const { runP2pE2e } = await import('./p2p-e2e.mjs');
  let code = 1;
  try {
    code = await runP2pE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H });
  } finally {
    ws.close();
    proc.kill();
    server.close();
    stopRelay();
  }
  process.exit(code);
}

// Wait for the bridge and the first laid-out frame.
{
  const t0 = Date.now();
  while (!(await evaluate('!!window.__brimstroke_ui').catch(() => false))) {
    if (Date.now() - t0 > 180_000) throw new Error('bridge never appeared');
    await sleep(250);
  }
}

/** Waits until the view has drawn and measured the current snapshot (two frames after input). */
async function synced() {
  const f0 = (await ui('view')).frame;
  const t0 = Date.now();
  for (;;) {
    const v = await ui('view');
    if (v.synced && v.frame >= f0 + 2) return v;
    if (Date.now() - t0 > STEP_TIMEOUT) throw new Error('view never synced');
    await sleep(8);
  }
}

// --- Real input.
const center = (b) => ({ x: b.x + b.w / 2, y: b.y + b.h / 2 });
let mods = 0;
const mouse = (type, p, extra = {}) =>
  send('Input.dispatchMouseEvent', { type, x: p.x, y: p.y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, modifiers: mods, ...extra });
async function click(p) {
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, modifiers: mods });
  await synced();
  await mouse('mousePressed', p);
  await synced();
  await mouse('mouseReleased', p);
  await synced();
}
async function path(points) {
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: points[0].x, y: points[0].y });
  await synced();
  await mouse('mousePressed', points[0]);
  await synced();
  for (const p of points.slice(1)) {
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'left', buttons: 1 });
    await synced();
  }
  await mouse('mouseReleased', points.at(-1));
  await synced();
}
const KEYS = {
  Escape: ['Escape', 27], Enter: ['Enter', 13], Space: [' ', 32], Comma: [',', 188], Period: ['.', 190],
  BracketLeft: ['[', 219], BracketRight: [']', 221], Backspace: ['Backspace', 8], Tab: ['Tab', 9],
  ShiftLeft: ['Shift', 16], ControlLeft: ['Control', 17],
};
function keyInfo(code) {
  if (KEYS[code]) return { key: KEYS[code][0], vk: KEYS[code][1] };
  let m;
  if ((m = code.match(/^Key([A-Z])$/))) return { key: m[1].toLowerCase(), vk: m[1].charCodeAt(0), text: m[1].toLowerCase() };
  if ((m = code.match(/^Digit([0-9])$/))) return { key: m[1], vk: m[1].charCodeAt(0), text: m[1] };
  return { key: code, vk: 0 };
}
async function keyEvent(type, code, text) {
  const k = keyInfo(code);
  await send('Input.dispatchKeyEvent', {
    type, code, key: text ?? k.key, windowsVirtualKeyCode: k.vk, modifiers: mods,
    ...(type === 'keyDown' && (text ?? k.text) && !(mods & 2) ? { text: text ?? k.text } : {}),
  });
}
async function press(combo) {
  const parts = combo.split('+');
  const code = parts.pop();
  for (const m of parts) {
    const mc = m === 'Ctrl' ? 'ControlLeft' : 'ShiftLeft';
    mods |= m === 'Ctrl' ? 2 : 8;
    await keyEvent('rawKeyDown', mc);
  }
  await keyEvent('keyDown', code);
  await keyEvent('keyUp', code);
  for (const m of parts.reverse()) {
    await keyEvent('keyUp', m === 'Ctrl' ? 'ControlLeft' : 'ShiftLeft');
    mods &= ~(m === 'Ctrl' ? 2 : 8);
  }
  await synced();
}
async function typeChar(ch) {
  const code = /[a-z]/i.test(ch) ? `Key${ch.toUpperCase()}` : /[0-9]/.test(ch) ? `Digit${ch}` : ch === ' ' ? 'Space' : '';
  await send('Input.dispatchKeyEvent', { type: 'keyDown', key: ch, code, text: ch });
  await send('Input.dispatchKeyEvent', { type: 'keyUp', key: ch, code });
}

// --- Step interpreter (mirrors ui::walk::run_step).
async function node(id, { enabled = true } = {}) {
  const snap = await ui('snapshot');
  const n = snap.nodes[id];
  if (!n) throw new Error(`${id} is not visible`);
  if (enabled && !n.enabled) throw new Error(`${id} is disabled`);
  if (!n.bounds) throw new Error(`${id} has no bounds (not drawn)`);
  return n;
}
async function canvasPoint(id, x, y) {
  const n = await node(id);
  const v = await ui('view');
  const [cw, ch] = v.canvas_sizes[id] ?? [1, 1];
  const b = n.bounds;
  return { x: b.x + ((x + 0.5) * b.w) / cw, y: b.y + ((y + 0.5) * b.h) / ch };
}

async function runStep(step) {
  if (step.expect) {
    const r = await ui('check', step.expect);
    if (!r.ok) throw new Error(r.error);
    return;
  }
  if (step.wait) {
    const w = step.wait;
    const timeout = w.timeout_ms ?? WAIT_TIMEOUT_MS;
    for (let waited = 0; ; waited += FRAME_MS) {
      const settledOk = !w.settled || (await ui('settled'));
      const until = w.until ? await ui('check', w.until) : { ok: true };
      // Let the view lay out what the advanced clock changed before the next step reads bounds.
      if (settledOk && until.ok) return waited > 0 ? synced() : undefined;
      if (waited >= timeout) throw new Error(`wait timed out after ${timeout} ms: ${until.error ?? 'not settled'}`);
      await ui('cmd', { advance: FRAME_MS });
    }
  }
  if (!step.do) return; // note only
  switch (step.do) {
    case 'click':
      return click(center((await node(step.id)).bounds));
    case 'hover': {
      const p = center((await node(step.id, { enabled: false })).bounds);
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y });
      await synced();
      return;
    }
    case 'type': {
      const n = await node(step.id);
      await click(center(n.bounds));
      const v = await ui('view');
      if (v.focus !== step.id) throw new Error(`clicking ${step.id} did not focus it (focus ${v.focus})`);
      for (let i = 0; i < [...(n.value ?? '')].length; i++) await keyEvent('keyDown', 'Backspace');
      for (const ch of step.text) await typeChar(ch);
      // Tab leaves the field without an action, so later shortcuts are not typed into it.
      await keyEvent('keyDown', 'Tab');
      await synced();
      return;
    }
    case 'select': {
      const n = await node(step.id);
      if (n.role === 'Select') {
        await click(center(n.bounds));
        const v = await ui('view');
        if (v.open_select !== step.id) throw new Error(`${step.id} dropdown did not open`);
      }
      const opts = await ui('options', step.id);
      const o = opts.find((o) => o.label === step.option);
      if (!o) throw new Error(`${step.id} has no option ${JSON.stringify(step.option)} (has ${opts.map((o) => o.label).join(', ')})`);
      if (!o.enabled) throw new Error(`${step.id} option ${step.option} is disabled`);
      if (!o.rect) throw new Error(`${step.id} option ${step.option} is not drawn`);
      return click(center(o.rect));
    }
    case 'key':
      return press(step.key);
    case 'drag': {
      const a = center((await node(step.from)).bounds);
      const b = center((await node(step.to, { enabled: false })).bounds);
      const pts = [a, ...[1, 2, 3, 4].map((i) => ({ x: a.x + ((b.x - a.x) * i) / 4, y: a.y + ((b.y - a.y) * i) / 4 }))];
      return path(pts);
    }
    case 'canvas': {
      if (step.op === 'drag_path') {
        const pts = [];
        for (const [x, y] of step.path) pts.push(await canvasPoint(step.id, x, y));
        // Densify so the stroke passes through every listed point.
        return path(pts);
      }
      const p = await canvasPoint(step.id, step.x, step.y);
      if (step.op === 'paint') {
        mods |= 8;
        await keyEvent('rawKeyDown', 'ShiftLeft');
        await click(p);
        await keyEvent('keyUp', 'ShiftLeft');
        mods &= ~8;
        return synced();
      }
      return click(p);
    }
    case 'hold': {
      // Verify the hold node is drawn with real bounds (UI-8 checks >= 48x48 and safe area).
      // Real touch hold dispatch (Input.dispatchTouchEvent) wires in once Mob-1 lands Role::Hold in ui_view/input.rs.
      await node(step.id, { enabled: !!step.down });
      await ui('act', { Hold: { id: step.id, down: !!step.down } });
      return synced();
    }
    case 'tick':
      await ui('cmd', { advance: step.ms });
      return synced();
    case 'reload':
      await ui('cmd', { reload: true });
      return synced();
    default:
      throw new Error(`unknown action ${step.do}`);
  }
}

// --- UI-8: bounds in the viewport (and safe area + >= MIN_TOUCH_TARGET in CompactTouch), actionable nodes not overlapping.
const ACTIONABLE = new Set(['Button', 'Toggle', 'Tab', 'TextInput', 'Select', 'Slider', 'Slot', 'Card', 'Swatch', 'Tool', 'Canvas', 'Hold']);
const MIN_TOUCH_TARGET = 44;
const MIN_PAD_TARGET = 48;
const layoutIssues = new Map();
let reportedSafeArea = safeArea;
function checkLayout(snap) {
  const compact = snap.layout === 'compact_touch';
  const sa = compact ? reportedSafeArea : { top: 0, right: 0, bottom: 0, left: 0 };
  const nodes = Object.entries(snap.nodes).filter(([, n]) => n.bounds);
  for (const [id, n] of nodes) {
    const b = n.bounds;
    if (b.x < sa.left - 1 || b.y < sa.top - 1 || b.x + b.w > W - sa.right + 1 || b.y + b.h > H - sa.bottom + 1)
      layoutIssues.set(`out:${id}`, `${id} outside ${W}x${H} (safe ${JSON.stringify(sa)}): ${JSON.stringify(b)}`);
    if (compact && n.enabled && ACTIONABLE.has(n.role) && id !== 'canvas.hud.world') {
      const min = id.startsWith('hold.hud.touch.') ? MIN_PAD_TARGET : MIN_TOUCH_TARGET;
      if (b.w < min - 1 || b.h < min - 1)
        layoutIssues.set(`touch:${id}`, `${id} smaller than ${min}x${min} CSS px: ${b.w}x${b.h}`);
    }
  }
  const act = nodes.filter(([id, n]) => ACTIONABLE.has(n.role) && id !== 'canvas.hud.world');
  for (let i = 0; i < act.length; i++)
    for (let j = i + 1; j < act.length; j++) {
      const [a, A] = act[i], [b, B] = act[j];
      const ix = Math.min(A.bounds.x + A.bounds.w, B.bounds.x + B.bounds.w) - Math.max(A.bounds.x, B.bounds.x);
      const iy = Math.min(A.bounds.y + A.bounds.h, B.bounds.y + B.bounds.h) - Math.max(A.bounds.y, B.bounds.y);
      if (ix > 1 && iy > 1) layoutIssues.set(`ov:${a}|${b}`, `${a} overlaps ${b}`);
    }
}

// --- Screenshots, one per distinct screen / modal / visible-error state.
const shotKeys = new Set();
async function maybeShot(snap, suiteTag, i) {
  checkLayout(snap);
  if (!shotDir) return;
  const errs = Object.keys(snap.nodes).filter((k) => k.startsWith('err.')).sort();
  const top = snap.open_modals.at(-1) ?? snap.active_screen;
  const tabs = Object.entries(snap.nodes).filter(([k, n]) => n.role === 'Tab' && n.selected && /^tab\.(settings|wardrobe)\./.test(k)).map(([k]) => k.split('.').pop());
  const key = `${top}|${errs.join(',')}|${tabs.join(',')}`;
  if (shotKeys.has(key)) return;
  shotKeys.add(key);
  const name = `${top}${tabs.length ? '@' + tabs.join('+') : ''}${errs.length ? '--' + errs.join('+') : ''}`.replace(/[^a-z0-9_.+-]/gi, '_').slice(0, 150);
  const { data } = await send('Page.captureScreenshot', { format: 'png' });
  await mkdir(join(shotDir, `${W}x${H}`), { recursive: true });
  await writeFile(join(shotDir, `${W}x${H}`, `${name}.png`), Buffer.from(data, 'base64'));
}

// --- Run.
if (opt.probe) {
  for (let i = 0; i < Number(opt.probe); i++) {
    console.log(JSON.stringify(await ui('view')));
    await sleep(1000);
  }
  const { data } = await send('Page.captureScreenshot', { format: 'png' });
  await mkdir(shotDir ?? 'tests/out/ui', { recursive: true });
  await writeFile(join(shotDir ?? 'tests/out/ui', 'probe.png'), Buffer.from(data, 'base64'));
  console.log(consoleErrors);
  process.exit(0);
}
console.log(`ui-walk: ${W}x${H}${mobile ? ' (mobile compact_touch)' : ''}, ${files.length} suite(s), dist on :${port}`);
await ui('cmd', { manual_clock: true });
if (mobile) {
  await ui('cmd', { layout: 'compact_touch' });
  await ui('cmd', { safe_area: safeArea });
  await ui('cmd', { reset_coverage: true });
  const v = await synced();
  if (v.safe_area) reportedSafeArea = v.safe_area;
  console.log('PENDING (Mob-1): portrait gate (#brimstroke-portrait-gate), DOM keyboard proxy (#brimstroke-kb-bar), real multi-touch slingshot & pinch-zoom');
}
// Give the canvas keyboard focus.
await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 1, y: 1, button: 'left', clickCount: 1 });
await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 1, y: 1, button: 'left', clickCount: 1 });
let failed = 0;
const results = [];
for (const f of files) {
  const suite = JSON.parse(await readFile(f, 'utf8'));
  // Suites under tests/ui/real/ run on the real local services; the others on D1's stubs.
  const real = f.split(/[\\/]/).some((d) => d === 'real' || d === 'relay');
  const layout = suite.setup?.layout ?? (mobile ? 'compact_touch' : 'desktop');
  await ui('cmd', { reset: { relay_down: !!suite.setup?.relay_down, real, layout } });
  await synced();
  const tag = basename(f, '.json');
  let failure = null;
  const t0 = Date.now();
  for (let i = 0; i < suite.steps.length; i++) {
    try {
      await runStep(suite.steps[i]);
      await maybeShot(await ui('snapshot'), tag, i);
    } catch (e) {
      failure = { step: i, msg: e.message, def: suite.steps[i] };
      if (shotDir) {
        const { data } = await send('Page.captureScreenshot', { format: 'png' });
        await mkdir(join(shotDir, `${W}x${H}`), { recursive: true });
        await writeFile(join(shotDir, `${W}x${H}`, `FAIL-${tag}-step${i}.png`), Buffer.from(data, 'base64'));
      }
      break;
    }
  }
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (failure) {
    failed++;
    console.log(`FAIL ${suite.name} (${tag}) at step ${failure.step}: ${failure.msg}\n     step: ${JSON.stringify(failure.def)}`);
  } else console.log(`pass ${suite.name} (${suite.steps.length} steps, ${secs}s)`);
  results.push({ suite: tag, pass: !failure, failure });
}
const cov = await ui('coverage');
console.log(`UI-2 coverage (browser, real input): ${cov.summary}`);
if (opt.verbose || cov.unseen.length < 40) console.log(`  unseen: ${cov.unseen.join(' ')}`);
if (opt.verbose || cov.unactivated.length < 40) console.log(`  unactivated: ${cov.unactivated.join(' ')}`);
console.log(`UI-8 layout findings at ${W}x${H}: ${layoutIssues.size}`);
for (const v of [...layoutIssues.values()].slice(0, 30)) console.log(`  ${v}`);
console.log(`UI-10 console errors: ${consoleErrors.length}`);
for (const e of consoleErrors.slice(0, 10)) console.log(`  ${e}`);
if (shotDir) console.log(`screenshots: ${shotKeys.size} in ${join(shotDir, `${W}x${H}`)}`);
if (opt.json) await writeFile(opt.json, JSON.stringify({ size: `${W}x${H}`, results, coverage: cov, layout: [...layoutIssues.values()], consoleErrors }, null, 2));
ws.close();
proc.kill();
server.close();
stopRelay();
process.exit(failed ? 1 : 0);
