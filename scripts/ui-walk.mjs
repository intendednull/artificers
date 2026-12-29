#!/usr/bin/env node
// Browser UI walker (tech §10.2): runs tests/ui/suite_*.json against the trunk build in headless
// Chromium, acting through REAL pointer and keyboard events at each node's on-screen rect (read
// from window.__artificers_ui), and checking expectations with the same Rust `walk::check` the
// headless walker uses. No npm packages: Chrome DevTools Protocol over the built-in WebSocket.
//
//   scripts/ui-walk.mjs                                  all suites, 1280x720
//   scripts/ui-walk.mjs --size 1920x1080 tests/ui/suite_a_title_settings.json
//   scripts/ui-walk.mjs --suites-only --mobile tests/ui/mobile/suite_l_phone_live.json  selected JSON walks without supplemental checks
//   scripts/ui-walk.mjs --suites-only --in-party tests/ui/suite_b_lobby.json   the same with a party connected
//   scripts/ui-walk.mjs --shots tests/out/ui             screenshot every new screen/modal/error state
//   scripts/ui-walk.mjs --feedback [--mobile]          private note, discarded draft and simulated failure + retry (loopback only)
//   scripts/ui-walk.mjs --hub [--mobile]                walk the local Lab and enter live Practice from a fresh launch
//   scripts/ui-walk.mjs --e2e --final-tide             idle desktop & reduced-flash phone, local relay only
//   scripts/ui-walk.mjs --live-pick [--mobile]          Live Trial: zoom in, get knocked out, drop in on the far side of a Large map;
//                                                       no rendered frame goes black or shows the old zoom (blank-frames.mjs)
//   scripts/ui-walk.mjs --leader [--mobile] [--shots DIR]   crowns and taken lives in a Live Trial with three bots
//   scripts/ui-walk.mjs --bot-strip TURNS --query seed=N --shots DIR   film the Easy Bot's turns in a duel
//   scripts/ui-walk.mjs --replay-strip FILE.artreplay --shots DIR [--strip-from TICK] [--strip-to TICK]   film a replay file
//   scripts/ui-walk.mjs --p2p --hidden-host             a P2P host in another tab still plays its bots' turns
//   scripts/ui-walk.mjs --bot-think TURNS [--bot easy] [--bot-team] [--mobile] [--slow N] [--shots DIR]   longest frame while the bot thinks
//   scripts/ui-walk.mjs --jump [--mobile] [--shots DIR] a duel: tap, hold, second press and a jump on an empty tank
//   scripts/ui-walk.mjs --e2e --own-body [--shots DIR] two pages at a 100 ms round trip: the guest's own body walks, falls,
//                                                       is thrown, drops in again and is never drawn over 6 px from the room's
//   scripts/ui-walk.mjs --e2e --own-body --hidden-page [--shots DIR] the guest's page is hidden for 30 s instead
//   scripts/ui-walk.mjs --e2e --newcomer [--live] [--shots DIR] somebody new enters the code of a running match
//   scripts/ui-walk.mjs --e2e --stall [--shots DIR]     the guest's network stands still for 7.8 s in its own turn
//   ... --query 'blit=sprite&fx=0'                      extra page options (crates/client/src/config.rs)
//   scripts/ui-walk.mjs --welcome [--mobile]            first visit, saved name, invitation and temporary guest
//   scripts/ui-walk.mjs --profile [--mobile]               local save, multi-tab merge, real backup and denied storage
//   scripts/ui-walk.mjs --mobile-input [gameplay]          phone DOM and gestures, or just the two duels, Pass and Trial Lab
//   scripts/ui-walk.mjs --trial-casts                     desktop Trial Lab gestures, bindings, editing and bot isolation
//   scripts/ui-walk.mjs --runes [focused] [--mobile]       emitter, tuning and shape workflow, plus the full palette unless focused
//   scripts/ui-walk.mjs --runes PART [--mobile]            just gestures, names, rail, cascade, elements, split, timing, cooldown, movement, lessons or library
//   scripts/ui-walk.mjs --replay [--mobile] [--replay-dir DIR]              local recording, browser file save, reload, seek and historical playback guard
//   scripts/ui-walk.mjs --mobile [--size WxH] [--safe-area t,r,b,l]   mobile CompactTouch suites (844x390 & 800x360)
//   scripts/ui-walk.mjs --arenas [--mobile]               lobby gallery, custom level and four local matches
//   scripts/ui-walk.mjs --map-slots                        ninth map, confirm, preservation after reload
//   scripts/ui-walk.mjs --books [--mobile] [--shots DIR]   the list of books with 3, 12 and 60 of them, saved and reloaded
//   scripts/ui-walk.mjs --element-map [--mobile]         standalone map, contact and recipe links
//   scripts/ui-walk.mjs --spell-links [--mobile]         incoming and copied single-spell links
//   scripts/ui-walk.mjs --relay                          tests/ui/relay/ suites against the real relay
//   scripts/ui-walk.mjs --shared-lab [--long]             three local guests, shared Practice, match and return
//   scripts/ui-walk.mjs --shared-lab --meet               how soon friends see each other: link, code, match, reload
//   scripts/ui-walk.mjs --shared-lab --mobile --size 800x360 --safe-area 0,44,16,44  touch guest and two desktops
//   scripts/ui-walk.mjs --e2e [--shots DIR] [--full] [--live]  two browser contexts play a relay match
//   scripts/ui-walk.mjs --p2p [--live] [--shots DIR]     two browser contexts play a serverless P2P match
//                                                        (--live: a Live Trial with a host-owned bot)
//   Add --arena "Helix Laboratory" to --e2e or --p2p to check the selected map at both ends.
//
// --relay / --e2e start scripts/relay-local.sh (two relays + the fly-replay dev proxy on :18080,
// serving dist/) unless one already answers on :18080, and load the page from the proxy so the
// client's relay URL (the page origin) is the real one. --e2e: one page creates a room, the other
// joins by code, they play over the relay (casting through the game bridge), the guest's socket
// is dropped mid-match and must reconnect, then the guest forfeits (--full: play to the natural
// end); both pages must end with the same outcome and confirmed turn hash.
//
// Needs `trunk build` first (dist/), and $PLAYWRIGHT_BROWSERS_PATH from the flake (`nix develop`).
// For a bounded software renderer under a virtual X display use
// UI_WALK_MESA=1 LP_NUM_THREADS=1 LIBGL_ALWAYS_SOFTWARE=1 with Xvfb.
//
// Time: the walker takes the model clock (`cmd({manual_clock: true})`) so `tick` and `wait`
// advance simulated time exactly as the headless walker does; input is still real.
// Reports per suite: pass/fail with the failing step, then UI-2 coverage, UI-8 layout findings
// (bounds outside the viewport, overlapping actionable nodes) and UI-10 console errors.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { readFile, mkdtemp, writeFile, readdir, mkdir } from 'node:fs/promises';
import { join, extname, dirname, basename, resolve } from 'node:path';
import { existsSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { fileURLToPath } from 'node:url';
import { checkPassCasts, readyAndStart, tapTouch } from './walk-input.mjs';
import { acceptWelcome, assertNoWelcome, mergeWelcomeCoverage, runWelcomeWalk } from './welcome-e2e.mjs';

const repo = join(dirname(fileURLToPath(import.meta.url)), '..');
const argv = process.argv.slice(2);
const opt = {};
const files = [];
for (let i = 0; i < argv.length; i++) {
  if (argv[i].startsWith('--')) {
    const k = argv[i].slice(2);
    const flag = ['books', 'watching', 'in-party', 'hub', 'welcome', 'shared-lab', 'meet', 'long', 'live', 'mobile', 'suites-only', 'arenas', 'live-pick', 'leader', 'jump', 'final-tide', 'own-body', 'hidden-page', 'hidden-host', 'newcomer', 'stall', 'bot-team'].includes(k);
    const v = !flag && argv[i + 1] && !argv[i + 1].startsWith('--') ? argv[++i] : '1';
    opt[k] = v;
  } else files.push(argv[i]);
}
const suitesOnly = !!opt['suites-only'];
if (suitesOnly && !files.length) throw Error('--suites-only requires at least one JSON walk');
const mobileInput = opt['mobile-input'];
if (mobileInput && !['1', 'gameplay'].includes(mobileInput))
  throw Error('Use --mobile-input with no argument or with gameplay');
const mobile = !!opt.mobile || !!mobileInput;
const [W, H] = (opt.size ?? (mobile ? '844x390' : '1280x720')).split('x').map(Number);
const shotDir = opt.shots ?? null;
const STEP_TIMEOUT = Number(opt['step-timeout'] ?? 20) * 1000;
const FRAME_MS = 16;
const WAIT_TIMEOUT_MS = 5000;
const runePart = ['1', 'focused'].includes(opt.runes ?? '1') ? null : opt.runes;
if (runePart && !['gestures','names','rail','cascade','elements','split','timing','cooldown','movement','lessons','library','ends'].includes(runePart))
  throw Error('Unknown --runes section ' + runePart);
const ACTIONABLE = new Set(['Button', 'Toggle', 'Tab', 'TextInput', 'Select', 'Slider', 'Slot', 'Card', 'Swatch', 'Tool', 'Canvas', 'Hold']);
const MIN_TOUCH_TARGET = 44;
const MIN_PAD_TARGET = 48;
// The standalone walks also call inspectLayout, before any suite step runs.
let lastStep = null;
const e2e = !!opt.e2e;
const p2p = !!opt.p2p;
if (opt.arena && ((!e2e && !p2p) || opt.arena==='1'))
  throw Error('Use --arena with a map name and either --p2p or --e2e');
const party = !!opt.party;
const sharedLab = !!opt['shared-lab'] || !!opt.watching;
const partyWalk = party || sharedLab;
const relay = !!opt.relay || e2e || partyWalk;
const safeArea = opt['safe-area']
  ? (() => {
      const [top = 0, right = 0, bottom = 0, left = 0] = opt['safe-area'].split(',').map(Number);
      return { top, right, bottom, left };
    })()
  : { top: 0, right: 0, bottom: 0, left: 0 };
// RELAY_ORIGIN points --relay/--e2e at an already-running relay (e.g. https://<app>.fly.dev for the post-deploy
// check); CHROME_HOST_RULES (e.g. "MAP <app>.fly.dev 192.0.2.10") pins DNS for Chromium when the local resolver lags.
const RELAY = (process.env.RELAY_ORIGIN ?? 'http://127.0.0.1:18080').replace(/\/$/, '');
const external = !!process.env.RELAY_ORIGIN;
const finalTide = !!opt['final-tide'];
if (finalTide) {
  const local = URL.parse(RELAY);
  if (!e2e || mobile || opt.arena || p2p || partyWalk || files.length ||
      !local || local.protocol !== 'http:' || local.origin !== RELAY ||
      !['localhost','127.0.0.1','[::1]'].includes(local.hostname))
    throw Error('--final-tide uses --e2e, one local relay, Gallows Bridges and two fixed layouts');
}
const ownBody = !!opt['own-body'];
if (opt['hidden-host'] && !p2p) throw Error('--hidden-host goes with --p2p');
if (opt['hidden-page'] && !ownBody) throw Error('--hidden-page goes with --own-body');
if ((opt.newcomer || opt.stall) && (!e2e || ownBody || finalTide || mobile || (opt.newcomer && opt.stall))) throw Error('--newcomer and --stall go with --e2e');
if (opt.stall && (opt.live || new URL(RELAY).hostname !== '127.0.0.1')) throw Error('--stall is a turn match on the local relay');
if (ownBody && (!e2e || finalTide || opt.live || mobile || files.length || new URL(RELAY).hostname !== '127.0.0.1'))
  throw Error('--own-body uses --e2e, the local relay and the desktop layout');
if (sharedLab) {
  if (party || p2p || e2e || opt.relay || files.length) {
    throw Error('Use --shared-lab as a standalone walk');
  }
  const local = URL.parse(RELAY);
  // --meet starts nothing but its own party, so it may also check the live game.
  if (!opt.watching && opt.meet && external && local?.protocol === 'https:' && local.origin === RELAY) { /* fine */ }
  else if (!local || local.protocol !== 'http:' || !['127.0.0.1', '[::1]', 'localhost'].includes(local.hostname)
      || local.origin !== RELAY) throw Error('--shared-lab requires an HTTP loopback relay origin');
}

const testingLinks = !!opt['spell-links'];
const testingMaps = !!opt['map-slots'];
const trialCasts = !!opt['trial-casts'];
if (trialCasts && mobile) throw Error('--trial-casts uses desktop input');
const livePick = !!opt['live-pick'];
const localChecks = [opt['element-map'],opt.arenas, livePick, opt.leader, opt.jump, opt['bot-strip'], opt['replay-strip'], opt['bot-think'], mobileInput, trialCasts, opt.welcome, opt.hub, opt.feedback, opt.profile, opt.runes, opt.replay, testingLinks, testingMaps, opt.books].filter(Boolean);
const checkWelcome = !!opt.welcome || (!files.length && !relay && !p2p && !localChecks.length && !opt.probe);
if (testingMaps && mobile) throw Error('Map slots currently require desktop');
if (localChecks.length) {
  if (files.length || relay || p2p || localChecks.length !== 1) throw new Error('Choose one standalone local check');
} else if (files.length === 0 && mobile && !sharedLab) {
  for (const d of ['tests/ui/mobile', 'tests/ui/mobile/real'])
    for (const f of (await readdir(join(repo, d))).sort())
      if (/^suite_.*\.json$/.test(f)) files.push(join(repo, d, f));
} else if (files.length === 0 && relay && !sharedLab) {
  for (const f of (await readdir(join(repo, 'tests/ui/relay'))).sort())
    if (/^suite_.*\.json$/.test(f)) files.push(join(repo, 'tests/ui/relay', f));
} else if (files.length === 0 && !sharedLab) {
  for (const f of (await readdir(join(repo, 'tests/ui'))).sort())
    if (/^suite_.*\.json$/.test(f)) files.push(join(repo, 'tests/ui', f));
  // Real services (local RoomCore + lockstep sim + bots): browser-only suites.
  for (const f of (await readdir(join(repo, 'tests/ui/real'))).sort())
    if (/^suite_.*\.json$/.test(f)) files.push(join(repo, 'tests/ui/real', f));
}

// --- Static server for dist/.
const root = resolve(repo, opt['element-map'] ? 'docs' : opt.dist ?? 'dist');
if (!opt['element-map'] && !process.env.RELAY_ORIGIN && !existsSync(join(root, 'index.html')))
  throw Error(`no web build in ${root}: run trunk build, or pass --dist`);
const mime = {
  '.html': 'text/html',
  '.js': 'text/javascript',
  '.wasm': 'application/wasm',
  '.css': 'text/css',
  '.json': 'application/json',
  '.m4a': 'audio/mp4',
  '.opus': 'audio/ogg',
  '.ttf': 'font/ttf',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
  '.png': 'image/png',
  '.webp': 'image/webp',
};
const feedbackTest = opt.feedback || checkWelcome
  ? await import('./feedback-e2e.mjs') : null;
const server = createServer(async (req, res) => {
  if (feedbackTest && req.url === '/api/feedback') {
    await feedbackTest.acceptFixture(req, res);
    return;
  }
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
  // Relay process output can include ephemeral room codes.
  const stdio = partyWalk || finalTide ? 'ignore' : ['ignore', 'inherit', 'inherit'];
  // A freshly launched relay must serve the same --dist as the static walker.
  relayProc = spawn(join(repo, 'scripts/relay-local.sh'), [], {
    cwd: repo, stdio, detached: true, env: {...process.env, RELAY_STATIC_DIR: root},
  });
  const t0 = Date.now();
  while (!(await healthy())) {
    if (relayProc.exitCode !== null) throw new Error('relay-local.sh exited');
    if (Date.now() - t0 > 600_000) throw new Error('relay never became healthy on :18080');
    await new Promise((r) => setTimeout(r, 500));
  }
}
const stopRelay = () => { if (relayProc) try { process.kill(-relayProc.pid, 'SIGTERM'); } catch {} };
process.on('exit', stopRelay);
const delay = ownBody
  ? await (await import('./delay-proxy.mjs')).startDelayProxy({port: Number(new URL(RELAY).port || 80), ms: 50}) : null;
const stallProxy = opt.stall
  ? await (await import('./delay-proxy.mjs')).startDelayProxy({port: Number(new URL(RELAY).port || 80), ms: 20}) : null;
const baseUrl = relay ? `${delay ? `http://127.0.0.1:${delay.port}` : RELAY}/index.html` : `http://127.0.0.1:${port}/index.html`;
// Bots bring a random starter book to a match; a walk meets the same rival every time.
const query = [mobile && 'layout=compact_touch', !opt.query?.includes('bot_books=') && 'bot_books=fixed', opt.query].filter(Boolean).join('&');
const pageUrl = query ? `${baseUrl}?${query}` : baseUrl;
const hub = opt.hub ? await import('./hub-e2e.mjs') : null;
const hubNetwork = hub?.monitorHubNetwork(pageUrl);
const links = testingLinks ? await import('./spell-link-e2e.mjs') : null;

// --- Chromium over CDP.
const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset: run inside `nix develop`');
const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
const profile = await mkdtemp(join(tmpdir(), 'ui-walk-'));
const mesa = process.env.UI_WALK_MESA === '1';
if (mesa && (!process.env.DISPLAY || process.env.LIBGL_ALWAYS_SOFTWARE !== '1'))
  throw Error('UI_WALK_MESA needs a virtual X display and LIBGL_ALWAYS_SOFTWARE=1');
const chromeArgs = [
  '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
  `--window-size=${W},${H}`, '--no-first-run', '--no-default-browser-check',
  ...(opt['hidden-host'] ? [] : ['--disable-background-timer-throttling', '--disable-renderer-backgrounding']),
  '--disable-backgrounding-occluded-windows',
  ...(mesa ? ['--ozone-platform=x11', '--use-gl=angle', '--use-angle=gl', '--enable-webgl',
    '--ignore-gpu-blocklist', '--disable-software-rasterizer', '--disable-gpu-compositing',
    '--num-raster-threads=1', '--renderer-process-limit=2'] :
    ['--headless=new', '--use-angle=swiftshader', '--enable-unsafe-swiftshader']),
];
if (p2p && !opt.mdns) chromeArgs.push('--disable-features=WebRtcHideLocalIpsWithMdns');
if (process.env.CHROME_HOST_RULES && !sharedLab) chromeArgs.push(`--host-resolver-rules=${process.env.CHROME_HOST_RULES}`);
const proc = spawn(chrome, [...chromeArgs, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'], detached: true });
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
const consoleErrors = [];
let session;
ws.addEventListener('message', (ev) => {
  const msg = JSON.parse(ev.data);
  if (hubNetwork && msg.sessionId === session && msg.method?.startsWith('Network.')) hubNetwork.observe(msg);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  } else if (msg.method === 'Runtime.consoleAPICalled') {
    const text = msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ').replace(/%c/g, '');
    if (msg.params.type === 'error' || /panicked|^\s*ERROR\b/.test(text)) {
      consoleErrors.push(partyWalk ? 'party page error' : text.slice(0, 400));
    }
    if (opt.verbose && !partyWalk) console.log(`[page] ${text}`);
  } else if (msg.method === 'Runtime.exceptionThrown') {
    const d = msg.params.exceptionDetails;
    const text = d.exception?.description ?? d.text;
    // winit uses an exception for control flow on the web; not an error.
    if (!/Using exceptions for control flow/.test(text)) {
      consoleErrors.push(partyWalk ? 'party page exception' : `exception: ${text}`.slice(0, 400));
    }
  }
});
/** After a timeout: does each page still answer, and is its main thread busy or waiting? */
async function whyStuck(method, params, sid) {
  const ask = (m, p, s, ms) => new Promise((resolve) => {
    const id = nextId++;
    const t = setTimeout(() => { pending.delete(id); resolve(null); }, ms);
    pending.set(id, (msg) => { clearTimeout(t); resolve(msg.result ?? {error: msg.error?.message}); });
    ws.send(JSON.stringify({id, method: m, params: p, sessionId: s}));
  });
  // The browser answers this one even while a script runs.
  const busy = async (s) => Object.fromEntries(((await ask('Performance.getMetrics', {}, s, 3000))?.metrics ?? [])
    .filter((m) => ['Timestamp', 'TaskDuration', 'ScriptDuration', 'JSHeapUsedSize'].includes(m.name)).map((m) => [m.name, m.value]));
  console.log(`stuck: ${method} on ${sid?.slice(0, 6)}: ${JSON.stringify(params).slice(0, 400)}`);
  console.log(`stuck: page errors ${JSON.stringify(consoleErrors.slice(-6))}`);
  const {targetInfos = []} = await ask('Target.getTargets', {}, undefined, 3000) ?? {};
  console.log(`stuck: targets ${JSON.stringify(targetInfos.filter((t) => t.type === 'page').map((t) => [t.url.slice(0, 60), t.attached]))}`);
  if (!targetInfos.length) { console.log('stuck: the browser itself is gone. Did its display close?'); return; }
  await Promise.all([...sessions].map(async (s) => {
    const a = await busy(s);
    const answers = await ask('Runtime.evaluate', {expression: '[document.visibilityState, Math.round(performance.now())].join()'}, s, 3000);
    const frame = await ask('Runtime.evaluate', {expression: 'new Promise((r) => requestAnimationFrame(() => r("frame")))', awaitPromise: true}, s, 3000);
    const b = await busy(s);
    console.log(`stuck: page ${s.slice(0, 6)}: script ${answers?.result?.value ?? 'NO ANSWER'}, ${frame?.result?.value ?? 'NO FRAME'}, `
      + `busy ${(b.TaskDuration - a.TaskDuration).toFixed(2)} s of ${(b.Timestamp - a.Timestamp).toFixed(2)} s, heap ${Math.round(b.JSHeapUsedSize / 1e6)} MB`);
  }));
}
let explained = false;
const sessions = new Set();
const send = (method, params = {}, sid = session) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    if (sid && !sessions.has(sid) && method === 'Runtime.evaluate') {
      sessions.add(sid);
      ws.send(JSON.stringify({id: nextId++, method: 'Performance.enable', params: {}, sessionId: sid}));
    }
    const t = setTimeout(async () => {
      if (!explained) { explained = true; await whyStuck(method, params, sid).catch((e) => console.log(`stuck: ${e}`)); }
      reject(new Error(`CDP ${method} timed out`));
    }, STEP_TIMEOUT);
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
await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile });
if (mobile) {
  await send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
}
if (hub) {
  // Start observing before navigation. Leave the production shell and its clock untouched.
  await send('Network.enable');
}
if ((hub || checkWelcome) && mobile && opt['safe-area']) {
  await send('Emulation.setSafeAreaInsetsOverride', { insets: safeArea });
}
if (livePick) {
  const {samplerSource} = await import('./blank-frames.mjs');
  await send('Page.addScriptToEvaluateOnNewDocument', {source: samplerSource});
}
if (!opt['element-map'] && !e2e && !p2p && !partyWalk) await send('Page.navigate', { url: pageUrl + (links?.recipe ?? '') });

const evaluate = async (expr, sid = session) => {
  const r = await send('Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true }, sid);
  if (r.exceptionDetails) throw new Error(`page: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
  return r.result.value;
};
const ui = (method, arg) =>
  evaluate(`window.__artificers_ui.${method}(${arg === undefined ? '' : JSON.stringify(arg)})`);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

if (opt['element-map']) {
  const {walkMap} = await import('./element-map-walk.mjs');
  try {
    await walkMap({send, evaluate, baseUrl, shotDir, sleep, W, H});
    if (consoleErrors.length) throw Error('Map exceptions: '+consoleErrors.join(' '));
    console.log('pass element map, contact links and all vapor recipes at '+W+'x'+H);
  } finally {
    ws.close();
    proc.kill();
    server.close();
  }
  process.exit(0);
}

if (e2e) {
  const { runE2e } = await import('./relay-e2e.mjs');
  let code = 1;
  try {
    code = await runE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H,
      live: !!opt.live || finalTide || ownBody, arena: finalTide ? 'Gallows Bridges' : opt.arena, finalTide, ownBody, hiddenPage: !!opt['hidden-page'],
      newcomer: !!opt.newcomer, stallProxy });
  } finally {
    ws.close();
    proc.kill();
    server.close();
    stopRelay();
  }
  process.exit(code);
}
if (partyWalk) {
  const run = sharedLab
    ? (await import('./shared-lab-e2e.mjs')).runSharedLab
    : (await import('./party-e2e.mjs')).runPartyE2e;
  let code = 1;
  try {
    code = await run({ send, evaluate, pageUrl: sharedLab ? baseUrl : pageUrl, shotDir, consoleErrors,
      W, H, long: !!opt.long, meet: !!opt.meet, watching: !!opt.watching, live: !!opt.live, mobile, safeArea, inspectLayout });
    // Both release friends walks also watch a Live Trial in three fresh profiles.
    if (!code && opt.meet && opt.watching && !opt.live) {
      code = await run({ send, evaluate, pageUrl: baseUrl, shotDir: shotDir && join(shotDir, 'live'), consoleErrors,
        W, H, watching: true, live: true, mobile, safeArea, inspectLayout });
    }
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
    code = await runP2pE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H, live: !!opt.live, arena: opt.arena, hiddenHost: !!opt['hidden-host'] });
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
  while (!(await evaluate('!!window.__artificers_ui && !document.getElementById("artificers-loading")').catch(() => false))) {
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
let nextTouchId = 1;
const heldTouches = new Map(); // qaId -> { id, x, y }
const mouse = (type, p, extra = {}) =>
  send('Input.dispatchMouseEvent', { type, x: p.x, y: p.y, button: 'left', buttons: type === 'mouseReleased' ? 0 : 1, clickCount: 1, modifiers: mods, ...extra });
async function touchDispatch(type, points) {
  await send('Input.dispatchTouchEvent', {
    type,
    touchPoints: points.map((p) => ({
      x: Math.round(p.x),
      y: Math.round(p.y),
      id: p.id,
      radiusX: 1,
      radiusY: 1,
      force: type === 'touchEnd' || type === 'touchCancel' ? 0 : 1,
    })),
  });
}
async function releaseAllTouches() {
  if (heldTouches.size === 0) return;
  const pts = [...heldTouches.values()];
  heldTouches.clear();
  await touchDispatch('touchCancel', pts);
  await synced();
}
async function releaseStaleTouches(snap) {
  const toRelease = [];
  for (const [id, pt] of [...heldTouches.entries()]) {
    const n = snap.nodes[id];
    if (!n || !n.enabled || snap.open_modals.length > 0) {
      heldTouches.delete(id);
      toRelease.push(pt);
    }
  }
  if (toRelease.length > 0) {
    await touchDispatch('touchEnd', toRelease);
    await synced();
  }
}
async function touchTap(p) {
  const pt = { id: nextTouchId++, x: p.x, y: p.y };
  await tapTouch(pt, touchDispatch, synced);
}
async function touchPath(points) {
  const id = nextTouchId++;
  await touchDispatch('touchStart', [{ id, x: points[0].x, y: points[0].y }]);
  await synced();
  for (const p of points.slice(1)) {
    await touchDispatch('touchMove', [{ id, x: p.x, y: p.y }]);
    await synced();
  }
  const last = points.at(-1);
  await touchDispatch('touchEnd', [{ id, x: last.x, y: last.y }]);
  await synced();
}
async function waitMouseReady() {
  // Pointer::touch_mouse_guard suppresses compatibility mouse events for 40 frames after touch.
  const target = (await ui('view')).frame + 42;
  const t0 = Date.now();
  while ((await ui('view')).frame < target) {
    if (Date.now() - t0 > STEP_TIMEOUT) throw new Error('mouse guard never cleared');
    await sleep(8);
  }
}
async function mouseClick(p) {
  await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, modifiers: mods });
  await synced();
  await mouse('mousePressed', p);
  await synced();
  await mouse('mouseReleased', p);
  await synced();
}
async function click(p) {
  if (mobile) return touchTap(p);
  return mouseClick(p);
}
// Real-clock walks poll state, never advancing the model clock by hand.
async function waitLive(pred, msg, timeoutMs = 45000) {
  const start = Date.now();
  let snap;
  do {
    snap = await ui('snapshot');
    if (pred(snap)) return snap;
    await sleep(32);
  } while (Date.now() - start < timeoutMs);
  const {nodes, active_screen} = snap;
  const tip = (await ui('view')).tooltip?.split(':')[0];
  const state = {
    screen: active_screen, ready: nodes['btn.lobby.toggle_ready']?.selected,
    start: nodes['btn.lobby.start_match']?.enabled, phase: nodes['hud.phase']?.value,
    pass: nodes['btn.hud.touch.pass']?.enabled, tooltip: tip,
  };
  throw new Error('timed out waiting for ' + msg + ' ' + JSON.stringify(state));
}

async function startQuickDuel(label) {
  await click(center((await node('station.hub.simulator')).bounds));
  await click(center((await node('btn.title.quick_duel')).bounds));
  await readyAndStart(waitLive, bounds => click(center(bounds)), label);
}

async function path(points) {
  if (mobile) return touchPath(points);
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
/** Holds what it picked up at `a` over `via` until `to` comes into view, and drops it there. */
async function dragVia(a, via, to) {
  const id = nextTouchId++;
  const put = (kind, p) => mobile
    ? touchDispatch({ down: 'touchStart', move: 'touchMove', up: 'touchEnd' }[kind], [{ id, x: p.x, y: p.y }])
    : kind === 'move'
      ? send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'left', buttons: 1 })
      : mouse(kind === 'down' ? 'mousePressed' : 'mouseReleased', p);
  const at = async (key) => center((await node(key, { enabled: false })).bounds);
  if (!mobile) await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: a.x, y: a.y });
  await put('down', a);
  await synced();
  const hold = await at(via);
  for (const i of [1, 2, 3, 4]) {
    await put('move', { x: a.x + ((hold.x - a.x) * i) / 4, y: a.y + ((hold.y - a.y) * i) / 4 });
    await synced();
  }
  for (const t0 = Date.now(); !(await ui('snapshot')).nodes[to]?.bounds; await synced())
    if (Date.now() - t0 > STEP_TIMEOUT) throw new Error(`holding over ${via} never showed ${to}`);
  const end = await at(to);
  await put('move', end);
  await synced();
  if (shotDir) { // the marker, before the drop
    const { data } = await send('Page.captureScreenshot', { format: 'png' });
    await mkdir(shotDir, { recursive: true });
    await writeFile(join(shotDir, `drag-to-${to}-${W}x${H}.png`), Buffer.from(data, 'base64'));
  }
  await put('up', end);
  await synced();
}
const KEYS = {
  Escape: ['Escape', 27], Enter: ['Enter', 13], Space: [' ', 32], Comma: [',', 188], Period: ['.', 190],
  BracketLeft: ['[', 219], BracketRight: [']', 221], Backspace: ['Backspace', 8], Delete: ['Delete', 46],
  Tab: ['Tab', 9], Home: ['Home', 36], End: ['End', 35], PageUp: ['PageUp', 33], PageDown: ['PageDown', 34],
  ArrowLeft: ['ArrowLeft', 37], ArrowUp: ['ArrowUp', 38], ArrowRight: ['ArrowRight', 39], ArrowDown: ['ArrowDown', 40],
  ShiftLeft: ['Shift', 16], ShiftRight: ['Shift', 16],
  ControlLeft: ['Control', 17], ControlRight: ['Control', 17],
  AltLeft: ['Alt', 18], AltRight: ['Alt', 18],
  MetaLeft: ['Meta', 91], MetaRight: ['Meta', 92],
  F1: ['F1', 112], F2: ['F2', 113], F3: ['F3', 114], F4: ['F4', 115], F5: ['F5', 116], F6: ['F6', 117],
  F7: ['F7', 118], F8: ['F8', 119], F9: ['F9', 120], F10: ['F10', 121], F11: ['F11', 122], F12: ['F12', 123],
};
const LONE_MODIFIERS = new Set([
  'ShiftLeft', 'ShiftRight', 'ControlLeft', 'ControlRight', 'AltLeft', 'AltRight', 'MetaLeft', 'MetaRight',
]);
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
  if (parts.length) await synced();
  await keyEvent('keyDown', code);
  if (parts.length) await synced();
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
// On the shortest phones a start warning can push the last lobby row
// below the roster clip. Swipe the actual list, then measure again. A
// missing seat, a changed value or an inaccessible target still fails.
async function revealLobbyRow(snap, id) {
  const match = /^(?:btn\.lobby\.(?:team|kick|copy_llm_token)|select\.lobby\.spellbook)\.([0-5])$/.exec(id);
  if (!match || !mobile || snap.layout !== 'compact_touch' ||
      snap.active_screen !== 'screen.lobby_room' || snap.open_modals.length ||
      !snap.nodes[id]?.enabled || snap.nodes[id].bounds) return snap;
  const seats = s => Object.entries(s.nodes)
    .filter(([k]) => /^(?:btn\.lobby\.team|select\.lobby\.spellbook)\./.test(k))
    .map(([k,n]) => [k,n.label,n.value]);
  const initial = JSON.stringify(seats(snap));
  const { left, right, top, bottom } = reportedSafeArea;
  const width = W-left-right, height = H-top-bottom;
  const direction = Number(match[1]) >= 3 ? 1 : -1;
  const x = left+width*0.20, y = top+height/2;
  await touchPath(Array.from({length:7}, (_,i)=>({x,y:y + direction*(48 - i*16)})));
  const next = await ui('snapshot');
  checkLayout(next);
  if (next.open_modals.length || JSON.stringify(seats(next)) !== initial) {
    throw new Error('Scrolling the phone roster activated a control');
  }
  if (!next.nodes[id]?.bounds || next.nodes[id].bounds.h < MIN_TOUCH_TARGET - 1) {
    throw new Error(id + ' still clipped after scrolling the player list');
  }
  return next;
}

async function node(id, { enabled = true } = {}) {
  const snap = await revealLobbyRow(await ui('snapshot'), id);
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
  lastStep = step;
  if (step.expect) {
    const r = await ui('check', step.expect);
    if (!r.ok) throw new Error(r.error);
    return;
  }
  if (step.wait) {
    const w = step.wait;
    const timeout = w.timeout_ms ?? WAIT_TIMEOUT_MS;
    // A result panel stays open until the next input. Batch bridge calls
    // in long matches. Core::cmd still steps every 16 ms in order.
    const longMatch = timeout >= 60_000 && w.until?.modals?.at(-1) === 'modal.post_match';
    const stride = longMatch ? 30 * FRAME_MS : FRAME_MS;
    for (let waited = 0; ; waited += stride) {
      const settledOk = !w.settled || (await ui('settled'));
      const until = w.until ? await ui('check', w.until) : { ok: true };
      // Let the view lay out what the advanced clock changed before the next step reads bounds.
      if (settledOk && until.ok) return waited > 0 ? synced() : undefined;
      if (waited >= timeout) throw new Error(`wait timed out after ${timeout} ms: ${until.error ?? 'not settled'}`);
      await ui('cmd', { advance: Math.min(stride, timeout - waited) });
    }
  }
  if (!step.do) return; // note only
  switch (step.do) {
    case 'click':
      return click(center((await node(step.id)).bounds));
    // One tap on a card of the library only explains it (a click there is the pair, see editRune).
    case 'ask':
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
      if (mobile) {
        const kbOpen = await evaluate(`document.getElementById('artificers-kb-bar')?.dataset.open === '1'`);
        if (!kbOpen) throw new Error(`tapping ${step.id} did not open #artificers-kb-bar`);
        const activeId = await evaluate(`document.activeElement?.id ?? ''`);
        if (activeId !== 'artificers-kb-input') throw new Error(`#artificers-kb-input not focused (active=${activeId})`);
        await evaluate(`(() => { const el = document.getElementById('artificers-kb-input'); if (el) el.setSelectionRange(0, el.value.length); })()`);
        await keyEvent('keyDown', 'Backspace');
        await keyEvent('keyUp', 'Backspace');
        for (const ch of step.text) await typeChar(ch);
        await synced();
        const doneRect = await evaluate(`(() => { const r = document.getElementById('artificers-kb-done').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; })()`);
        await touchTap(doneRect);
        const stillOpen = await evaluate(`document.getElementById('artificers-kb-bar')?.dataset.open === '1'`);
        if (stillOpen) {
          throw new Error('#artificers-kb-done ignored touchTap in type step (MF-P1-2)');
        }
        return;
      }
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
      if (n.role === 'Select' && (await ui('view')).open_select !== step.id) {
        await click(center(n.bounds));
        const v = await ui('view');
        if (v.open_select !== step.id) throw new Error(`${step.id} dropdown did not open`);
      }
      let opts = await ui('options', step.id);
      const index = opts.findIndex(o => o.label === step.option);
      // Use the same page buttons as a player. Off-page cards must never
      // publish clickable rects, and browsing must leave the room alone.
      if (index >= 0 && step.id === 'select.lobby.map') {
        const visited = new Set();
        while (!opts[index]?.rect) {
          const p = (await ui('view')).arena_picker;
          if (!p || visited.has(p.start)) throw Error('Map gallery cannot reach ' + step.option);
          visited.add(p.start);
          const control = p.controls[index < p.start ? 'Prev' : 'Next'];
          if (!control) throw Error('Missing map page button');
          await click(center(control));
          if ((await node(step.id)).value !== n.value) throw Error('Paging changed the map');
          opts = await ui('options', step.id);
        }
      }
      const o = opts.find((o) => o.label === step.option);
      if (!o) throw new Error(`${step.id} has no option ${JSON.stringify(step.option)} (has ${opts.map((o) => o.label).join(', ')})`);
      if (!o.enabled) throw new Error(`${step.id} option ${step.option} is disabled`);
      if (!o.rect) throw new Error(`${step.id} option ${step.option} is not drawn`);
      return click(center(o.rect));
    }
    case 'key':
      return press(step.key);
    case 'capture': {
      const inp = step.input ?? '';
      if (inp.startsWith('key:')) {
        const code = inp.slice(4);
        if (LONE_MODIFIERS.has(code)) {
          await keyEvent('rawKeyDown', code);
          await keyEvent('keyUp', code);
          return synced();
        }
        return press(code);
      }
      if (inp.startsWith('mouse:')) {
        const idx = Number(inp.slice(6));
        const btnName = ['left', 'middle', 'right', 'back', 'forward'][idx] ?? 'left';
        const btnMask = [1, 4, 2, 8, 16][idx] ?? 1;
        let pt = { x: W / 2, y: H / 2 };
        if (btnName === 'left') {
          const snap = await ui('snapshot');
          const cap = Object.entries(snap.nodes).find(([k, n]) => k.startsWith('btn.controls.bind.') && n.selected && n.bounds);
          if (cap) pt = center(cap[1].bounds);
        }
        await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pt.x, y: pt.y, modifiers: mods });
        await synced();
        await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: pt.x, y: pt.y, button: btnName, buttons: btnMask, clickCount: 1, modifiers: mods });
        await synced();
        await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: pt.x, y: pt.y, button: btnName, buttons: 0, clickCount: 1, modifiers: mods });
        return synced();
      }
      throw new Error(`unsupported capture input ${JSON.stringify(inp)}`);
    }
    case 'unbind': {
      const p = center((await node(step.id)).bounds);
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, modifiers: mods });
      await synced();
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: p.x, y: p.y, button: 'right', buttons: 2, clickCount: 1, modifiers: mods });
      await synced();
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: p.x, y: p.y, button: 'right', buttons: 0, clickCount: 1, modifiers: mods });
      return synced();
    }
    case 'drag': {
      const a = center((await node(step.from)).bounds);
      if (step.via) return dragVia(a, step.via, step.to);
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
      if (step.op === 'tap_at') {
        // A real one-finger tap (touchStart, touchEnd) at a canvas point, e.g. the Live Trial
        // respawn pick on a phone.
        await releaseAllTouches();
        const pt = { id: nextTouchId++, x: p.x, y: p.y };
        await touchDispatch('touchStart', [pt]);
        await synced();
        await touchDispatch('touchEnd', [pt]);
        return synced();
      }
      const useMouse = mobile && step.id === 'canvas.hud.world';
      if (useMouse) {
        await releaseAllTouches();
        await waitMouseReady();
      }
      if (step.op === 'paint') {
        mods |= 8;
        await keyEvent('rawKeyDown', 'ShiftLeft');
        await (useMouse ? mouseClick(p) : click(p));
        await keyEvent('keyUp', 'ShiftLeft');
        mods &= ~8;
        return synced();
      }
      return useMouse ? mouseClick(p) : click(p);
    }
    case 'hold': {
      // Real multi-touch dispatch through ui_view/input.rs (Role::Hold).
      if (step.down) {
        const p = center((await node(step.id)).bounds);
        const existing = heldTouches.get(step.id);
        const pt = existing ?? { id: nextTouchId++, x: p.x, y: p.y };
        heldTouches.set(step.id, pt);
        await touchDispatch('touchStart', [pt]);
      } else {
        const pt = heldTouches.get(step.id);
        heldTouches.delete(step.id);
        if (pt) await touchDispatch('touchEnd', [pt]);
      }
      return synced();
    }
    case 'tick': {
      // Keep a 90-second Live Trial advance within the per-command timeout
      // on slow renderers. Split only at exact model frame boundaries.
      const batch = 250 * FRAME_MS;
      for (let left = step.ms; left > 0; left -= batch) {
        await ui('cmd', { advance: Math.min(left, batch) });
      }
      return synced();
    }
    case 'reload':
      await ui('cmd', { reload: true });
      return synced();
    default:
      throw new Error(`unknown action ${step.do}`);
  }
}

// --- UI-8: bounds in the viewport (and safe area + >= MIN_TOUCH_TARGET in CompactTouch), actionable nodes not overlapping.
const layoutIssues = new Map();
let reportedSafeArea = safeArea;
function checkLayout(snap) {
  const known = new Set(layoutIssues.keys());
  inspectLayout(snap, W, H, reportedSafeArea, layoutIssues);
  // At once, with the walk's own output around it: a rare one must not wait for the summary.
  for (const [k, issue] of layoutIssues) if (!known.has(k)) console.log('  layout: ' + issue);
}
// Shared walks have a different viewport and safe area in each browser context.
function inspectLayout(snap, width, height, insets, issues) {
  const compact = snap.layout === 'compact_touch';
  const sa = compact ? insets : { top: 0, right: 0, bottom: 0, left: 0 };
  const nodes = Object.entries(snap.nodes).filter(([, n]) => n.bounds);
  const actionable = (id, n) => ACTIONABLE.has(n.role) ||
    (id === 'badge.title.profile_preview' && n.enabled);
  for (const [id, n] of nodes) {
    const b = n.bounds;
    if (b.x < sa.left - 1 || b.y < sa.top - 1 || b.x + b.w > width - sa.right + 1 || b.y + b.h > height - sa.bottom + 1)
      // With the screen and its row, left to right: whatever grew there is the cause.
      issues.set(`out:${id}`, `${id} outside ${width}x${height} (safe ${JSON.stringify(sa)}): ${JSON.stringify(b)} on ${snap.active_screen} after ${JSON.stringify(lastStep)}, row: ${nodes
        .filter(([, m]) => m.bounds.y < b.y + b.h && m.bounds.y + m.bounds.h > b.y && m.bounds.h < 80).sort(([, m], [, n]) => m.bounds.x - n.bounds.x)
        .map(([i, m]) => `${i} ${m.bounds.x}+${m.bounds.w}${m.value ? ` "${m.value}"` : ''}`).join(', ')}`);
    if (compact && n.enabled && actionable(id, n) && id !== 'canvas.hud.world') {
      const min = id.startsWith('station.hub.') ? 56 : id.startsWith('hold.hud.touch.') ? MIN_PAD_TARGET : MIN_TOUCH_TARGET;
      if (b.w < min - 1 || b.h < min - 1)
        issues.set(`touch:${id}`, `${id} smaller than ${min}x${min} CSS px: ${b.w}x${b.h}`);
    }
  }
  // Add stands in the explanation of a card, which lies over the library until the next press.
  const act = nodes.filter(([id, n]) => actionable(id, n) && id !== 'canvas.hud.world' && id !== 'btn.craft.add_rune');
  for (let i = 0; i < act.length; i++)
    for (let j = i + 1; j < act.length; j++) {
      const [a, A] = act[i], [b, B] = act[j];
      const ix = Math.min(A.bounds.x + A.bounds.w, B.bounds.x + B.bounds.w) - Math.max(A.bounds.x, B.bounds.x);
      const iy = Math.min(A.bounds.y + A.bounds.h, B.bounds.y + B.bounds.h) - Math.max(A.bounds.y, B.bounds.y);
      if (ix > 1 && iy > 1) issues.set(`ov:${a}|${b}`, `${a} overlaps ${b}`);
    }
}

function checkLiveCastLog(snap) {
  const log = snap.nodes['panel.post.cast_log'];
  const lines = log?.value?.split('\n') ?? [];
  let seconds = -1;
  for (const line of lines) {
    const match = /^(\d+):([0-5]\d) · .+ · .+/.exec(line);
    if (!match) throw Error('A live cast is missing its time, caster or spell');
    const next = Number(match[1]) * 60 + Number(match[2]);
    if (next < seconds) throw Error('Live cast times went backwards');
    seconds = next;
  }
  // Three bots keep casting after the opening exchange. Several spells
  // can really land at 0:00. Check the full log beyond the first screen.
  if (seconds < 1) throw Error('The Live Trial cast log never advanced past 0:00');
  console.log('  Live Trial cast log: '+lines.length+' casts through '+seconds+' seconds');
}

// Live Trial and practice share a sim phase. A model-only timer can pass
// the value checks without ever appearing in the rendered top row.
function checkLiveHud(snap) {
  const [banner, timer, lives] = ['hud.banner.turn', 'hud.timer.turn', 'hud.round.counter']
    .map(id => snap.nodes[id]?.bounds);
  const { left, top, right, bottom } = reportedSafeArea;
  if (!banner || !timer || !lives || timer.w <= 0 || timer.h <= 0 ||
      timer.x < left - 1 || timer.x + timer.w > W - right + 1 ||
      timer.y < top - 1 || timer.y + timer.h > H - bottom + 1 ||
      timer.x < banner.x + banner.w - 1 || timer.x + timer.w > lives.x + 1 ||
      timer.y >= lives.y + lives.h || timer.y + timer.h <= lives.y) {
    throw Error('Live Trial clock missing or clipped ' + JSON.stringify({banner, timer, lives}));
  }
  // Long numbers once pushed the network readout over the clock on a phone.
  const net = snap.nodes['hud.net.transport']?.bounds;
  for (const box of [banner, timer, lives]) {
    if (net && net.x < box.x + box.w - 1 && box.x < net.x + net.w - 1 &&
        net.y < box.y + box.h - 1 && box.y < net.y + net.h - 1)
      throw Error('The network readout covers the top banner ' + JSON.stringify({net, box}));
  }
  if (snap.layout === 'compact_touch' &&
      /^(Knocked out|Choose respawn|Dropping you in)/.test(snap.nodes['hud.banner.turn']?.value ?? '') &&
      !snap.nodes['hud.dock.spells']) return; // Taps go to the arena during a pick.
  // A spell of several stages names who hits ("Ball hits 14 · Water hits 5").
  // The inspect cards compare both clocks. A Live countdown and the
  // Swift tooltip must still report the actual wait in seconds.
  const ids = Array.from({ length: 7 }, (_, i) => 'btn.hud.spell.' + i);
  for (const id of [...ids, 'btn.hud.utility']) {
    const {value, tooltip: tip} = snap.nodes[id] ?? {};
    if (value !== 'ready' && !/^(?:1 second|(?:[2-9]|[1-9]\d+) seconds)$/.test(value))
      throw Error(id + ' lacks a Live countdown in seconds: ' + value);
    const labels = [tip?.summary, ...(tip?.chips ?? [])].join(' ');
    if (id === 'btn.hud.utility') {
      if (!/\bCooldown \d+(?:\.\d+)?s\b/.test(labels) || /\b\d+[ -]turns?\b/.test(labels))
        throw Error(id + ' lacks a live cooldown in seconds');
      continue;
    }
    if (!/Every (?:\d+(?:st|nd|rd|th) )?turn · \d+(?:\.\d+)?s live\b/.test(labels) ||
        !/\b(?:Peak hit|[A-Z][\w ]* hits) \d+\b/.test(labels) || !/\d+(?:\.\d+)?px\b/.test(labels) ||
        !/\b\d+ pts?\b/.test(labels) || /\b\d+[ -]turns?\b/.test(tip?.summary))
      throw Error(id + ' lacks comparable waits, damage or effect size: ' + labels);
  }
}

// The capacity error can exist in the model but sit below a scroll
// clip on a phone. Require a visible explanation above the start bar.
function checkMapCapacity(snap) {
  const error = snap.nodes['err.lobby.cannot_start'];
  const start = snap.nodes['btn.lobby.start_match'];
  const {left, top, right, bottom} = reportedSafeArea;
  const b = error?.bounds;
  if (!b || b.w <= 0 || b.h <= 0 || b.x < left - 1 || b.y < top - 1 ||
      b.x + b.w > W - right + 1 || b.y + b.h > H - bottom + 1 ||
      !start?.bounds || start.enabled || b.y + b.h > start.bounds.y + 1)
    throw Error('Map capacity is hidden or Start is available: ' + JSON.stringify({b,start:start?.bounds}));
}

function checkPracticeHud(snap) {
  checkLayout(snap);
  if (snap.nodes['hud.timer.turn']?.bounds) throw Error('Practice unexpectedly shows a clock');
  if (!snap.nodes['toggle.sandbox.no_cooldowns']?.selected)
    throw Error('Trial Lab no-cooldowns toggle did not default to on');
}

// --- Screenshots, one per distinct screen, modal, visible error or explicit status check.
const shotKeys = new Set();
async function maybeShot(snap, suiteTag, i, checkpoint) {
  checkLayout(snap);
  if (!shotDir) return;
  const errs = Object.keys(snap.nodes).filter((k) => k.startsWith('err.')).sort();
  const top = snap.open_modals.at(-1) ?? snap.active_screen;
  const tabs = Object.entries(snap.nodes).filter(([k, n]) => n.role === 'Tab' && n.selected && /^tab\.(settings|wardrobe|anvil)\./.test(k)).map(([k]) => k.split('.').pop());
  const key = checkpoint ? `${suiteTag}-${checkpoint}-${i}` : `${top}|${errs.join(',')}|${tabs.join(',')}`;
  if (shotKeys.has(key)) return;
  shotKeys.add(key);
  const name = (checkpoint ? key : `${top}${tabs.length ? '@' + tabs.join('+') : ''}${errs.length ? '--' + errs.join('+') : ''}`).replace(/[^a-z0-9_.+-]/gi, '_').slice(0, 150);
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
console.log(`ui-walk: ${W}x${H}${mobile ? ' (mobile compact_touch)' : ''}, ${hub ? 1 : files.length} suite(s), dist on :${port}`);
let failed = 0;
const results = [];
let welcomeEvidence;
if (hub) {
  const started = Date.now();
  try {
    await acceptWelcome({send, evaluate, mobile, checkpoint:maybeShot});
    const first = await synced();
    if (mobile && first.safe_area) reportedSafeArea = first.safe_area;
    await hub.runHubWalk({
      ui, evaluate, synced, click, mouse, center, keyEvent, press, touchDispatch, sleep, mobile, W, H,
      nextFinger: () => nextTouchId++, checkpoint: maybeShot, network: hubNetwork, safeArea,
      async enterFallback() {
        const url = new URL(pageUrl);
        url.searchParams.set('lab', 'ui');
        await send('Page.navigate', { url: url.href });
        const started = Date.now();
        while (Date.now() - started < 45000) {
          const ready = await evaluate('location.search.includes("lab=ui") && typeof window.__artificers_ui?.view==="function"').catch(()=>false);
          if (ready) return assertNoWelcome({send, evaluate, mobile});
          await sleep(75);
        }
        throw Error('Fallback did not load');
      },
    });
    if (layoutIssues.size || consoleErrors.length) throw Error('Lab layout or console errors, see report below');
    console.log(`pass Local Lab, stations, options, Reset Lab, Practice and Simulator-only Quick Duel (${((Date.now()-started)/1000).toFixed(1)}s)`);
    results.push({ suite: 'hub_e2e', pass: true });
  } catch (e) {
    failed++;
    console.log('FAIL local Lab: ' + e.message);
    results.push({ suite: 'hub_e2e', pass: false, failure: e.message });
    if (shotDir) {
      await mkdir(shotDir, { recursive: true });
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await writeFile(join(shotDir, 'FAIL-hub.png'), Buffer.from(data, 'base64'));
    }
  }
  await finishWalk();
}
const SUPPRESSED_AUDIO_BEDS = new Set([
  'rain',
  'cellar_wind',
  'drone_menu',
  'match_pulse',
  'sd_bed',
  'chord_swell',
  'sting_victory',
  'sting_defeat',
]);
const musicObs = {
  title: null,
  lobby: null,
  crafting: null,
  match: null,
  matchLayers: null,
  intensities: new Set(),
  postMatch: null,
  titleTrack: null,
  lobbyTrack: null,
  manifest: null,
  decoded: 0,
  cacheSize: 0,
  cacheMax: 0,
  cacheHits: 0,
  audioErrors: 0,
  track: null,
  fallback: null,
  bootResumeAttempted: false,
  bootDecoded: 0,
  bootPreloadedSlot: null,
  bootPreloadedTrack: null,
  bootCtx: null,
  immediateStarts: 0,
  suppressedViolations: new Set(),
  creditsRendered: false,
  creditsBounds: null,
};
// Before ANY user gesture: verify AudioContext.resume() was attempted at boot and the first
// menu track preloads + decodes without waiting for a click/tap (Audio-Polish).
{
  const t0 = Date.now();
  while (Date.now() - t0 < 5000) {
    const raw = await evaluate(`window.__artificers_audio?.snapshot?.()`).catch(() => null);
    if (raw) {
      const a = JSON.parse(raw);
      musicObs.bootResumeAttempted = !!a.resumeAttempted;
      musicObs.bootDecoded = Math.max(musicObs.bootDecoded, a.musicDecoded ?? 0);
      musicObs.bootPreloadedSlot = a.preloadedSlot ?? musicObs.bootPreloadedSlot;
      musicObs.bootPreloadedTrack = a.preloadedTrack ?? musicObs.bootPreloadedTrack;
      musicObs.bootCtx = a.ctx ?? musicObs.bootCtx;
      musicObs.manifest = a.musicManifest ?? musicObs.manifest;
      musicObs.fallback = a.musicFallback ?? musicObs.fallback;
      for (const p of a.suppressedActive ?? []) musicObs.suppressedViolations.add(`boot:${p}`);
      if ((a.suppressedStarted ?? 0) > 0) musicObs.suppressedViolations.add(`boot:started=${a.suppressedStarted}`);
      if (a.musicManifest === 'ready' && (a.musicDecoded ?? 0) >= 1) break;
      if (a.musicManifest === 'failed') break;
    }
    await sleep(50);
  }
}
// Preserve the pre-gesture audio check above. The first choice, including
// asynchronous profile persistence and reload, runs on the real clock.
try {
  if (checkWelcome) {
    welcomeEvidence = await runWelcomeWalk({
      send, evaluate, mobile, W, H, pageUrl, mainTarget:targetId,
      safeArea: opt['safe-area'] ? safeArea : null, checkpoint:maybeShot, checkLayout,
    });
    if (layoutIssues.size || consoleErrors.length) throw Error('Welcome layout or console errors');
    console.log('pass First visit, name by Enter, guest, invite consent, reload and denied storage');
    results.push({suite:'welcome_e2e',pass:true});
  } else {
    await acceptWelcome({send, evaluate, mobile});
  }
} catch (error) {
  failed++;
  results.push({suite:'welcome_e2e',pass:false,failure:error.message});
  console.log('FAIL welcome: ' + error.message);
  await finishWalk();
}
if (opt.welcome) await finishWalk();
if (opt.feedback) {
  if (opt['safe-area']) await ui('cmd', {safe_area: safeArea});
  await checkFeedback(true);
  await finishWalk();
}
await ui('cmd', { manual_clock: true });
if (mobile) {
  await ui('cmd', { layout: 'compact_touch' });
  await ui('cmd', { safe_area: safeArea });
  await ui('cmd', { reset_coverage: true });
  const v = await synced();
  if (v.safe_area) reportedSafeArea = v.safe_area;
}
// Give the canvas keyboard focus (mouse on desktop only; mobile uses touch + #artificers-kb-bar).
if (!mobile) {
  await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: 1, y: 1, button: 'left', clickCount: 1 });
  await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: 1, y: 1, button: 'left', clickCount: 1 });
}
async function checkFeedback(full) {
  try {
    await feedbackTest.walk({ui, send, evaluate, mobile, sleep, click, press, center, synced, checkLayout, shotDir, full});
    if (layoutIssues.size || consoleErrors.length) throw Error('Layout or console error in feedback');
    console.log(full ? 'pass Private feedback: cancellation, privacy, failure, retry and receipt' : 'pass Feedback opens in Lab options and cancels without sending');
    results.push({suite:'feedback', pass:true});
  } catch (e) {
    failed++;
    results.push({suite:'feedback', pass:false, failure:e.message});
    console.log('FAIL feedback: '+e.message);
  }
}
if (checkWelcome && !opt.welcome) await checkFeedback(false);
async function sampleAudio(snap, isReal) {
  const cred = snap.nodes['readout.settings.credits'];
  if (cred && (cred.value ?? '').includes('ACE Music (acemusic.ai)') && cred.bounds && cred.bounds.w > 0 && cred.bounds.h > 0) {
    musicObs.creditsRendered = true;
    musicObs.creditsBounds = cred.bounds;
  }
  const raw = await evaluate(`window.__artificers_audio?.snapshot?.()`).catch(() => null);
  if (!raw) return;
  const a = JSON.parse(raw);
  musicObs.manifest = a.musicManifest ?? musicObs.manifest;
  musicObs.decoded = Math.max(musicObs.decoded, a.musicDecoded ?? 0);
  musicObs.cacheSize = a.musicCacheSize ?? musicObs.cacheSize;
  musicObs.cacheMax = a.musicCacheMax ?? musicObs.cacheMax;
  musicObs.cacheHits = Math.max(musicObs.cacheHits, a.musicCacheHits ?? 0);
  musicObs.audioErrors = Math.max(musicObs.audioErrors, a.errors ?? 0);
  musicObs.immediateStarts = Math.max(musicObs.immediateStarts, a.immediateStarts ?? 0);
  if (a.musicTrack) musicObs.track = a.musicTrack;
  musicObs.fallback = a.musicFallback ?? musicObs.fallback;
  if (!a.musicFallback) {
    for (const p of a.suppressedActive ?? []) musicObs.suppressedViolations.add(`active:${p}`);
    for (const p of a.live ?? []) {
      if (SUPPRESSED_AUDIO_BEDS.has(p)) musicObs.suppressedViolations.add(`live:${p}`);
    }
    if ((a.suppressedStarted ?? 0) > 0) {
      musicObs.suppressedViolations.add(`started=${a.suppressedStarted}`);
    }
  }
  const hasPost = snap.open_modals.includes('modal.post_match');
  if (snap.active_screen === 'screen.title' && snap.open_modals.length === 0) {
    musicObs.title = a.musicSlot;
    if (a.musicTrack) musicObs.titleTrack = a.musicTrack;
  } else if (snap.active_screen === 'screen.lobby_room' && snap.open_modals.length === 0) {
    musicObs.lobby = a.musicSlot;
    if (a.musicTrack) musicObs.lobbyTrack = a.musicTrack;
  } else if (['screen.spellcraft', 'screen.world_canvas', 'screen.pixel_wardrobe'].includes(snap.active_screen)) {
    musicObs.crafting = a.musicSlot;
  } else if (isReal && snap.active_screen === 'screen.match_hud' && hasPost) {
    musicObs.postMatch = a.musicSlot;
  } else if (isReal && snap.active_screen === 'screen.match_hud' && snap.open_modals.length === 0) {
    musicObs.match = a.musicSlot;
    if (a.musicLayers) musicObs.matchLayers = a.musicLayers;
    if (a.musicIntensity) musicObs.intensities.add(a.musicIntensity);
  }
}
// Wait briefly after the first gesture for immediate menu playback when running desktop walk.
if (!mobile) {
  const t0 = Date.now();
  while (Date.now() - t0 < 5000) {
    const raw = await evaluate(`window.__artificers_audio?.snapshot?.()`).catch(() => null);
    if (raw) {
      const a = JSON.parse(raw);
      if (a.musicManifest === 'ready' && (a.musicDecoded ?? 0) >= 1 && a.musicTrack) break;
      if (a.musicManifest === 'failed') break;
    }
    await sleep(50);
  }
  await sampleAudio(await ui('snapshot'), false);
}
for (const f of files) {
  const suite = JSON.parse(await readFile(f, 'utf8'));
  // Suites under tests/ui/real/ and tests/ui/mobile/real/ run on the real local services; the others on D1's stubs.
  const real = f.split(/[\\/]/).some((d) => d === 'real' || d === 'relay');
  const layout = suite.setup?.layout ?? (mobile ? 'compact_touch' : 'desktop');
  await releaseAllTouches();
  await ui('cmd', { reset: { relay_down: !!suite.setup?.relay_down, real, layout } });
  await synced();
  await sampleAudio(await ui('snapshot'), real);
  // The same suite with a party connected, whose controls take more room (--in-party).
  if (opt['in-party']) {
    if (real) throw Error('--in-party works with the scripted services only');
    for (const step of [
      {do: 'click', id: 'station.hub.simulator'}, {do: 'click', id: 'btn.party.open'},
      {do: 'click', id: 'btn.party.create'}, {wait: {settled: true}},
      {expect: {nodes: ['readout.party.code']}}, {do: 'click', id: 'btn.party.close'}, {expect: {screen: 'screen.title', modals: []}},
    ]) await runStep(step);
  }
  const tag = basename(f, '.json');
  let failure = null;
  const t0 = Date.now();
  for (let i = 0; i < suite.steps.length; i++) {
    try {
      // Fixture Click is the same activation as UiAction::Click in the
      // headless walker. Drive the physical pointer sequence here.
      // walkEmitters still sends individual taps to test the deadline.
      let step=suite.steps[i];
      // Waiting for a party's own notices to clear takes seconds off a match clock.
      if (opt['in-party'] && step.expect?.node === 'hud.timer.turn')
        step = {expect: {node: 'hud.timer.turn'}};
      // The four-player bot match can end before Sudden Death. Only an
      // actual game result can replace that one mid-match clock check.
      // Both scripted Suite L walks always reach SD and check its bounds.
      let finished = false;
      if (step.or_finished_by_tick !== undefined) {
        if (!real || step.expect?.node !== 'hud.timer.turn' || step.expect?.value !== 'SD')
          throw Error('An early finish is only valid for the Live Trial SD check');
        const snap = await ui('snapshot');
        if (snap.open_modals.includes('modal.post_match')) {
          const st = await evaluate('window.__artificers_game.state()');
          if (!st.live || !(st.tick > 0 && st.tick <= step.or_finished_by_tick) ||
              !(st.outcome === 'draw' || Number.isInteger(st.outcome?.win)) ||
              !snap.nodes['readout.post.winner']?.bounds)
            throw Error('Missing confirmed early Live Trial result at tick '+st.tick);
          finished = true;
          console.log('  Live Trial finished at tick '+st.tick+' before the SD check');
        }
      }
      if (finished) {
        await runStep({expect:{modals:['modal.post_match']}});
      } else if (step.do==='click' && step.id?.startsWith('card.craft.rune.')) {
        await editRune(step.id);
      } else if (step.do==='click' && step.id?.startsWith('slot.craft.rune.') && (await node(step.id)).selected) {
        const before=recipeState(await ui('snapshot'));
        await runStep(step);
        // A preceding selection can already be the first half of the pair.
        if (recipeState(await ui('snapshot'))===before) await runStep(step);
      } else {
        await runStep(step);
      }
      const snap = await ui('snapshot');
      const clock = !finished && step.expect?.node === 'hud.timer.turn';
      if (clock) checkLiveHud(snap);
      if (step.check_live_log) checkLiveCastLog(snap);
      if (step.expect?.node === 'err.lobby.cannot_start' &&
          snap.nodes['err.lobby.cannot_start']?.label?.startsWith('This map fits'))
        checkMapCapacity(snap);
      if (mobile) await releaseStaleTouches(snap);
      const syncing = step.expect?.node === 'badge.lobby.map_syncing';
      if (syncing) {
        const b = snap.nodes['badge.lobby.map_syncing']?.bounds;
        if (!b || b.h <= 0 || b.w <= 0 || b.y < reportedSafeArea.top - 1)
          throw Error('The map sync status does not fit above the players');
      }
      await maybeShot(snap, tag, i, clock ? 'timer' : syncing ? 'map-sync' : null);
      await sampleAudio(snap, real);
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
if (opt.arenas) {
  try {
    const {walkArenas} = await import('./arena-e2e.mjs');
    const count = await walkArenas({
      ui, send, evaluate, runStep, synced, click, center, press, touchPath, checkLayout,
      mobile, W, H, safeArea: reportedSafeArea, shotDir,
    });
    console.log('pass Arena picker (' + count + ' starter previews, 4 matches, back to Lab and saved map)');
    results.push({suite:'arenas', pass:true});
  } catch (error) {
    failed++;
    console.log('FAIL Arena picker: ' + error.stack);
    results.push({suite:'arenas', pass:false, failure:error.message});
    if (shotDir) {
      const {data} = await send('Page.captureScreenshot', {format:'png'});
      await mkdir(shotDir, {recursive:true});
      await writeFile(join(shotDir,'FAIL-arenas.png'),Buffer.from(data,'base64'));
    }
  }
  await finishWalk();
}
if (livePick) {
  try {
    const {walkLivePick} = await import('./live-pick-walk.mjs');
    const r = await walkLivePick({
      ui, send, evaluate, runStep, click, mobile, W, H, shotDir, touchDispatch, synced,
      tap: async (p) => {
        const pt = { id: nextTouchId++, x: p.x, y: p.y };
        await touchDispatch('touchStart', [pt]);
        await synced();
        await touchDispatch('touchEnd', [pt]);
        await synced();
      },
      log: (m) => console.log('  live-pick: ' + m),
    });
    console.log(`pass Live Trial far-side respawn pick on a Large map (${mobile ? 'tap' : 'click'}, dropped at ${JSON.stringify(r.at)} for cell ${JSON.stringify(r.picked)}, tick ${r.tick})`);
    results.push({suite: 'live-pick', pass: true});
  } catch (error) {
    failed++;
    console.log('FAIL Live Trial far-side respawn pick: ' + error.stack);
    results.push({suite: 'live-pick', pass: false, failure: error.message});
    if (shotDir) {
      const {data} = await send('Page.captureScreenshot', {format: 'png'});
      await mkdir(shotDir, {recursive: true});
      await writeFile(join(shotDir, 'FAIL-live-pick.png'), Buffer.from(data, 'base64'));
    }
  }
  await finishWalk();
}
if (opt.leader) {
  try {
    const {walkLeader} = await import('./leader-walk.mjs');
    const n = await walkLeader({ui, send, evaluate, runStep, synced, W, H, shotDir, log: (m) => console.log('  leader: ' + m)});
    console.log(`pass The leader's crown and ${n} taken lives (${mobile ? 'phone' : 'desktop'})`);
    results.push({suite: 'leader', pass: true});
  } catch (error) {
    failed++;
    console.log('FAIL The leader of a Live Trial: ' + error.stack);
    results.push({suite: 'leader', pass: false, failure: error.message});
  }
  await finishWalk();
}
if (opt['bot-strip']) {
  try {
    if (!shotDir) throw Error('--bot-strip needs --shots DIR');
    const {filmBot} = await import('./bot-strip.mjs');
    const n = await filmBot({turns: Number(opt['bot-strip']), arena: opt['bot-map'], ui, send, evaluate, runStep, synced, W, H, shotDir,
      log: (m) => console.log('  bot: ' + m)});
    console.log(`pass Bot strips (${n} turns)`);
    results.push({suite: 'bot-strip', pass: true});
  } catch (error) {
    failed++;
    console.log('FAIL Bot strips: ' + error.stack);
    results.push({suite: 'bot-strip', pass: false, failure: error.message});
  }
  await finishWalk();
}
if (opt['replay-strip']) {
  try {
    if (!shotDir) throw Error('--replay-strip needs --shots DIR');
    const {filmReplay} = await import('./replay-strip.mjs');
    const n = await filmReplay({file: opt['replay-strip'], from: Number(opt['strip-from'] ?? 0), to: Number(opt['strip-to'] ?? Infinity),
      every: Number(opt['strip-every'] ?? 6), ui, send, runStep, synced, sleep, shotDir, log: (m) => console.log('  replay: ' + m)});
    console.log(`pass Replay strip (${n} pictures)`);
    results.push({suite: 'replay-strip', pass: true});
  } catch (error) {
    failed++;
    console.log('FAIL Replay strip: ' + error.stack);
    results.push({suite: 'replay-strip', pass: false, failure: error.message});
  }
  await finishWalk();
}
if (opt['bot-think']) {
  try {
    const {walkBotThink} = await import('./bot-think.mjs');
    const rows = await walkBotThink({turns: Number(opt['bot-think']), slow: Number(opt.slow ?? 1), easy: opt.bot === 'easy', team: opt['bot-team'], arena: opt['bot-map'], ui, send, evaluate, runStep, shotDir,
      log: (m) => console.log('  bot: ' + m)});
    console.log(`pass Bot thinking (${rows.length} turns)`);
    results.push({suite: 'bot-think', pass: true});
  } catch (error) {
    failed++;
    console.log('FAIL Bot thinking: ' + error.stack);
    results.push({suite: 'bot-think', pass: false, failure: error.message});
  }
  await finishWalk();
}
if (opt.jump) {
  try {
    const {walkJump} = await import('./jump-walk.mjs');
    const r = await walkJump({ui, send, evaluate, runStep, touchDispatch, synced, mobile, W, H, shotDir,
      log: (m) => console.log('  jump: ' + m)});
    console.log(`pass Jump (${mobile ? 'thumbstick' : 'keyboard'}, px risen: ${JSON.stringify(r)})`);
    results.push({suite: 'jump', pass: true});
  } catch (error) {
    failed++;
    console.log('FAIL Jump: ' + error.stack);
    results.push({suite: 'jump', pass: false, failure: error.message});
  }
  await finishWalk();
}
if (suitesOnly) await finishWalk();
const checkAudioPolish =
  files.some((f) => ['suite_a_title_settings.json', 'suite_f_real_match.json', 'suite_g_phone_play.json'].includes(basename(f)));
if (checkAudioPolish) {
  const errs = [];
  if (musicObs.manifest !== 'ready') errs.push(`manifest=${musicObs.manifest} (want ready)`);
  if (!musicObs.bootResumeAttempted) errs.push(`bootResumeAttempted=false (want true at startup)`);
  if (musicObs.bootDecoded < 1) errs.push(`bootDecoded=${musicObs.bootDecoded} (want >=1 menu track pre-decoded before first gesture)`);
  if (musicObs.decoded < 1 || !musicObs.track) errs.push(`decoded=${musicObs.decoded} track=${musicObs.track} (want >=1 decoded track playing)`);
  if (musicObs.immediateStarts < 1) errs.push(`immediateStarts=${musicObs.immediateStarts} (want >=1 zero-fade immediate start)`);
  if (musicObs.fallback) errs.push(`fallback=${musicObs.fallback} (want false)`);
  if (musicObs.suppressedViolations.size > 0) {
    errs.push(`suppressed ambience/score beds played: ${[...musicObs.suppressedViolations].join(', ')}`);
  }
  if (files.some((f) => ['suite_a_title_settings.json', 'suite_g_phone_play.json'].includes(basename(f))) && !musicObs.creditsRendered) {
    errs.push('readout.settings.credits missing or zero-sized in modal.settings');
  }
  if (!mobile && files.some((f) => basename(f) === 'suite_f_real_match.json')) {
    if (musicObs.title !== 'menu') errs.push(`title slot=${musicObs.title} (want menu)`);
    if (musicObs.lobby !== 'lobby') errs.push(`lobby slot=${musicObs.lobby} (want lobby)`);
    if (files.some((f) => /suite_[bcde]_/.test(basename(f))) && musicObs.crafting !== 'crafting') {
      errs.push(`crafting slot=${musicObs.crafting} (want crafting)`);
    }
    if (musicObs.match !== 'match') errs.push(`match slot=${musicObs.match} (want match)`);
    if (!musicObs.matchLayers) errs.push('match track has no layers (want calm, active and critical)');
    if (!musicObs.intensities.has('Active')) {
      errs.push(`match intensities=${[...musicObs.intensities].join(',') || 'none'} (want Active on the local turn)`);
    }
    if (musicObs.postMatch !== 'victory' && musicObs.postMatch !== 'defeat') {
      errs.push(`post_match slot=${musicObs.postMatch} (want victory or defeat)`);
    }
    if (musicObs.cacheMax > 0 && musicObs.cacheSize > musicObs.cacheMax) {
      errs.push(`musicCacheSize=${musicObs.cacheSize} exceeded cap ${musicObs.cacheMax}`);
    }
    if (files.some((f) => /suite_[bcde]_/.test(basename(f))) && musicObs.cacheHits < 1) {
      errs.push(`musicCacheHits=${musicObs.cacheHits} (want >=1 LRU cache hit across Menu<->Crafting<->Match transitions)`);
    }
    if (musicObs.audioErrors > 0) {
      errs.push(`audioErrors=${musicObs.audioErrors} (want 0)`);
    }
    const favUrl = new URL('favicon.ico', pageUrl).href;
    const favRes = await fetch(favUrl).catch(() => null);
    if (!favRes || favRes.status !== 200) {
      errs.push(`GET /favicon.ico returned ${favRes ? favRes.status : 'network error'} (want 200)`);
    }
  }
  if (errs.length > 0) {
    failed++;
    console.log(`FAIL Music-1 / Audio-Polish soundtrack: ${errs.join('; ')}`);
  } else {
    console.log(
      `pass Music-1 / Audio-Polish soundtrack (manifest=${musicObs.manifest}, bootResume=${musicObs.bootResumeAttempted}, ` +
      `bootDecoded=${musicObs.bootDecoded}, decoded=${musicObs.decoded}, cache=${musicObs.cacheSize}/${musicObs.cacheMax} hits=${musicObs.cacheHits}, immediateStarts=${musicObs.immediateStarts}, ` +
      `suppressedBeds=0, credits=${musicObs.creditsRendered ? `${musicObs.creditsBounds.w}x${musicObs.creditsBounds.h}` : 'n/a'}, ` +
      `slots=title:${musicObs.title} -> lobby:${musicObs.lobby}` +
      `${musicObs.crafting ? ` -> crafting:${musicObs.crafting}` : ''}` +
      `${musicObs.match ? ` -> match:${musicObs.match}` : ''}` +
      `${musicObs.postMatch ? ` -> post_match:${musicObs.postMatch}` : ''}, ` +
      `lastTrack=${musicObs.track})`,
    );
  }
  results.push({
    suite: 'music_soundtrack',
    pass: errs.length === 0,
    failure: errs.length ? errs.join('; ') : null,
    musicObs: { ...musicObs, suppressedViolations: [...musicObs.suppressedViolations], intensities: [...musicObs.intensities] },
  });
}
if (!mobile && files.some((f) => basename(f) === 'suite_a_title_settings.json') && files.some((f) => basename(f) === 'suite_f_real_match.json')) {
  const t0 = Date.now();
  let keysFailure = null;
  try {
    await evaluate(`localStorage.removeItem('artificers.keys.v1')`);
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'desktop' } });
    await ui('cmd', { manual_clock: false });
    await synced();

    // 1. Open Settings -> Controls and rebind Swift from Q to V via real mouse + keyboard.
    await press('Escape');
    await mouseClick(center((await node('btn.title.settings')).bounds));
    await mouseClick(center((await node('tab.settings.controls')).bounds));
    checkLayout(await ui('snapshot'));
    await mouseClick(center((await node('btn.controls.bind.match.swift.0')).bounds));
    await press('KeyV');
    const swiftNode = await node('btn.controls.bind.match.swift.0');
    if (swiftNode.value !== 'V') {
      throw new Error(`expected btn.controls.bind.match.swift.0='V', got ${JSON.stringify(swiftNode.value)}`);
    }
    const rawStored = await evaluate(`localStorage.getItem('artificers.keys.v1')`);
    const parsedStored = rawStored ? JSON.parse(rawStored) : null;
    if (!parsedStored || parsedStored.v !== 1 || JSON.stringify(parsedStored.binds?.['match.swift']) !== '["key:KeyV",null]') {
      throw new Error(`unexpected localStorage['artificers.keys.v1']: ${JSON.stringify(rawStored)}`);
    }

    // 2. Reload and confirm persistence from artificers.keys.v1.
    await ui('cmd', { reload: true });
    await synced();
    await press('Escape');
    await mouseClick(center((await node('btn.title.settings')).bounds));
    await mouseClick(center((await node('tab.settings.controls')).bounds));
    const reloadedSwift = await node('btn.controls.bind.match.swift.0');
    if (reloadedSwift.value !== 'V') {
      throw new Error(`rebound Swift did not survive reload (got ${JSON.stringify(reloadedSwift.value)})`);
    }
    await mouseClick(center((await node('btn.settings.close')).bounds));

    // 3. Rebound Swift selects first. Only the next arena gesture may fire it.
    await startQuickDuel('Quick Duel');
    const turnSnap = await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && s.nodes['hud.phase']?.value === 'action' && s.nodes['hud.banner.turn']?.value === 'Your Turn',
      'live Quick Duel Your Turn action phase',
    );
    const utilBefore = turnSnap.nodes['btn.hud.utility'];
    if (!utilBefore || !utilBefore.label.includes('[V]')) {
      throw new Error(`HUD utility did not reflect rebound [V] key (got ${JSON.stringify(utilBefore)})`);
    }
    await press('KeyV');
    const armedSwift = (await ui('snapshot')).nodes['btn.hud.utility'];
    if (!armedSwift.selected || armedSwift.value !== 'ready') {
      throw Error('Rebound Swift did not stay armed for an aimed cast');
    }
    const aimPoint = { x: Math.round(W * 0.66), y: Math.round(H * 0.34) };
    await mouseClick(aimPoint);
    await waitLive(
      (s) => s.nodes['btn.hud.utility']?.value === 'USED',
      'aiming and casting Swift after rebound KeyV',
      5000,
    );
    // Trying the spent utility again must drop a held spell and leave the turn open.
    const afterSwift = await evaluate('window.__artificers_game.state().cast_seq');
    await press('Digit1');
    await mouse('mousePressed', aimPoint);
    try {
      await waitLive(s => Number(s.nodes['hud.aim.power']?.value) > 0, 'charge before disarm', 4000);
      await press('KeyV');
    } finally {
      await mouse('mouseReleased', aimPoint);
    }
    const disarmed = await waitLive(s => s.nodes['hud.selected_spell']?.value === 'None' &&
      Number(s.nodes['hud.aim.power']?.value) === 0, 'disarm while charging', 3000);
    if (!disarmed.nodes['badge.hud.cast_warn']?.error_text?.includes('used')) {
      throw Error('Missing reason for refusing a spent Swift');
    }
    await press('Digit1');
    await mouseClick(center((await node('btn.hud.utility', { enabled: false })).bounds));
    await mouseClick(aimPoint);
    const refused = await ui('snapshot');
    if (refused.nodes['hud.selected_spell']?.value !== 'None' ||
        refused.nodes['hud.phase']?.value !== 'action' ||
        (await evaluate('window.__artificers_game.state().cast_seq')) !== afterSwift) {
      throw Error('A disabled Swift dock click leaked a previous cast');
    }

    // 4. Reset to defaults via Pause -> Settings -> Controls and verify localStorage clears overrides.
    await mouseClick(center((await node('btn.hud.pause')).bounds));
    await mouseClick(center((await node('btn.pause.settings')).bounds));
    await mouseClick(center((await node('tab.settings.controls')).bounds));
    await mouseClick(center((await node('btn.controls.reset_defaults')).bounds));
    const resetStored = await evaluate(`localStorage.getItem('artificers.keys.v1')`);
    if (resetStored !== '{"v":1,"binds":{}}') {
      throw new Error(`reset_defaults expected '{"v":1,"binds":{}}', got ${JSON.stringify(resetStored)}`);
    }
    await ui('cmd', { manual_clock: true });
  } catch (e) {
    keysFailure = e.message;
  }
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (keysFailure) {
    failed++;
    console.log(`FAIL Keys-1 Real Rebind + Persistence + Live Match Cast (${secs}s): ${keysFailure}`);
  } else {
    console.log(`pass Keys-1 Real Rebind + Persistence + Live Match Cast (Swift Q->V, aimed cast, held charge cancellation, disabled dock, reset defaults, ${secs}s)`);
  }
  results.push({ suite: 'keys1_real_rebind_match', pass: !keysFailure, failure: keysFailure });
}
if (!mobile && !relay && files.some((f) => basename(f) === 'suite_d_world_canvas.json')) {
  const t0 = Date.now();
  let mm2Failure = null;
  try {
    await ui('cmd', { reset: { relay_down: false, real: false, layout: 'desktop' } });
    await ui('cmd', { manual_clock: true });
    await synced();
    await mouseClick(center((await node('station.hub.worlds')).bounds));
    await mouseClick(center((await node('tool.canvas.spray')).bounds));
    const brushOpts = await ui('options', 'slider.canvas.brush_size');
    const b32 = brushOpts.find((o) => o.label === '32');
    if (b32?.rect) await mouseClick(center(b32.rect));
    // Paint multi-material high-entropy Spray strokes to produce a multi-kilobyte `arl1.` map code (MM-2).
    const mats = ['palette.canvas.mat.9', 'palette.canvas.mat.10', 'palette.canvas.mat.15', 'palette.canvas.mat.16'];
    for (let row = 0; row < 4; row++) {
      await mouseClick(center((await node(mats[row])).bounds));
      const y = 36 + row * 64;
      const pts = [];
      for (let x = 24; x <= 488; x += 24) pts.push(await canvasPoint('canvas.canvas.level', x, y + ((x / 24) % 2) * 14));
      await path(pts);
    }
    await mouseClick(center((await node('btn.canvas.export')).bounds));
    const shareSnap = await ui('snapshot');
    const fullCode = shareSnap.nodes['readout.share.code']?.value ?? '';
    if (!fullCode.startsWith('arl1.') || fullCode.length < 4000) {
      throw new Error(`expected >= 4000-char arl1. map code for MM-2 regression, got len=${fullCode.length}`);
    }
    for (const id of ['modal.share_code', 'readout.share.code', 'btn.share.copy', 'btn.share.close']) {
      const b = shareSnap.nodes[id]?.bounds;
      if (!b || b.y < 0 || b.y + b.h > H || b.x < 0 || b.x + b.w > W) {
        throw new Error(`MM-2 overflow on desktop ${W}x${H}: ${id} bounds=${JSON.stringify(b)}`);
      }
    }
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `mm2-long-share-modal-desktop-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    await mouseClick(center(shareSnap.nodes['btn.share.copy'].bounds));
    const copied = (await ui('view')).clipboard;
    if (copied !== fullCode) {
      throw new Error(`MM-2 Copy truncated share code (copied ${copied?.length ?? 0} vs full ${fullCode.length})`);
    }
    await mouseClick(center((await node('btn.share.close')).bounds));
    if ((await ui('snapshot')).open_modals.length !== 0) {
      throw new Error('MM-2 btn.share.close did not close modal.share_code');
    }
  } catch (e) {
    mm2Failure = e.message;
  }
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (mm2Failure) {
    failed++;
    console.log(`FAIL MM-2 Long Map Share Code Modal (${secs}s): ${mm2Failure}`);
  } else {
    console.log(`pass MM-2 Long Map Share Code Modal (in-viewport bounds, full intact copy, close click, ${secs}s)`);
  }
  results.push({ suite: 'mm2_long_share_modal', pass: !mm2Failure, failure: mm2Failure });
}
// The stub catalog has placeholder terrain. Confirm all starter tiles
// using the shipped maps and actual pointer input as well.
if (!relay && files.some(f => ['suite_d_world_canvas.json','suite_y_touch_canvas.json'].includes(basename(f)))) {
  const started = Date.now();
  let failure = null;
  try {
    await ui('cmd', {reset:{relay_down:false, real:true, layout: mobile ? 'compact_touch' : 'desktop'}});
    await ui('cmd', {manual_clock:true});
    await synced();
    const hit = async id => {
      await runStep({do:'click',id});
      const snapshot = await ui('snapshot');
      checkLayout(snapshot);
      return snapshot;
    };
    await hit('station.hub.worlds');
    let gallery = await hit('btn.canvas.library');
    const tiles = Object.keys(gallery.nodes).filter(id => id.startsWith('btn.canvas.library.item.'))
      .sort((a,b) => Number(a.split('.').at(-1))-Number(b.split('.').at(-1)));
    if (tiles.length < 15) throw Error('Missing starter arena thumbnails, saw '+tiles.length);
    const foundry=gallery.nodes[tiles[10]];
    if(foundry.value!=='The Belltower Foundry'||!foundry.label.includes('768 × 432'))
      throw Error('Missing Medium Foundry tile');
    for (const id of tiles) {
      gallery = await hit(id);
      if (!gallery.nodes[id]?.selected || !gallery.nodes['btn.canvas.library.copy']?.enabled ||
          gallery.nodes['btn.canvas.library.edit']) throw Error('Starter selection was not copy-only at '+id);
    }
    if (shotDir) {
      const {data} = await send('Page.captureScreenshot',{format:'png'});
      await mkdir(shotDir,{recursive:true});
      await writeFile(join(shotDir, 'canvas-library-'+W+'x'+H+'.png'), Buffer.from(data,'base64'));
    }
    const title = gallery.nodes[tiles.at(-1)].value;
    const copy = await hit('btn.canvas.library.copy');
    const named = mobile ? await hit('tab.canvas.world') : copy;
    if (named.nodes['input.canvas.name']?.value !== ('Copy of '+title).slice(0,32)
        || copy.nodes['btn.canvas.save']?.label !== 'Save') throw Error('Wrong source or destination on the last arena');
    // A long map title used to grow a child past the drawer even though
    // the outer input hitbox still fit. Check the value and its neighbours.
    const longest='W'.repeat(32);
    await runStep({do:'type',id:'input.canvas.name',text:longest});
    const full=await ui('snapshot');
    checkLayout(full);
    const name=full.nodes['input.canvas.name'];
    const next=full.nodes[mobile ? 'select.canvas.theme' : 'stamp.canvas.prefab.acid_vat'];
    if (name?.value!==longest || !name.bounds || !next?.bounds ||
        name.bounds.y+name.bounds.h>next.bounds.y+1) throw Error('Long map title did not fit the drawer');
    if (shotDir) {
      const {data} = await send('Page.captureScreenshot',{format:'png'});
      await writeFile(join(shotDir, 'canvas-name-'+W+'x'+H+'.png'), Buffer.from(data,'base64'));
    }
    if (mobile) await hit('tab.canvas.matter');
    const palette = Object.keys((await ui('snapshot')).nodes).filter(id => id.startsWith('palette.canvas.mat.'));
    if (palette.length !== 27) throw Error('Expected 27 materials, saw '+palette.length);
    // The stub already exercises the first 16 materials. The rest of
    // the grid only exists with the real tables.
    for (let i = 17; i <= 27; i++) {
      const id = 'palette.canvas.mat.'+i;
      const selected = await hit(id);
      if (!selected.nodes[id]?.selected) throw Error('Could not use '+id);
    }
    await hit('btn.canvas.exit');
    const home = await hit('btn.discard.confirm');
    if (home.active_screen !== 'screen.title') throw Error('Could not discard the copy');
    // Full-height and full-width canvases must preserve the input
    // aspect ratio. Exercise the real gallery, including a fresh start.
    await hit('station.hub.worlds');
    await hit('btn.canvas.library');
    await hit('btn.canvas.library.new');
    const floor = await hit('toggle.canvas.ground');
    if (!floor.nodes['toggle.canvas.ground']?.selected) throw Error('Floor toggle did not select');
    for (const [w,h] of [[256,512],[1024,256]]) {
      if (w === 1024) {
        await hit('btn.canvas.library');
        await hit('btn.canvas.library.new');
        await hit('toggle.canvas.ground');
      }
      for(const [axis,value] of [['width',w],['height',h]]) {
        await runStep({do:'type',id:'input.canvas.'+axis,text:String(value)});
        checkLayout(await ui('snapshot'));
      }
      const made=await hit('btn.canvas.size.accept');
      const grid=made.nodes['canvas.canvas.level'];
      const box=grid?.bounds;
      if (!grid?.label.includes(w+'×'+h) || !box || Math.abs(box.w/box.h/(w/h)-1)>0.035) {
        throw Error('Wrong shape for '+w+'×'+h+' in World Canvas, got '+JSON.stringify(box));
      }
      if (made.nodes['badge.canvas.validator']?.value!=='pass' || made.nodes['btn.canvas.save']?.label!=='Save') {
        throw Error('New map is not a fresh, playable draft');
      }
      if(shotDir){
        const {data}=await send('Page.captureScreenshot',{format:'png'});
        await writeFile(join(shotDir,'canvas-'+w+'x'+h+'-'+W+'x'+H+'.png'),Buffer.from(data,'base64'));
      }
      if (w === 256) {
        const zoom = id => hit('btn.canvas.zoom.'+id);
        const caption = async () => (await node('canvas.canvas.level')).value;
        const point = (x,y) => ({x:Math.floor(box.x+x*box.w),y:Math.floor(box.y+y*box.h)});
        const sample = async p => {
          const clip = {x:p.x-5,y:p.y-5,width:10,height:10,scale:1};
          return (await send('Page.captureScreenshot',{format:'png',clip})).data;
        };
        const exportMap = async () => {
          const code=(await hit('btn.canvas.export')).nodes['readout.share.code'].value;
          await hit('btn.share.close');
          return code;
        };
        const original=await exportMap();
        if (!mobile) {
          const p=point(0.25,0.25);
          await send('Input.dispatchMouseEvent',{type:'mouseMoved',...p});
          await send('Input.dispatchMouseEvent',{type:'mouseWheel',...p,deltaX:0,deltaY:-120});
          await sleep(180);
          await synced();
          if (!(await caption()).includes('2×')) throw Error('Wheel missed the map');
          await hit('tool.canvas.pan');
          const m=(await caption()).match(/Pan · 2× · (\d+), (\d+)/);
          if (!m || Math.abs(+m[1]-32)>2 || Math.abs(+m[2]-64)>2) throw Error('Wheel zoom lost the pointer');
          await zoom('fit');
        }
        await zoom('in');
        await zoom('in');
        await hit('tool.canvas.pan');
        const previous=await caption();
        await path([point(.25,.25),point(.41,.37),point(.66,.58)]);
        if (!(await caption()).includes('Pan · 4×') || previous===await caption()) throw Error('Pan did not move the map');
        if (await exportMap()!==original) throw Error('Pan changed the saved terrain');
        await hit('tool.canvas.pencil');
        const aim=point(.40,.36);
        const clean=await sample(aim);
        await click(aim);
        await synced();
        const marked=await sample(aim);
        if (marked===clean || await exportMap()===original) throw Error('Zoomed brush missed the pointer');
        await hit('btn.canvas.undo');
        if (await exportMap()!==original || await sample(aim)!==clean) throw Error('Zoomed stroke survived Undo');
        await zoom('fit');
        if ((await node('btn.canvas.zoom.out',{enabled:false})).enabled) throw Error('Fit did not restore the entire map');
      }
    }
    const prior=await hit('btn.canvas.undo');
    if(prior.nodes['canvas.canvas.level']?.label!=='Level 256×512') throw Error('Undo lost map dimensions');
    await hit('btn.canvas.exit');
    if((await hit('btn.discard.confirm')).active_screen!=='screen.title') throw Error('Map size leaked a modal');
    const missed=(await ui('coverage')).unactivated.filter(id=>tiles.includes(id));
    if (missed.length) throw Error('Unactivated map tiles '+missed.join(', '));
    console.log('pass World Canvas library (starter thumbnails, final 11 materials, copies, tall and wide maps, anchored zoom and Undo, '+((Date.now()-started)/1000).toFixed(1)+'s)');
  } catch (e) {
    failed++;
    failure=e.message;
    console.log('FAIL World Canvas library: '+failure);
  }
  results.push({suite:'world_canvas_library', pass: !failure, failure});
}

// UI-2 in the shipped catalog. A card entering the viewport is not an
// activation. Double-tap to place, check the selected slot, then double-tap to refund.
// This also catches mismatches between the rendered grid and scroll hitboxes.
function recipeSlots(snap) {
  return Object.entries(snap.nodes)
    .filter(([key, n]) => key.startsWith('slot.craft.rune.') && n.enabled && n.label !== '(empty)');
}
function recipeState(snap) {
  return JSON.stringify([
    recipeSlots(snap).map(([key, n]) => [key, n.label, n.value]),
    snap.nodes['meter.craft.spell_budget'].value,
    snap.nodes['readout.craft.spell_stats'].value,
  ]);
}

async function openWorkshop() {
  await ui('cmd', { reset: { relay_down: false, real: true, layout: mobile ? 'compact_touch' : 'desktop' } });
  await ui('cmd', { manual_clock: true });
  await synced();
  await click(center((await node('station.hub.crafting')).bounds));
  // Advance the frozen clock through the ordinary two-second session
  // notice before capturing the workshop and its bottom-line stat preview.
  await runStep({do:'tick', ms:2100});
  await runStep({do:'click',id:'btn.craft.add_book'});
  if (recipeSlots(await ui('snapshot')).length) await runStep({do:'click', id:'btn.craft.clear_spell'});
}

async function workshopShot(name) {
  if (!shotDir) return;
  console.log('  workshop checkpoint ' + name);
  const {data} = await send('Page.captureScreenshot', {format:'png'});
  await mkdir(shotDir, {recursive:true});
  await writeFile(join(shotDir, `spellcraft-${name}-${W}x${H}.png`), Buffer.from(data,'base64'));
}

async function editRune(id) {
  const before = recipeState(await ui('snapshot'));
  const point = center((await node(id)).bounds);
  await click(point);
  if (recipeState(await ui('snapshot')) !== before)
    throw Error('Single pointer action edited ' + id);
  await click(center((await node(id)).bounds));
}

// Use the actual keyboard proxy and both toolbar fields. A generated
// title is a placeholder, never part of the player's text.
async function walkSpellNames() {
  await openWorkshop();
  const input = 'input.craft.spell_name', first = 'tab.craft.spell.0';
  const click = id => runStep({do:'click',id});
  const type = text => runStep({do:'type',id:input,text});
  const add = name => editRune('card.craft.rune.'+name);
  const title = async (expected, raw='') => {
    const snap = await ui('snapshot');
    checkLayout(snap);
    const field = snap.nodes[input], tip = snap.nodes[first]?.tooltip;
    if (!field?.bounds || !field.enabled || field.value !== raw || field.tooltip?.title !== expected ||
        tip?.title !== expected) throw Error('Expected spell name '+expected+' on tab and input, got '+JSON.stringify([tip?.title,field]));
  };
  const bookName = (await node('input.craft.book_name')).value;
  await click('filter.craft.category.modifier');
  await add('bounce');
  const invalid = await node(first);
  if (!invalid.error_text || !invalid.tooltip?.chips.includes('Invalid')) throw Error('Missing invalid shortcut status');
  await click('filter.craft.category.delivery');
  await add('line');
  await title('Line');
  await click('tab.craft.spell.1');
  const idle = await node(first);
  if (idle.error_text || !idle.tooltip?.chips.includes('Idle') || !idle.tooltip?.summary.includes('Ball'))
    throw Error('The unselected shortcut lost its idle reason');
  await workshopShot('names-status');
  await click(first);
  await editRune('slot.craft.rune.0');
  if ((await node(first)).tooltip.chips.includes('Idle')) throw Error('Stale idle dot after repair');
  await click('filter.craft.category.modifier');
  await add('dig');
  await add('split');
  await runStep({do:'select',id:'select.craft.mat_param',option:'split'});
  await title('Split Line · Dig');
  await type('Sea Glass');
  await title('Sea Glass','Sea Glass');
  await click('tab.craft.spell.1');
  if ((await node(input)).value) throw Error('Spell override followed the selection');
  await click(first);
  await title('Sea Glass','Sea Glass');
  await workshopShot('names-custom');
  const exportButton='btn.craft.export';
  await click(exportButton);
  const code=(await node('readout.share.code')).value;
  if(!code?.startsWith('arb4.04')) throw Error('The exported book omitted its titles');
  await click('btn.share.close');
  await click('btn.craft.import');
  await runStep({do:'type',id:'input.import.code',text:code});
  await click('btn.import.confirm');
  await title('Sea Glass','Sea Glass');
  if((await node('input.craft.book_name')).value!==bookName+' (2)') throw Error('Import replaced a book label instead of numbering the copy');
  await click('tab.craft.book.5');
  await title('Sea Glass','Sea Glass');
  await type('');
  await title('Split Line · Dig');
  if ((await node('input.craft.book_name')).value !== bookName) throw Error('Renaming a spell renamed its book');
}

async function walkEmitters(part) {
  await openWorkshop();
  const hit = id => runStep({do:'click',id});
  const add = name => editRune('card.craft.rune.' + name);
  const tab = name => hit('filter.craft.category.' + name);
  const picker = 'select.craft.mat_param';
  const pick = option => runStep({do:'select',id:picker,option});
  const summary = n => n['readout.craft.spell_stats'].label;
  const slots = n => recipeSlots({nodes:n});
  const price = n => parseInt(n['meter.craft.spell_budget'].value,10);
  const left = n => parseInt(n['meter.craft.book_budget'].value,10);
  const up = 'btn.craft.tune_up', down = 'btn.craft.tune_down';
  const check = async () => {
    const snap = await ui('snapshot');
    checkLayout(snap);
    return snap.nodes;
  };
  const expectPicker = async (title, keys) => {
    if ((await ui('view')).open_select !== picker || (await node(picker)).label !== title)
      throw Error(title + ' did not open when the rune was added');
    const options = await ui('options', picker);
    if (options.map(o => o.label).join() !== keys.join() || options.some(({enabled, rect:r}) =>
        !enabled || !r || r.x < reportedSafeArea.left-1 || r.y < reportedSafeArea.top-1 ||
        r.x+r.w > W-reportedSafeArea.right+1 || r.y+r.h > H-reportedSafeArea.bottom+1 || (mobile && r.h < 43)))
      throw Error(title + ' picker has missing or clipped choices ' + JSON.stringify(options));
  };
  const library = {
    delivery: ['ball','line','gas','brush','liquid'],
    modifier: ['element','dig','create_terrain','bounce','explosive','trail','split','straight',
      'black_hole','shatter','transmute','sticky','volcano','homing_drift','boomerang','phase_step','carry','warp'],
    trigger: ['on_impact','on_bounce','short_fuse','pulse','airburst','when_near','on_expire'],
    enhancement: ['range_up','size_up','duration_up','cooldown_up','power_up','force_up'],
  };
  const expectCards = async (names, scrollable = false) => {
    const nodes = await check();
    const cards = Object.keys(nodes).filter(k => k.startsWith('card.craft.rune.')).sort();
    if (cards.join() !== names.map(n => 'card.craft.rune.' + n).sort().join() ||
        (!scrollable && cards.some(id => !nodes[id].bounds))) throw Error('Wrong rune palette or clipped card ' + cards.join());
    return nodes;
  };

  if (!part || part === 'gestures') {
    const card = 'card.craft.rune.ball', rail = 'slot.craft.rune.0';
    const empty = recipeState(await ui('snapshot'));
    await hit(card);
    if (!(await ui('view')).tooltip?.startsWith(card+':')) throw Error('First action should inspect the rune');
    await workshopShot('inspect-rune');
    await runStep({do:'tick',ms:451});
    await hit(card);
    if (recipeState(await ui('snapshot')) !== empty) throw Error('Slow taps placed a Ball');
    await runStep({do:'tick',ms:450});
    await hit(card);
    if ((await node(rail)).label !== 'Ball' || !(await node(rail)).selected)
      throw Error('A pair at the 450 ms deadline should add exactly one Ball');
    await hit(rail);
    await runStep({do:'tick',ms:451});
    if ((await node(rail)).label !== 'Ball') throw Error('An already selected tile vanished in one tap');
    await editRune(rail);
    if (recipeState(await ui('snapshot')) !== empty) throw Error('Rail refund did not restore the empty recipe');
    await runStep({do:'drag',from:card,to:rail});
    if ((await node(rail)).label !== 'Ball') throw Error('One drag did not add a Ball');
    await editRune(rail);
    if (recipeState(await ui('snapshot')) !== empty) throw Error('Drag primed another removal');
    if (!mobile) {
      const focus = async id => {
        const visited = new Set();
        while ((await ui('view')).focus !== id) {
          await press('Tab');
          const focused = (await ui('view')).focus;
          if (!focused || visited.has(focused)) throw Error('Keyboard cannot reach ' + id);
          visited.add(focused);
        }
      };
      await focus(card);
      await press('Enter');
      if ((await node(rail)).label !== 'Ball') throw Error('Enter failed to add a focused card');
      await focus(rail);
      await press('Space');
      if (!(await node(rail)).selected || (await node(rail)).label !== 'Ball')
        throw Error('Space should select, never delete a rune');
      await press('Delete');
      if (recipeState(await ui('snapshot')) !== empty) throw Error('Delete did not refund the focused tile');
    }
  }

  if (!part || part === 'rail') {
    const palette = await expectCards(Object.values(library).flat(), true);
    for (const [key,name] of Object.entries({
      split:'Split', short_fuse:'Fuse', homing_drift:'Seek', phase_step:'Blink', airburst:'At Peak',
      cooldown_up:'Cooldown −1', sticky:'Sticky', when_near:'When Near', on_expire:'On Expire',
    })) {
      if (palette['card.craft.rune.'+key].label !== name) throw Error(key + ' should read ' + name);
    }
    await tab('delivery');
    await expectCards(library.delivery);
    await add('line');
    await tab('modifier');
    const mods = await expectCards(library.modifier, true);
    if (!mods['card.craft.rune.split'].bounds || mods['filter.craft.category.fork'])
      throw Error('Split must share the modifier palette');
    if (!mods['card.craft.rune.sticky'].tooltip?.summary.includes('Needs a Ball'))
      throw Error('Line did not explain why Sticky is idle');
    await add('dig');
    await add('create_terrain');
    await runStep({do:'select',id:'select.craft.mat_param',option:'Dirt'});
    if (mobile) {
      const scene = await check();
      const material = scene[picker]?.bounds;
      const shape = scene['btn.craft.shape']?.bounds;
      const save = scene['btn.craft.save_back']?.bounds;
      const paint = scene['btn.craft.paint_item']?.bounds;
      if (!material || !shape || !paint || !save || Math.abs(material.y-shape.y)>1 ||
          save.x+save.w > W-reportedSafeArea.right+1 || paint.y+paint.h > H-reportedSafeArea.bottom+1)
        throw Error('Terrain controls or Save outside the usable phone screen ' +
          JSON.stringify({material,shape,save,paint}));
      await workshopShot('material-shape');
    }
    await hit('btn.craft.shape');
    const editor = await check();
    if (!editor['canvas.stamp.grid']?.bounds) throw Error('Terrain editor did not open');
    await hit('btn.stamp.preset.3');
    await hit('btn.stamp.clear');
    await runStep({do:'canvas',id:'canvas.stamp.grid',op:'drag_path',path:[[0,0],[3,3],[7,7]]});
    if ((await node('canvas.stamp.grid')).value !== '8040201008040201') throw Error('Custom shape stroke missed its tiles');
    await workshopShot('shape');
    await hit('btn.stamp.apply');
    await runStep({do:'drag',from:'slot.craft.rune.2',to:'slot.craft.rune.1'});
    const moved = await check();
    if (moved['slot.craft.rune.1']?.value !== 'Dirt' || !moved['btn.craft.shape']?.label.includes('Custom'))
      throw Error('Moving a custom stamp lost its material or silhouette');
    await tab('enhancement');
    await expectCards(library.enhancement);
    await add('size_up');
    const size = await check();
    if (size['btn.craft.tune_up']?.value !== '38 to 44 px' ||
        size['btn.craft.tune_down']?.value !== '38 to 32 px') throw Error('Size previews disagree with stamp footprint');
    await workshopShot('tuning');
    await hit('btn.craft.tune_up');
    const larger = await check();
    if (price(larger) !== price(size)+2 || left(larger) !== Math.max(0,left(size)-2)
        || !Object.values(larger).some(n => n.role === 'Slot' && n.selected && n.label === 'Size' && n.value === '+40%')) throw Error('Enhancement failed to update size or point totals');
    await hit('btn.craft.tune_down');
    if (price(await check()) !== price(size)) throw Error('Refund did not restore spell price');
    await add('range_up');
    await add('range_up');
    await add('range_up');
    const tuned = await check();
    if (!Object.values(tuned).some(n => n.role === 'Slot' && n.selected && n.label === 'Range' && n.value === '+60%'))
      throw Error('Stacked range did not show its total');
    await add('cooldown_up');
    // `suite_long_rail.json` pages a longer one.
    const paged = !!(await ui('snapshot')).nodes['btn.craft.rail_prev'];
    if (paged) await hit('btn.craft.rail_prev');
    if ((await node('slot.craft.rune.0')).label !== 'Line') throw Error('Long rail lost its first emitter');
    if (paged) await hit('btn.craft.rail_next');
    if (!recipeSlots(await ui('snapshot')).some(([,n]) => n.label === 'Cooldown −1')) throw Error('Long rail lost its final enhancement');
    await workshopShot('rail');
  }

  if (!part || part === 'cascade') {
    if (!part) await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('modifier');
    await add('bounce');
    await add('bounce');
    await tab('trigger');
    await expectCards(library.trigger);
    await add('on_bounce');
    await tab('modifier');
    await add('split');
    await expectPicker('Split',['split','split_ring']);
    await pick('split');
    const pair = await check();
    const row = [down,up,picker,...(mobile ? [] : ['btn.craft.clear_spell','btn.craft.paint_item'])].map(id => pair[id]?.bounds);
    if (row.some(r => !r) || row.some(r => Math.abs(r.y+r.h/2-row[0].y-row[0].h/2) > 2))
      throw Error('Split controls left the adjustment row ' + JSON.stringify(row));
    if (!summary(pair).includes('split into 2 rays (Fan)') || pair[up]?.value !== '2 to 3 rays')
      throw Error('On Bounce did not inherit a two-ray Fan');
    await hit(up);
    await add('split');
    await pick('split_ring');
    const chain = await check();
    if (!summary(chain).includes('split into 3 rays (Ring)') || chain['slot.craft.rune.4']?.value !== 'Ring · 3 rays' ||
        price(chain) !== price(pair)+1) throw Error('On Bounce lost its Split level, price or shape');
    await runStep({do:'canvas',id:'canvas.craft.testbox',x:110,y:75});
    await workshopShot('cascade');
  }

  if (!part || part === 'elements') {
    // One Element slot, including on a phone. The chooser must open on the
    // first tap and every option must remain inside the usable viewport.
    if (!part) await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('gas');
    const base = await check();
    if (!summary(base).includes('Neutral white plume')) throw Error('Plain gas must be neutral');
    await tab('modifier');
    const gasChoices = {
      Acid:'Corrosive conducting fog', Water:'Hot steam', Oil:'Combustible vapor',
      Ice:'Freezing mist', Electricity:'Charged fog', ArcaneFlux:'Lifting cloud', Fire:'Burning vapor',
      Snow:'Freezing mist', Lava:'Burning vapor', Gunpowder:'Combustible vapor', Brimstone:'Combustible vapor',
      Slime:'Choking conducting fog', HexOoze:'Choking conducting fog'
    };
    for (const [material,effect] of Object.entries(gasChoices)) {
      await add('element');
      if ((await ui('view')).open_select !== picker) throw Error('Element did not open its picker');
      const options = await ui('options', picker);
      if (options.length !== 13 || options.some(({rect:r}) => !r || r.x<reportedSafeArea.left-1 || r.y<reportedSafeArea.top-1 ||
          r.x+r.w>W-reportedSafeArea.right+1 || r.y+r.h>H-reportedSafeArea.bottom+1 || (mobile && r.h<43)))
        throw Error('Clipped Element options '+JSON.stringify(options));
      if (material==='Acid') await workshopShot('gas-elements');
      await pick(material);
      const chosen = await check();
      if (!summary(chosen).includes(effect) || price(chosen)!==price(base)+2 ||
          chosen['slot.craft.rune.1']?.value !== material) throw Error('Gas flavor or price mismatch for '+material+' · '+summary(chosen));
    }
    await editRune('slot.craft.rune.1');
    if (price(await check())!==price(base)) throw Error('Element refund');
    await add('bounce');
    const idle = await check();
    if (price(idle)!==price(base) || idle['slot.craft.rune.1']?.value!=='Idle' ||
        !summary(idle).includes('0 pts')) throw Error('Gas cannot bounce. Idle components must be free.');
    await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('modifier');
    await add('explosive');
    await tab('enhancement');
    await add('power_up');
    const power = await check();
    if (!summary(power).includes('Power +20%') || !summary(power).includes('center blast') ||
        !power['btn.craft.tune_up']?.value.includes('/')) throw Error('Power lost direct or blast damage');
    await workshopShot('power');
    await add('range_up');
    await hit('btn.craft.tune_up');
    await hit('btn.craft.tune_up');
    const fast = await check();
    if (!fast[up]?.enabled || fast[up]?.value !== '13.6 to 15.3 px/tick' ||
        fast[down]?.value !== '13.6 to 11.9 px/tick' ||
        price(fast) !== price(power)+3) throw Error('Ball stopped growing at the old speed limit');
    await hit(down);
    const resumed = await check();
    if (!resumed[up]?.enabled || price(resumed) !== price(fast)-1)
      throw Error('Refund failed to reverse one step of Range');
    for (let i=2; i<16; i++) await hit(up);
    const tracer = await check();
    if (price(tracer) !== price(power)+16 || tracer[up]?.value !== '35.7 to 37.4 px/tick')
      throw Error('Fast Ball lost the exact speed or price of an enhancement');
    await workshopShot('fast-ball');
  }

  if (!part || part === 'split') {
    // The incoming ray surcharge starts once another emitter is attached.
    // Changing a shape should preserve all levels and never add a rail slot.
    if (!part) await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('modifier');
    await add('split');
    await pick('split');
    await tab('trigger');
    await add('on_impact');
    await tab('delivery');
    await add('gas');
    await hit('slot.craft.rune.1');
    const two = await check();
    for (let rays=2; rays<5; rays++) {
      const level = await check();
      if (level[up]?.value !== rays+' to '+(rays+1)+' rays' || !level[up]?.label.includes('2 pts') ||
          price(level) !== price(two)+2*(rays-2)) throw Error('Split step did not include the extra incoming ray');
      await hit(up);
    }
    await pick('split_ring');
    const five = await check();
    if (!five[up]?.enabled || five[up]?.value !== '5 to 6 rays' || price(five) !== price(two)+6 ||
        left(five) !== left(two)-6 || slots(five).length !== 4 || five['slot.craft.rune.1']?.value !== 'Ring · 5 rays')
      throw Error('Ring did not preserve Split levels and price, or stopped at five rays');
    await workshopShot('split-ring');
    await hit(down);
    const four = await check();
    if (price(four) !== price(five)-2 || left(four) !== left(five)+2 || !four[up]?.enabled ||
        four['slot.craft.rune.1']?.value !== 'Ring · 4 rays') throw Error('Split refund lost a level, point or shape');
    await editRune('slot.craft.rune.1');
    const single = await check();
    if (price(single) !== price(two)-2 || slots(single).length !== 3 || summary(single).includes('Ring'))
      throw Error('Removing the Split stack did not restore the original cast');
  }

  if (!part || part === 'timing') {
    // Sticky makes digging and bouncing idle on first contact.
    if (!part) await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('modifier');
    await add('dig');
    await add('bounce');
    await add('sticky');
    const stuck = await check();
    if (price(stuck) !== 4 || [1,2].some(i => stuck['slot.craft.rune.'+i]?.value !== 'Idle' ||
        !stuck['slot.craft.rune.'+i].tooltip?.summary.includes('Sticky'))) throw Error('Sticky did not override Dig and Bounce for free');

    // Duration tapped while Fuse is waiting belongs to the carrier. Short and
    // Long count seconds from cast, including the purchased five-second steps.
    await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('modifier');
    await add('sticky');
    await tab('trigger');
    await add('short_fuse');
    await expectPicker('Fuse',['short_fuse','timed_fuse']);
    await pick('short_fuse');
    await tab('enhancement');
    await add('duration_up');
    await tab('delivery');
    await add('gas');
    const fuse = await check();
    if (fuse['slot.craft.rune.3']?.label !== 'Short' || fuse['slot.craft.rune.3'].value !== '5.5s' ||
        !summary(fuse).includes('After 5.5s')) throw Error('Short Fuse did not include Duration from cast');
    await hit('slot.craft.rune.2');
    const timing = await check();
    if (timing[up]?.value !== '5.5s to 10.5s' || timing[down]?.value !== '5.5s to 0.5s')
      throw Error('Duration did not preview both Fuse times in seconds');
    await workshopShot('sticky-fuse');
    await hit(up);
    await hit('slot.craft.rune.3');
    await pick('timed_fuse');
    const longer = await check();
    if (longer['slot.craft.rune.3']?.label !== 'Long' || longer['slot.craft.rune.3'].value !== '11.5s' ||
        !summary(longer).includes('After 11.5s') || price(longer) !== price(fuse)+2)
      throw Error('Long Fuse lost a Duration level or changed the price');

    await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('brush');
    await tab('enhancement');
    await add('range_up');
    await tab('trigger');
    await add('when_near');
    await tab('delivery');
    await add('ball');
    const wire = await check();
    if (wire['slot.craft.rune.2']?.value !== '26 px' || !summary(wire).includes('within 26 px') ||
        !wire['slot.craft.rune.2'].tooltip?.chips.includes('Sensor · 2 turns')) throw Error('When Near lost its Brush radius or lifetime');
    await hit('slot.craft.rune.1');
    if ((await node(down)).value !== '26 to 22 px radius') throw Error('Range did not preview the tripwire radius');
    await workshopShot('tripwire');

    // A plain Line has nothing to expire. Inserting a field before the
    // trigger should reconnect the same payload without adding another one.
    await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('line');
    const line = await check();
    await tab('trigger');
    await add('on_expire');
    await tab('delivery');
    await add('gas');
    const dormant = await check();
    if (price(dormant) !== price(line) || [1,2].some(i => dormant['slot.craft.rune.'+i]?.value !== 'Idle'))
      throw Error('A Line with no field charged for an unsupported On Expire branch');
    await tab('modifier');
    await runStep({do:'drag',from:'card.craft.rune.black_hole',to:'slot.craft.rune.1'});
    const expiry = await check();
    if (slots(expiry).length !== 4 || slots(expiry).some(([,n]) => n.value === 'Idle') ||
        !summary(expiry).includes('When the field ends') || price(expiry) <= price(line))
      throw Error('Adding a Gravity Well did not reconnect the On Expire branch');
    await workshopShot('on-expire');
  }

  if (!part || part === 'cooldown') {
    if (!part) await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('trigger');
    await add('on_impact');
    await tab('delivery');
    await add('liquid');
    await pick('Acid');
    const wait = async (points, label) => {
      const n = await check();
      const stats = n['readout.craft.spell_stats'];
      if (!stats?.bounds || price(n) !== points || stats.value !== label)
        throw Error('Wrong price or wait: ' + JSON.stringify({pts:price(n), wait:stats?.value, label}));
      return n;
    };
    const base = await wait(12, 'Every 5th turn · 20s live');
    await tab('enhancement');
    await add('cooldown_up');
    const one = await wait(16, 'Every 4th turn · 15s live');
    if (one[up].value !== '15s to 10s' || one[down].value !== '15s to 20s' || left(one) !== left(base)-4)
      throw Error('Cooldown stepper does not preview the whole spell');
    await workshopShot('cooldown');
    for(let level=2;level<=4;level++) await hit(up);
    const floor = await wait(28, 'Every turn · 1.2s live');
    if (floor[up].enabled || floor['card.craft.rune.cooldown_up'].value !== '0')
      throw Error('Cooldown still charges at 1.2s');
    await add('cooldown_up');
    const idle = await wait(28, 'Every turn · 1.2s live');
    if (left(floor)!==left(idle) || !slots(idle).some(([,n]) => n.value === 'Idle' &&
        n.tooltip?.chips?.includes('0 pts') && n.tooltip.summary.includes('1.2s')))
      throw Error('Excess Cooldown level must be visibly Idle and free');
    const range = idle['card.craft.rune.range_up'];
    if (range?.value !== '5' || !range.tooltip?.summary.includes('Reactivating Cooldown costs 4 pts'))
      throw Error('Range must explain why reactivating Cooldown costs another four points');
    await workshopShot('cooldown-floor');
    const id='card.craft.rune.range_up';
    if (mobile) await runStep({do:'hold',id,down:true});
    else await runStep({do:'hover',id});
    try {
      // The manual clock counts actual rendered frames during a long press.
      const start=(await ui('view')).frame;
      let view=await synced();
      while (!view.tooltip?.startsWith(id+':') && view.frame-start<48)
        view=await synced();
      if (!view.tooltip?.startsWith(id+':')) throw Error('Range payment explanation never opened');
      await workshopShot('cooldown-reactivation');
    } finally {
      if (mobile) await runStep({do:'hold',id,down:false});
    }
    await wait(28, 'Every turn · 1.2s live');
    await hit(down);
    await hit('slot.craft.rune.3');
    await hit(down);
    await wait(24, 'Every 2nd turn · 5s live');
  }

  if (!part || part === 'movement') {
    const reachCard = async name => {
      const id='card.craft.rune.'+name;
      for (let page=0;page<10;page++) {
        const n = await check();
        if (n[id]?.bounds) return add(name);
        const positions=Object.entries(n).filter(([k,c])=>k.startsWith('card.craft.rune.') && c.bounds)
          .map(([,c])=>center(c.bounds)).sort((a,b)=>a.y-b.y);
        const from=positions.at(-1);
        if(!from) throw Error('Empty movement palette');
        if(mobile) {
          const dy=Math.min(100,from.y-positions[0].y);
          await touchPath(Array.from({length:6},(_,i)=>({x:from.x,y:from.y-dy*i/5})));
        } else {
          await send('Input.dispatchMouseEvent', {type:'mouseMoved', ...from});
          await synced();
          await send('Input.dispatchMouseEvent', {type:'mouseWheel', ...from, deltaX:0, deltaY:120});
          await synced();
        }
      }
      throw Error('Unreachable movement card '+id);
    };
    if (!part) await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('modifier');
    await reachCard('carry');
    let ride=await check();
    if(price(ride)!==6 || ride['slot.craft.rune.1'].label!=='Carry · Ride') throw Error('Ride did not bind to Ball');
    await tab('trigger');
    await add('on_impact');
    await tab('delivery');
    await add('gas');
    await runStep({do:'drag',from:'slot.craft.rune.1',to:'slot.craft.rune.3'});
    const lift=await check();
    if(lift['slot.craft.rune.3'].label!=='Carry · Lift') throw Error('Dragging Carry failed to change its motion');
    await tab('modifier');
    await reachCard('warp');
    await runStep({do:'drag',from:'slot.craft.rune.4',to:'slot.craft.rune.1'});
    const remote=await check();
    if (remote['slot.craft.rune.0']?.label !== 'Ball' || !remote['slot.craft.rune.5']?.bounds ||
        remote['btn.craft.rail_prev'] || remote['btn.craft.rail_next'])
      throw Error('Paging hid the opening Ball on a five-rune spell');
    if(remote['slot.craft.rune.1'].label!=='Warp'||remote['slot.craft.rune.4'].label!=='Carry · Lift'
        || price(remote)!==19 || slots(remote).some(([,r]) => r.value==='Idle'))
      throw Error('Warp did not route to the first stage '+summary(remote));
    await workshopShot('warp-and-lift');
  }

  if (!part || part === 'lessons') {
    if (!part) await hit('btn.craft.clear_spell');
    await tab('delivery');
    await add('ball');
    await tab('modifier');
    await add('split');
    await pick('split');
    await add('straight');
    await pick('weightless');
    await tab('trigger');
    await add('short_fuse');
    await pick('timed_fuse');
    await tab('delivery');
    await add('gas');
    await tab('modifier');
    await add('black_hole');
    await pick('repulsion');
    const staged = await check();
    if (!summary(staged).includes('Push')) throw Error('Gravity Well did not switch to Push');
    if (!staged['slot.craft.rune.2']?.tooltip?.chips.includes('Stage 1') ||
        !staged['slot.craft.rune.4']?.tooltip?.chips.includes('Stage 2')) throw Error('Trigger rail lost a stage');
    await workshopShot('trigger-stages');

    // Lesson navigation must leave the draft untouched. Both recipes
    // should stay directly playable with mouse and touch at every step.
    const beforeLessons = recipeState(await ui('snapshot'));
    await hit('btn.craft.combos');
    const libraryId='select.combo.lesson';
    await hit(libraryId);
    const choices=await ui('options',libraryId);
    if(choices.length!==27 || choices.some(({enabled,rect:r})=> !enabled || !r ||
        r.x < reportedSafeArea.left-1 || r.y < reportedSafeArea.top-1 ||
        r.x+r.w > W-reportedSafeArea.right+1 || r.y+r.h > H-reportedSafeArea.bottom+1 ||
        (mobile && r.h<43))) throw Error('The lesson index has unreachable choices '+JSON.stringify(choices));
    await workshopShot('lesson-index');
    await runStep({do:'select',id:libraryId,option:'Power or Force'});
    if((await node('readout.combo.rule')).label!=='Power or Force') throw Error('Could not jump to the last lesson');
    await hit('btn.combo.next');
    const seen = new Set();
    for (let i=0; i<choices.length; i++) {
      const lesson = await check();
      const title = lesson['readout.combo.rule']?.label;
      if (!title || seen.has(title)) throw Error('Missing or repeated lesson '+title);
      seen.add(title);
      await hit('btn.combo.b');
      if (!(await node('btn.combo.b')).selected) throw Error('Cannot try B in '+title);
      if (i===0) await workshopShot('lesson');
      if (title==='Ball speed') await workshopShot('range-tracer');
      await hit('btn.combo.a');
      if (!(await node('btn.combo.a')).selected) throw Error('Cannot replay A in '+title);
      await hit('btn.combo.next');
    }
    for (const title of ['Through the wall','Shape the ruins','Set a trap','Move Split','Split on bounce',
        'Fan or ring','Sticky charge','Longer fuse','On expiry','Ride or grapple','Catch the lift','Rocket jump','Dash or recoil','Ball speed','Range or Size','Power or Force']) {
      if (!seen.has(title)) throw Error('Missing lesson '+title);
    }
    if ((await node('readout.combo.rule')).label !== 'Through the wall') throw Error('Lesson navigation failed to wrap');
    await hit('btn.combo.back');
    if (recipeState(await ui('snapshot')) !== beforeLessons) throw Error('Lessons changed the unsaved spell');
  }
}

async function walkRuneLibrary() {
  await openWorkshop();
  await editRune('card.craft.rune.ball');
  const before = await ui('snapshot');
  const ids = Object.keys(before.nodes).filter(id => id.startsWith('card.craft.rune.'));
  const pending = new Set(ids);
  const original = recipeState(before);
  const size = recipeSlots(before).length;
  const top = before.nodes['card.craft.rune.ball']?.bounds;
  if (!top || !size) throw new Error('expected a one-rune recipe and Ball at top of All');
  if (mobile) {
    // Keep the rendered minimum in sync with the Bevy text measurement test.
    const paneHeight = H - reportedSafeArea.top - reportedSafeArea.bottom;
    const expectedHeight = paneHeight < 376 ? 46 : 52;
    if (top.w < 106 || top.h !== expectedHeight) throw new Error('Unexpected rune dimensions '+JSON.stringify(top));
    const cards = ids.map(id=>before.nodes[id].bounds).filter(Boolean);
    if (cards.some(card=>card.w < 106 || card.h !== expectedHeight)) throw new Error('Cropped library card');
    if (paneHeight < 376 && new Set(cards.map(card=>card.y)).size < 4) {
      throw new Error('Four complete rows must fit above the short phone description');
    }
    const entry = (await node('btn.craft.paint_item')).bounds;
    if (entry.w < 120 || entry.h < 44) throw new Error('Anvil entry clipped '+JSON.stringify(entry));
    await click(center(entry));
    const paint = await ui('snapshot');
    checkLayout(paint);
    const grid = paint.nodes['canvas.anvil.grid']?.bounds;
    if (!grid || grid.w !== grid.h || grid.w % 16 || grid.w < 224) {
      throw new Error('Anvil grid is clipped or uneven '+JSON.stringify(grid));
    }
    await click(center((await node('btn.anvil.cancel')).bounds));
    if (recipeState(await ui('snapshot')) !== original) throw new Error('opening the Anvil edited the recipe');
  }
  if (before.nodes['card.craft.rune.force_up']?.bounds) {
    throw new Error('expected force_up clipped before scrolling All');
  }
  const visible = (snap, id) => {
    const b = snap.nodes[id]?.bounds;
    return b && b.y >= top.y - 1 && b.y + b.h <= H && b.h >= top.h - 1;
  };
  let snap = before;
  // Frozen bounds must never be used after a recipe edit. A material
  // selector may have appeared or disappeared, rebuilding the entire view.
  for (let page = 0; page <= ids.length; page++) {
    for (const id of pending) {
      if (!visible(snap, id)) continue;
      const card = snap.nodes[id];
      if (!card.enabled) throw new Error(id + ' unexpectedly disabled in the starter recipe');
      await editRune(id);
      if ((await ui('view')).open_select === 'select.craft.mat_param') {
        const id='select.craft.mat_param';
        await runStep({do:'select', id, option:(await node(id)).value});
      }
      const placed = await ui('snapshot');
      checkLayout(placed);
      const slots = recipeSlots(placed);
      const chosen = slots.find(([, n]) => n.selected)?.[1];
      const expectedLabel = ({Fuse:'Short', Flight:'Straight', 'Gravity Well':'Black Hole', Carry:'Carry · Ride'})[card.label] ?? card.label;
      if (slots.length !== size + 1 || chosen?.label !== expectedLabel || !chosen.bounds) {
        throw new Error(id + ' failed to place its own rune in the selected slot: ' + recipeState(placed));
      }
      if (!placed.nodes['canvas.craft.testbox']?.enabled) {
        throw new Error(id + ' unexpectedly disabled practice');
      }
      const binding = placed.nodes['select.craft.mat_param'];
      if (card.tooltip?.chips.includes('Binds material') && (!binding?.bounds || binding.value !== chosen.value)) {
        throw new Error(id + ' did not expose its bound material');
      }
      await editRune(slots.find(([, n]) => n.selected)[0]);
      snap = await ui('snapshot');
      if (recipeState(snap) !== original) throw new Error(id + ' removal changed the starter recipe');
      pending.delete(id);
    }
    if (!pending.size) break;
    const cards = ids.filter(id => visible(snap, id));
    const bottom = Math.max(...cards.map(id => center(snap.nodes[id].bounds).y));
    const point = center(top);
    if (mobile) {
      const dy = Math.min(120, bottom - point.y);
      if (dy < 24) throw new Error('too few visible rows to drag the rune library');
      await touchPath(Array.from({ length: 6 }, (_, i) => ({ x: point.x, y: bottom - dy * i / 5 })));
    } else {
      // Removing the selected rune moved the pointer out of the library.
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', ...point });
      await synced();
      await send('Input.dispatchMouseEvent', { type: 'mouseWheel', ...point, deltaX: 0, deltaY: 120 });
      await synced();
    }
    snap = await ui('snapshot');
    if (recipeState(snap) !== original) throw new Error('scroll changed the rune rail');
    if (ids.filter(id => visible(snap, id)).join() === cards.join()) break;
  }
  if (pending.size) throw new Error('unreachable rune cards: ' + [...pending].join(', '));
  for (const id of ['card.craft.rune.power_up', 'card.craft.rune.force_up']) {
    if (!visible(snap, id)) throw new Error('missing final enhancements in All: ' + id);
  }
  const missed = (await ui('coverage')).unactivated.filter(id => ids.includes(id));
  if (missed.length) throw new Error('UI-2 did not record activations for ' + missed.join(', '));
  return ids.length;
}

if (opt.runes || (!mobileInput && !relay && !opt.replay && !opt.profile && !opt.books && !testingLinks && (mobile || files.some((f) => basename(f) === 'suite_c_spellforge.json')))) {
  const t0 = Date.now();
  let wheelFailure = null;
  let count = 0;
  try {
    if (!runePart || runePart === 'names') await walkSpellNames();
    if (!['library', 'names', 'ends'].includes(runePart)) await walkEmitters(runePart);
    if (runePart === 'library' || (!runePart && opt.runes !== 'focused')) {
      count = await walkRuneLibrary();
      await workshopShot('library-scrolled');
    }
    if (mobile && (runePart === 'ends' || (!runePart && opt.runes !== 'focused'))) {
      const { walkRailEnds, walkTopRow } = await import('./rail-ends-e2e.mjs');
      try {
        await walkRailEnds({ send, ui, synced, runStep, sleep, shot: workshopShot });
        await walkTopRow({ send, ui, synced, runStep, sleep, shot: workshopShot, inspectLayout, W, H, safeArea });
      } finally {
        await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: true });
      }
    }
  } catch (e) {
    wheelFailure = e.message;
    if (shotDir) await workshopShot('failure').catch(()=>{});
    if (opt.verbose) {
      const snap=await ui('snapshot');
      console.log('Workshop insets', (await ui('view')).safe_area);
      for (const [id,n] of Object.entries(snap.nodes))
        if (/^(?:btn|input|select|meter|canvas|slot|filter|tab)\.craft|^btn\.feedback/.test(id))
          console.log(id, n.bounds);
    }
  }
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (wheelFailure) {
    failed++;
    console.log(`FAIL Rune library (${secs}s): ${wheelFailure}`);
  } else {
    const coverage = runePart ?? 'Emitter, shape, points, long rail, Split, Fuse, When Near, On Expire and 27 lessons';
    console.log(`pass ${coverage} (${count ? count+' cards placed and removed via' : 'focused'} ${mobile ? 'touch' : 'mouse'}, ${secs}s)`);
  }
  results.push({ suite: mobile ? 'mobile_rune_library' : 'desktop_wheel_scroll', pass: !wheelFailure, failure: wheelFailure });
}
if (trialCasts || (!mobile && files.some((f) => basename(f) === 'suite_f_real_match.json'))) {
  const t0 = Date.now();
  let p0bFailure = null;
  try {
    await evaluate(`localStorage.removeItem('artificers.keys.v1')`);
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'desktop' } });
    await ui('cmd', { manual_clock: false });
    await synced();

    const waitGame = async (pred, msg, timeoutMs = 15000) => {
      const start = Date.now();
      let down = 0, polls = 0, st;
      while (Date.now() - start < timeoutMs) {
        st = await evaluate(`window.__artificers_game.state()`);
        if (pred(st)) return st;
        polls++;
        if (!st.player_alive) down++;
        await sleep(32);
      }
      const {tick, phase, cast_seq, recent_casts} = st;
      const {nodes} = await ui('snapshot');
      throw new Error(`timed out waiting for ${msg} ` + JSON.stringify({player_down: `${down} of ${polls} looks`, tick, phase,
        cast_seq, last_casts: recent_casts.slice(-2), swift: nodes['btn.hud.utility']?.value,
        swift_armed: nodes['btn.hud.utility']?.selected, selected: nodes['hud.selected_spell']?.value}));
    };
    const arenaPt = { x: Math.round(W * 0.72), y: Math.round(H * 0.26) };
    // This desktop-only pass has no subsequent touch input. Clear the
    // touch-to-mouse guard before looking at a live actor, not between
    // capturing their state and pressing Cast.
    await waitMouseReady();
    const sample = () => evaluate(`(() => {
      const s = window.__artificers_game.state();
      const {nodes} = window.__artificers_ui.snapshot();
      return {
        tick: s.tick, alive: s.player_alive, actor: s.active_wizard,
        selected: Number(nodes['hud.selected_spell']?.value),
        power: Number(nodes['hud.aim.power']?.value ?? 0), sequence: s.cast_seq ?? 0
      };
    })()`);
    const castAndExpectSlot = async (expectedSlot, phase='starter') => {
      const where = phase + ' slot ' + expectedSlot;
      await mouse('mouseMoved', arenaPt, { buttons: 0 });
      await synced();
      await waitGame(s => s.player_alive && s.driver === 'human', 'ready to cast ' + where, 5000);
      // An equipped Brush reports ink spent instead of throw strength. Detect
      // it from the actual delivery, including after a book edit or rebind.
      const obs = await evaluate("window.__artificers_game.observe('brief')");
      const spell = obs?.spells?.find(s => s.slot === expectedSlot + 1);
      if (!spell) throw Error('No spell observation for ' + where);
      const brush = !!spell.paint;
      const before = await sample();
      if (!before.alive || before.selected !== expectedSlot + 1 || before.power !== 0) {
        throw Error('Trial Lab precondition ' + where + ': ' + JSON.stringify(before));
      }
      let held;
      let release = arenaPt;
      try {
        await mouse('mousePressed', arenaPt);
        if (brush) {
          await synced();
          for (const [x,y] of [[0.55,0.48],[0.35,0.30]]) {
            release = {x: Math.round(W*x), y: Math.round(H*y)};
            await mouse('mouseMoved', release, {buttons:1});
            await synced();
          }
        }
        // A fixed wall-clock sleep can send both events in one rendered
        // frame. Wait for the HUD and simulation to report a real charge.
        const start = Date.now();
        do {
          await synced();
          held = await sample();
          if (!held.alive || held.actor !== before.actor || held.sequence !== before.sequence
              || held.selected !== expectedSlot + 1) {
            throw Error('Trial Lab state changed while holding ' + where);
          }
        } while ((held.power < 8 || held.tick <= before.tick) && Date.now() - start < 4000);
        if (held.power < 8 || held.tick <= before.tick) throw Error('Trial Lab did not ' + (brush ? 'use ink for ' : 'charge ') + where);
      } catch (error) {
        throw Error(error.message + ' ' + JSON.stringify({before,held}));
      } finally {
        await mouse('mouseReleased', release);
      }
      await synced();
      const st = await waitGame(
        s => (s.cast_seq ?? 0) > before.sequence,
        'SimEvent::Cast for ' + where,
        6000,
      ).catch(async error => {
        throw Error(error.message + ' ' + JSON.stringify({before,held,after:await sample()}));
      });
      const last = st.recent_casts.at(-1);
      if (!last || last.kind !== 'cast' || last.slot !== expectedSlot || last.power < 1
          || (brush && last.power !== 100) || last.artificer !== before.actor || st.cast_seq !== before.sequence + 1) {
        throw Error('Trial Lab cast mismatch ' + where + ' ' +
          JSON.stringify({before,held,after:await sample(),slot:last?.slot,power:last?.power}));
      }
      console.log('P0B cast ' + where + (brush ? ' ink=' : ' held=') + held.power + ' released=' + last.power);
    };

    // 1. Real-time Trial Lab: no_cooldowns defaults ON, cast all 7 slots (0..=6) + Swift (Q) in order.
    await mouseClick(center((await node('station.hub.simulator')).bounds));
    await mouseClick(center((await node('btn.title.sandbox')).bounds));
    const labSnap = await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && s.nodes['hud.phase']?.value === 'sandbox',
      'Trial Lab sandbox HUD',
      10000,
    );
    checkPracticeHud(labSnap);
    const labRosterLabel = labSnap.nodes['hud.artificer.0.hp']?.label;
    if (labRosterLabel !== 'Artificer (You)') {
      throw new Error(`Trial Lab hud.artificer.0.hp expected "Artificer (You)", got ${JSON.stringify(labRosterLabel)}`);
    }
    const labState = await evaluate(`window.__artificers_game.state()`);
    if (!labState.sandbox || labState.no_cooldowns !== true) {
      throw new Error(`expected real sandbox with no_cooldowns=true, got ${JSON.stringify(labState)}`);
    }

    // 1b. Trial Lab Live Paint Material via real Shift+Click & Shift+Drag (QA-Chaos-Spellbooks P1 #2):
    //     must paint Gunpowder cells into the live sim WITHOUT firing the equipped spell.
    await mouseClick(center((await node('select.sandbox.paint_mat')).bounds));
    const paintOpts = await ui('options', 'select.sandbox.paint_mat');
    const gpOpt = paintOpts.find((o) => o.label === 'Gunpowder' && o.rect);
    if (!gpOpt) throw new Error(`Gunpowder option missing or unlaid out in select.sandbox.paint_mat`);
    await mouseClick(center(gpOpt.rect));
    await synced();
    const beforePaint = await evaluate(`window.__artificers_game.state()`);
    const worldBounds = (await node('canvas.hud.world')).bounds;
    const pStart = { x: worldBounds.x + worldBounds.w * 0.44, y: worldBounds.y + worldBounds.h * 0.34 };
    const pMid = { x: worldBounds.x + worldBounds.w * 0.50, y: worldBounds.y + worldBounds.h * 0.34 };
    const pEnd = { x: worldBounds.x + worldBounds.w * 0.56, y: worldBounds.y + worldBounds.h * 0.34 };
    mods |= 8;
    await keyEvent('rawKeyDown', 'ShiftLeft');
    await mouseClick(pStart);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pStart.x, y: pStart.y, modifiers: mods });
    await synced();
    await mouse('mousePressed', pStart);
    await synced();
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pMid.x, y: pMid.y, button: 'left', buttons: 1, modifiers: mods });
    await synced();
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pEnd.x, y: pEnd.y, button: 'left', buttons: 1, modifiers: mods });
    await synced();
    await mouse('mouseReleased', pEnd);
    await keyEvent('keyUp', 'ShiftLeft');
    mods &= ~8;
    await synced();
    const afterPaint = await waitGame(
      (s) => (s.paint_ops ?? 0) > (beforePaint.paint_ops ?? 0),
      'Trial Lab Shift+Click/Drag live paint',
      6000,
    );
    if ((afterPaint.cast_seq ?? 0) !== (beforePaint.cast_seq ?? 0)) {
      throw new Error(`Trial Lab Shift+Paint fired a spell (cast_seq ${beforePaint.cast_seq} -> ${afterPaint.cast_seq})`);
    }
    if ((afterPaint.paint_mat_cells ?? 0) <= (beforePaint.paint_mat_cells ?? 0)) {
      throw new Error(`Trial Lab Shift+Paint did not add Gunpowder cells (${beforePaint.paint_mat_cells} -> ${afterPaint.paint_mat_cells})`);
    }

    // Check the numbered shortcuts too, before using the E and R aliases for casts.
    for (const key of ['Digit6', 'Digit7']) {
      await press(key);
      if ((await ui('snapshot')).nodes['hud.selected_spell']?.value !== key.at(-1)) {
        throw new Error(key + ' did not select the numbered spell');
      }
    }
    const slotKeys = ['Digit1', 'Digit2', 'Digit3', 'Digit4', 'Digit5', 'KeyE', 'KeyR'];
    for (let slot = 0; slot < 7; slot++) {
      if (slot % 2 === 0) {
        await mouseClick(center((await node(`btn.hud.spell.${slot}`)).bounds));
      } else {
        await press(slotKeys[slot]);
      }
      const sel = (await ui('snapshot')).nodes['hud.selected_spell']?.value;
      if (sel !== String(slot + 1)) {
        throw new Error(`selecting slot ${slot} left hud.selected_spell=${JSON.stringify(sel)}`);
      }
      await castAndExpectSlot(slot);
    }
    for (let repeat = 0; repeat < 2; repeat++) {
      // The seven casts before this can still knock the player out, and practice starts over
      // when they do: between the look and the click, too. Then the dash is owed another go.
      let beforeSwift, afterSwift;
      for (let go = 1; !afterSwift; go++) {
        const st = await waitGame((s) => s.player_alive === true, `Trial Lab player alive before Swift #${repeat + 1}`, 4000);
        beforeSwift = st.cast_seq ?? 0;
        await press('KeyQ');
        const armed = await evaluate('window.__artificers_game.state()');
        if ((armed.cast_seq ?? 0) !== beforeSwift ||
            (armed.tick >= st.tick && armed.player_alive && !(await ui('snapshot')).nodes['btn.hud.utility']?.selected)) {
          throw Error('Trial Lab Q must arm Swift without firing');
        }
        await mouseClick(arenaPt);
        const now = await waitGame(
          (s) => (s.cast_seq ?? 0) > beforeSwift || s.tick < st.tick || !s.player_alive,
          `Trial Lab Swift (KeyQ) cast #${repeat + 1}`,
          6000,
        );
        if ((now.cast_seq ?? 0) > beforeSwift) afterSwift = now;
        else if (go === 3) throw Error('Trial Lab knocked the player out before three Swifts in a row');
      }
      const swiftEv = afterSwift.recent_casts.at(-1);
      if (!swiftEv || swiftEv.kind !== 'swift') {
        throw new Error(`expected swift cast event #${repeat + 1}, got ${JSON.stringify(swiftEv)}`);
      }
      const utilSnap = (await ui('snapshot')).nodes['btn.hud.utility'];
      if (!utilSnap?.enabled || utilSnap.value !== 'ready') {
        throw new Error(`Trial Lab Swift locked after cast #${repeat + 1}: ${JSON.stringify(utilSnap)}`);
      }
    }

    // 2. Pause, rebind Spell 3 and rebuild the first and last spells in Spellcraft.
    await mouseClick(center((await node('btn.hud.pause')).bounds));
    const tickAtPause = (await evaluate(`window.__artificers_game.state()`)).tick;
    await sleep(160);
    const tickStillPaused = (await evaluate(`window.__artificers_game.state()`)).tick;
    if (tickStillPaused !== tickAtPause) {
      throw new Error(`Trial Lab ticked while paused (${tickAtPause} -> ${tickStillPaused})`);
    }
    await mouseClick(center((await node('btn.pause.settings')).bounds));
    await mouseClick(center((await node('tab.settings.controls')).bounds));
    await mouseClick(center((await node('btn.controls.bind.match.slot.3.0')).bounds));
    await press('KeyF');
    await mouseClick(center((await node('btn.settings.close')).bounds));
    await mouseClick(center((await node('btn.pause.resume')).bounds));

    await mouseClick(center((await node('btn.sandbox.craft')).bounds));
    await waitLive((s) => s.active_screen === 'screen.spellcraft', 'Spellcraft from Trial Lab', 8000);
    await mouseClick(center((await node('btn.craft.add_book')).bounds));
    const gold = n => n.tooltip?.chips?.some(chip => chip.startsWith('Ultimate')) ?? false;
    const edits = [
      { slot: 0, rune: 'line', label: 'Line', cost: '3 pts', wait: 'Every turn · 1.2s live' },
      { slot: 6, rune: 'gas', label: 'Gas', cost: '3 pts', wait: 'Every turn · 1.2s live' },
    ];
    for (const edit of edits) {
      const tab = 'tab.craft.spell.' + edit.slot;
      await mouseClick(center((await node(tab)).bounds));
      await mouseClick(center((await node('btn.craft.clear_spell')).bounds));
      await waitLive(s => s.nodes['btn.craft.clear_spell']?.label === 'Undo clear'
        && s.nodes['slot.craft.rune.0']?.label === '(empty)', 'empty rail after Clear spell', 8000);
      const runePoint = center((await node('card.craft.rune.' + edit.rune)).bounds);
      // A real double-click: four events at once, with no waiting for frames in between. On software
      // rendering, waiting for two frames after each one made two single clicks of it.
      const placed = s => s.nodes['slot.craft.rune.0']?.label === edit.label;
      await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: runePoint.x, y: runePoint.y, modifiers: mods});
      await synced();
      await Promise.all(['mousePressed', 'mouseReleased', 'mousePressed', 'mouseReleased']
        .map((type, i) => mouse(type, runePoint, {clickCount: i < 2 ? 1 : 2})));
      const { nodes } = await waitLive(placed, 'placed ' + edit.rune, 8000);
      if (nodes[tab].label !== 'Spell ' + (edit.slot + 1) || gold(nodes[tab])
          || nodes['meter.craft.spell_budget']?.value !== edit.cost
          || !nodes['meter.craft.book_budget']?.value.endsWith(' / 100')
          || nodes['readout.craft.spell_stats']?.value !== edit.wait) {
        throw new Error('unexpected Spellcraft power or wait for ' + edit.rune);
      }
    }
    await mouseClick(center((await node('btn.craft.save_back')).bounds));
    await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && s.nodes['hud.phase']?.value === 'sandbox',
      'return from Spellcraft to Trial Lab',
      8000,
    );
    for (const edit of edits) {
      const spell = await node('btn.hud.spell.' + edit.slot);
      if (!spell.tooltip?.summary.includes(edit.label) || !spell.tooltip?.chips.includes(edit.cost) || gold(spell)) {
        throw new Error(`Trial Lab did not reflect ${edit.rune}: ${JSON.stringify(spell)}`);
      }
    }

    // Cast the rebound spell and both edited shortcuts. R remains an alias for Spell 7.
    await press('KeyF');
    if ((await ui('snapshot')).nodes['hud.selected_spell']?.value !== '3') {
      throw new Error('rebound KeyF did not select Spell 3 in Trial Lab');
    }
    await castAndExpectSlot(2, "rebound");
    await press('Digit1');
    await castAndExpectSlot(0, "edited");
    await press('KeyR');
    await castAndExpectSlot(6, "edited");

    // Reset Terrain + Reset Keybinds + Exit Trial Lab cleanly stops sim.
    await mouseClick(center((await node('btn.sandbox.reset')).bounds));
    await synced();
    await mouseClick(center((await node('btn.hud.pause')).bounds));
    await mouseClick(center((await node('btn.pause.settings')).bounds));
    await mouseClick(center((await node('tab.settings.controls')).bounds));
    await mouseClick(center((await node('btn.controls.reset_defaults')).bounds));
    await mouseClick(center((await node('btn.settings.close')).bounds));
    await mouseClick(center((await node('btn.pause.forfeit')).bounds));
    await waitLive((s) => s.active_screen === 'screen.title', 'title after Exit Trial Lab', 8000);
    const afterExit = await evaluate(`window.__artificers_game.state()`);
    if (afterExit.running) {
      throw new Error(`Trial Lab sim kept running after exit: ${JSON.stringify(afterExit)}`);
    }

    // 2b. Double-click bleed-through guard on World Table -> World Canvas (QA-Edge-Recovery P2-1):
    //     rapid 15ms double-click must NOT paint a stray dot or trigger modal.confirm_discard on Exit.
    const table = center((await node('station.hub.worlds')).bounds);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: table.x, y: table.y });
    await synced();
    await mouse('mousePressed', table);
    await mouse('mouseReleased', table);
    await sleep(15);
    await mouse('mousePressed', table);
    await mouse('mouseReleased', table);
    const wcSnap = await waitLive((s) => s.active_screen === 'screen.world_canvas', 'World Canvas after double-click', 8000);
    if (wcSnap.nodes['btn.canvas.undo']?.enabled) {
      throw new Error('rapid double-click on station.hub.worlds bled onto canvas.canvas.level (Undo enabled)');
    }
    await mouseClick(center((await node('btn.canvas.exit')).bounds));
    const backTitle = await waitLive((s) => s.active_screen === 'screen.title', 'direct Exit from World Canvas', 8000);
    if (backTitle.open_modals.length > 0) {
      throw new Error(`World Canvas Exit opened unexpected modal after double-click: ${JSON.stringify(backTitle.open_modals)}`);
    }

    // 3. Quick Duel opponent wand isolation: on Easy Bot's turn, sweeping mouse left <-> right
    //    must NEVER cause the bot's wand/facing to be locally controlled or track the cursor.
    await startQuickDuel('Quick Duel');
    const duelSnap = await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && s.nodes['hud.phase']?.value === 'action',
      'Quick Duel action phase',
      20000,
    );
    if (duelSnap.nodes['hud.banner.turn']?.value === 'Your Turn') {
      await press('Enter');
    }
    await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && (s.nodes['hud.banner.turn']?.value ?? '').includes('Easy Bot'),
      'Easy Bot turn',
      25000,
    );
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: 40, y: Math.round(H * 0.45) });
    await synced();
    const botStateL = await evaluate(`window.__artificers_game.state()`);
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: W - 40, y: Math.round(H * 0.45) });
    await synced();
    const botStateR = await evaluate(`window.__artificers_game.state()`);
    const botL = (botStateL.rendered_wands ?? []).find((w) => w.seat === 1);
    const botR = (botStateR.rendered_wands ?? []).find((w) => w.seat === 1);
    if (!botL || !botR) {
      throw new Error(`missing rendered_wands for Easy Bot: L=${JSON.stringify(botStateL.rendered_wands)} R=${JSON.stringify(botStateR.rendered_wands)}`);
    }
    if (botL.local_controlled || botR.local_controlled) {
      throw new Error(`Easy Bot was marked local_controlled on bot turn: L=${JSON.stringify(botL)} R=${JSON.stringify(botR)}`);
    }
    // Resting wand angle must be -35 deg (right) or -145 deg (left), never pointing at local cursor.
    const isResting = (a) => Math.abs(a - -35) < 1.5 || Math.abs(a - -145) < 1.5;
    if (botStateL.phase === 'Action' && botStateR.phase === 'Action' && (!isResting(botL.staff_angle_deg) || !isResting(botR.staff_angle_deg))) {
      throw new Error(`Easy Bot staff tracked local mouse instead of resting: L=${JSON.stringify(botL)} R=${JSON.stringify(botR)}`);
    }

    await ui('cmd', { manual_clock: true });
  } catch (e) {
    p0bFailure = e.message;
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, 'FAIL-p0b.png'), Buffer.from(data, 'base64'));
    }
  }
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (p0bFailure) {
    failed++;
    console.log(`FAIL P0B Trial Lab 7-Slot + Keys-1 + Emitter editing + Bot Spell Isolation (${secs}s): ${p0bFailure}`);
  } else {
    console.log(`pass P0B Trial Lab 7-Slot + Keys-1 + Emitter editing + Bot Spell Isolation (${secs}s)`);
  }
  results.push({ suite: 'p0b_trial_lab_and_wand_isolation', pass: !p0bFailure, failure: p0bFailure });
}
if (!mobile && files.some((f) => basename(f) === 'suite_d_world_canvas.json')) {
  const t0 = Date.now();
  let dragFailure = null;
  try {
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'desktop' } });
    await ui('cmd', { manual_clock: true });
    await synced();

    // 1. World Canvas (canvas.canvas.level): freehand Pencil drag WITHOUT mouseReleased yet.
    await mouseClick(center((await node('station.hub.worlds')).bounds));
    await mouseClick(center((await node('tool.canvas.pencil')).bounds));
    await mouseClick(center((await node('palette.canvas.mat.2')).bounds));
    await runStep({ do: 'select', id: 'slider.canvas.brush_size', option: '32' });
    const blankShot = (await send('Page.captureScreenshot', { format: 'png' })).data;
    const wcPts = [
      await canvasPoint('canvas.canvas.level', 80, 140),
      await canvasPoint('canvas.canvas.level', 160, 140),
      await canvasPoint('canvas.canvas.level', 240, 140),
      await canvasPoint('canvas.canvas.level', 320, 140),
    ];
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: wcPts[0].x, y: wcPts[0].y });
    await synced();
    await mouse('mousePressed', wcPts[0]);
    await synced();
    for (const p of wcPts.slice(1)) {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'left', buttons: 1 });
      await synced();
    }
    // Check BEFORE mouseReleased!
    const midSnap = await ui('snapshot');
    const midDensity = midSnap.nodes['canvas.canvas.level']?.value ?? '';
    if (midDensity.includes('density 0%')) {
      throw new Error(`World Canvas freehand drag did not paint before mouseReleased (${midDensity})`);
    }
    if (!midSnap.nodes['btn.canvas.undo']?.enabled) {
      throw new Error('World Canvas Undo button did not enable during live drag before mouseReleased');
    }
    const midShot = (await send('Page.captureScreenshot', { format: 'png' })).data;
    if (midShot === blankShot) {
      throw new Error('World Canvas rendered frame did not visibly update before mouseReleased');
    }
    await mouse('mouseReleased', wcPts.at(-1));
    await synced();
    // Single Undo must revert the entire continuous drag back to density 0%.
    await mouseClick(center((await node('btn.canvas.undo')).bounds));
    const afterUndoSnap = await ui('snapshot');
    if (!(afterUndoSnap.nodes['canvas.canvas.level']?.value ?? '').includes('density 0%')) {
      throw new Error(`single Undo did not revert World Canvas drag (${afterUndoSnap.nodes['canvas.canvas.level']?.value})`);
    }
    if (afterUndoSnap.nodes['btn.canvas.undo']?.enabled) {
      throw new Error('World Canvas drag pushed more than 1 Undo entry');
    }

    // 2. World Canvas Line tool: rubber-band line appears BEFORE mouseReleased and commits cleanly.
    await mouseClick(center((await node('tool.canvas.line')).bounds));
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: wcPts[0].x, y: wcPts[0].y });
    await synced();
    await mouse('mousePressed', wcPts[0]);
    await synced();
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: wcPts[3].x, y: wcPts[3].y, button: 'left', buttons: 1 });
    await synced();
    const midLineSnap = await ui('snapshot');
    if ((midLineSnap.nodes['canvas.canvas.level']?.value ?? '').includes('density 0%')) {
      throw new Error(`World Canvas Line drag did not preview before mouseReleased (${midLineSnap.nodes['canvas.canvas.level']?.value})`);
    }
    await mouse('mouseReleased', wcPts[3]);
    await synced();
    await mouseClick(center((await node('btn.canvas.undo')).bounds));
    const afterLineUndo = await ui('snapshot');
    if (!(afterLineUndo.nodes['canvas.canvas.level']?.value ?? '').includes('density 0%')) {
      throw new Error(`single Undo did not revert World Canvas Line drag (${afterLineUndo.nodes['canvas.canvas.level']?.value})`);
    }

    // 3. Pixel Wardrobe (canvas.wardrobe.grid): drag WITHOUT mouseReleased mutates pixels + Ctrl+Z reverts.
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'desktop' } });
    await ui('cmd', { manual_clock: true });
    await synced();
    await mouseClick(center((await node('station.hub.customize')).bounds));
    await mouseClick(center((await node('tab.wardrobe.slot.hat')).bounds));
    await mouseClick(center((await node('palette.wardrobe.color.12')).bounds));
    const wardBeforeVal = (await node('canvas.wardrobe.grid')).value;
    const wardBeforeShot = (await send('Page.captureScreenshot', { format: 'png' })).data;
    const wardPts = [
      await canvasPoint('canvas.wardrobe.grid', 0, 0),
      await canvasPoint('canvas.wardrobe.grid', 2, 0),
      await canvasPoint('canvas.wardrobe.grid', 5, 0),
    ];
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: wardPts[0].x, y: wardPts[0].y });
    await synced();
    await mouse('mousePressed', wardPts[0]);
    await synced();
    for (const p of wardPts.slice(1)) {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'left', buttons: 1 });
      await synced();
    }
    const wardMidVal = (await node('canvas.wardrobe.grid')).value;
    if (wardMidVal === wardBeforeVal) {
      throw new Error(`Wardrobe drag did not paint before mouseReleased (${wardBeforeVal} -> ${wardMidVal})`);
    }
    const wardMidShot = (await send('Page.captureScreenshot', { format: 'png' })).data;
    if (wardMidShot === wardBeforeShot) {
      throw new Error('Wardrobe rendered frame did not visibly update before mouseReleased');
    }
    await mouse('mouseReleased', wardPts.at(-1));
    await synced();
    await press('Ctrl+KeyZ');
    const wardAfterUndo = (await node('canvas.wardrobe.grid')).value;
    if (wardAfterUndo !== wardBeforeVal) {
      throw new Error(`single Ctrl+Z did not revert Wardrobe drag (${wardBeforeVal} vs ${wardAfterUndo})`);
    }

    // 4. Anvil Item Painter (canvas.anvil.grid): drag WITHOUT mouseReleased mutates pixels + single Undo reverts.
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'desktop' } });
    await ui('cmd', { manual_clock: true });
    await synced();
    await mouseClick(center((await node('station.hub.crafting')).bounds));
    await mouseClick(center((await node('btn.craft.paint_item')).bounds));
    await mouseClick(center((await node('btn.anvil.clear')).bounds));
    await mouseClick(center((await node('tool.anvil.pencil')).bounds));
    await mouseClick(center((await node('palette.anvil.color.15')).bounds));
    const anvilUndoBefore = Number((await node('btn.anvil.undo')).value ?? '0');
    const anvilPts = [
      await canvasPoint('canvas.anvil.grid', 2, 6),
      await canvasPoint('canvas.anvil.grid', 5, 6),
      await canvasPoint('canvas.anvil.grid', 10, 6),
    ];
    await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: anvilPts[0].x, y: anvilPts[0].y });
    await synced();
    await mouse('mousePressed', anvilPts[0]);
    await synced();
    for (const p of anvilPts.slice(1)) {
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: p.x, y: p.y, button: 'left', buttons: 1 });
      await synced();
    }
    const anvilMidSnap = await ui('snapshot');
    const anvilMidVal = anvilMidSnap.nodes['canvas.anvil.grid']?.value ?? '';
    const anvilMidUndo = Number(anvilMidSnap.nodes['btn.anvil.undo']?.value ?? '0');
    if (anvilMidVal.startsWith('0/256')) {
      throw new Error(`Anvil drag did not paint before mouseReleased (${anvilMidVal})`);
    }
    if (anvilMidUndo !== anvilUndoBefore + 1) {
      throw new Error(`Anvil drag expected undo=${anvilUndoBefore + 1} before release, got ${anvilMidUndo}`);
    }
    await mouse('mouseReleased', anvilPts.at(-1));
    await synced();
    await mouseClick(center((await node('btn.anvil.undo')).bounds));
    const anvilUndoVal = (await node('canvas.anvil.grid')).value ?? '';
    if (!anvilUndoVal.startsWith('0/256')) {
      throw new Error(`single Undo did not revert Anvil drag (${anvilUndoVal})`);
    }
  } catch (e) {
    dragFailure = e.message;
  }
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (dragFailure) {
    failed++;
    console.log(`FAIL Live Continuous Drag-Paint Before Release (${secs}s): ${dragFailure}`);
  } else {
    console.log(`pass Live Continuous Drag-Paint Before Release (World Canvas Pencil+Line, Pixel Wardrobe, Anvil Item Painter + single-stroke Undo, ${secs}s)`);
  }
  results.push({ suite: 'live_drag_paint_before_release', pass: !dragFailure, failure: dragFailure });
}
if (mobile && !opt.runes && !opt.replay && !opt.profile && !opt.books && !testingLinks) {
  const t0 = Date.now();
  let mobFailure = null;
  async function checkMobileDom() {
    // 1. Portrait gate (#artificers-portrait-gate): CSS-only overlay, never tears down WebGL/WASM.
    await send('Emulation.setDeviceMetricsOverride', { width: 390, height: 844, deviceScaleFactor: 1, mobile: true });
    await sleep(120);
    const gateShow = await evaluate(`(() => {
      const g = document.getElementById('artificers-portrait-gate');
      const c = document.getElementById('artificers');
      const r = c ? c.getBoundingClientRect() : null;
      return { display: g ? getComputedStyle(g).display : '', cw: r ? r.width : 0, ch: r ? r.height : 0 };
    })()`);
    const gateSays = await evaluate(`document.getElementById('artificers-portrait-gate').innerText`);
    if (!/rotation lock/.test(gateSays)) throw new Error(`the portrait gate does not mention the rotation lock: ${gateSays}`);
    if (gateShow.display !== 'flex') throw new Error(`portrait gate did not display in 390x844 (display=${gateShow.display})`);
    if (gateShow.cw <= 0 || gateShow.ch <= 0) throw new Error(`canvas collapsed under portrait gate (${gateShow.cw}x${gateShow.ch})`);
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `01-portrait-gate-390x844.png`), Buffer.from(data, 'base64'));
    }
    await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: true });
    await sleep(120);
    await synced();
    const gateHide = await evaluate(`getComputedStyle(document.getElementById('artificers-portrait-gate')).display`);
    if (gateHide !== 'none') throw new Error(`portrait gate stayed visible in landscape ${W}x${H} (display=${gateHide})`);

    // 2. Host-P2P mobile caveat in Create Room + #artificers-kb-bar DOM keyboard proxy on code input.
    await ui('cmd', { reset: { relay_down: false, real: false, layout: 'compact_touch' } });
    await synced();
    await touchTap(center((await node('station.hub.simulator')).bounds));
    await touchTap(center((await node('btn.title.create_room')).bounds));
    checkLayout(await ui('snapshot'));
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `13-create-room-p2p-warning-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    await touchTap(center((await node('btn.create.cancel')).bounds));
    await touchTap(center((await node('station.hub.simulator')).bounds));
    await touchTap(center((await node('btn.title.join_room')).bounds));
    await touchTap(center((await node('input.join.room_code')).bounds));
    const kbState = await evaluate(`(() => {
      const bar = document.getElementById('artificers-kb-bar');
      const inp = document.getElementById('artificers-kb-input');
      const paste = document.getElementById('artificers-kb-paste');
      return {
        open: bar?.dataset.open === '1',
        focused: document.activeElement === inp,
        autocap: inp?.getAttribute('autocapitalize') ?? '',
        pasteVisible: !!paste && !paste.hidden,
      };
    })()`);
    if (!kbState.open || !kbState.focused || kbState.autocap !== 'characters' || !kbState.pasteVisible) {
      throw new Error(`#artificers-kb-bar bad state on code input: ${JSON.stringify(kbState)}`);
    }
    for (const ch of 'ABCD12') await typeChar(ch);
    await synced();
    const joinedVal = (await ui('snapshot')).nodes['input.join.room_code']?.value;
    if (joinedVal !== 'ABCD12') throw new Error(`#artificers-kb-bar did not sync typed value (got ${JSON.stringify(joinedVal)})`);
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `12-dom-keyboard-proxy-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    // MF-P1-2: real browser touch tap gesture on #artificers-kb-done (NO .click() fallback!).
    const kbDonePt = await evaluate(`(() => { const r = document.getElementById('artificers-kb-done').getBoundingClientRect(); return { x: Math.round(r.left + r.width / 2), y: Math.round(r.top + r.height / 2) }; })()`);
    await send('Input.synthesizeTapGesture', { x: kbDonePt.x, y: kbDonePt.y, gestureSourceType: 'touch' });
    await sleep(120);
    await synced();
    if (await evaluate(`document.getElementById('artificers-kb-bar')?.dataset.open === '1'`)) {
      throw new Error('#artificers-kb-bar did not close on real touch tap of #artificers-kb-done (MF-P1-2)');
    }
    // MF-P2-2: denied clipboard fallback on CompactTouch must never tell phone users "Ctrl+V".
    await touchTap(center((await node('btn.join.paste_code')).bounds));
    const pasteErr = (await ui('snapshot')).nodes['err.join.invalid_format']?.error_text ?? '';
    if (!pasteErr || /Ctrl\+V/i.test(pasteErr)) {
      throw new Error(`MF-P2-2 CompactTouch paste error should avoid Ctrl+V, got ${JSON.stringify(pasteErr)}`);
    }
    await touchTap(center((await node('btn.join.cancel')).bounds));

    // 2b. MF-P0-1: Phone touch-drag scrolling in Spellcraft real catalog + Trial Lab 27-material dropdown containment.
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'compact_touch' } });
    await ui('cmd', { manual_clock: true });
    await synced();
    await touchTap(center((await node('station.hub.crafting')).bounds));
    await touchTap(center((await node('filter.craft.category.modifier')).bounds));
    const craftBefore = await ui('snapshot');
    const rail = recipeState;
    const railBefore = rail(craftBefore);
    const hiddenBefore = !craftBefore.nodes['card.craft.rune.boomerang']?.bounds || !craftBefore.nodes['card.craft.rune.phase_step']?.bounds;
    if (!hiddenBefore) {
      throw new Error(`expected boomerang or phase_step clipped before scrolling Mod grid on ${W}x${H}`);
    }
    // Start on the lowest whole card: a fixed height can miss the library, which ends where the spell's summary begins.
    const visibleRunes = Object.entries(craftBefore.nodes).filter(([k, n]) => k.startsWith('card.craft.rune.') && n.bounds).map(([, n]) => n.bounds);
    if (!visibleRunes.length) throw new Error('no visible rune card in Spellcraft Mod grid');
    const lowest = visibleRunes.reduce((a, b) => (b.y > a.y ? b : a));
    const gridX = Math.round(lowest.x + lowest.w / 2);
    const dragStartY = Math.round(lowest.y + lowest.h / 2);
    const dragEndY = Math.max(88, dragStartY - 190);
    const dragPts = [];
    for (let i = 0; i <= 8; i++) {
      dragPts.push({ x: gridX, y: Math.round(dragStartY + ((dragEndY - dragStartY) * i) / 8) });
    }
    await touchPath(dragPts);
    // Second drag ensures bottom rows are reached cleanly on compact 800x360 as well as 844x390.
    await touchPath(dragPts);
    const craftAfter = await ui('snapshot');
    const railAfter = rail(craftAfter);
    if (railAfter !== railBefore) {
      throw new Error(`MF-P0-1 scroll drag changed the rune rail (${railBefore} -> ${railAfter})`);
    }
    for (const rid of ['card.craft.rune.boomerang', 'card.craft.rune.phase_step']) {
      const b = craftAfter.nodes[rid]?.bounds;
      if (!b || b.y < 0 || b.y + b.h > H) {
        throw new Error(`MF-P0-1 ${rid} stayed hidden/clipped after touch scroll on ${W}x${H}: ${JSON.stringify(b)}`);
      }
    }
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `mf-p0-1-spellcraft-scrolled-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    await touchTap(center((await node('btn.craft.save_back')).bounds));

    // Trial Lab 27-material paint dropdown containment at 800x360 / 844x390 + clean exit without Forfeit modal.
    await touchTap(center((await node('station.hub.simulator')).bounds));
    await touchTap(center((await node('btn.title.sandbox')).bounds));
    for (let i = 0; i < 60 && !(await ui('settled')); i++) await ui('cmd', { advance: FRAME_MS });
    await synced();
    await touchTap(center((await node('select.sandbox.paint_mat')).bounds));
    const matOpts = await ui('options', 'select.sandbox.paint_mat');
    if (matOpts.length < 25) {
      throw new Error(`expected full 27-material Trial Lab dropdown, got ${matOpts.length}`);
    }
    for (const mo of matOpts) {
      if (!mo.rect || mo.rect.y < 0 || mo.rect.y + mo.rect.h > H) {
        throw new Error(`MF-P0-1 Trial Lab paint option ${mo.label} overflowed ${W}x${H}: ${JSON.stringify(mo.rect)}`);
      }
    }
    await touchTap(center(matOpts[0].rect));
    await touchTap(center((await node('btn.hud.pause')).bounds));
    await touchTap(center((await node('btn.pause.forfeit')).bounds));
    const afterLabExit = await ui('snapshot');
    if (afterLabExit.active_screen !== 'screen.title' || afterLabExit.open_modals.length !== 0) {
      throw new Error(`MF-P2-2 Exit Trial Lab did not return directly to Title (screen=${afterLabExit.active_screen}, modals=${JSON.stringify(afterLabExit.open_modals)})`);
    }

    // 2c. MF-P1-1: Smooth touchMove scrubbing on Audio slider (0%..100%).
    await touchTap(center((await node('station.hub.simulator')).bounds));
    await touchTap(center((await node('btn.hub.menu')).bounds));
    await touchTap(center((await node('btn.title.settings')).bounds));
    const masterOpts = await ui('options', 'slider.settings.master');
    if (masterOpts.length < 11 || !masterOpts[0].rect || !masterOpts[10].rect) {
      throw new Error(`slider.settings.master missing segment rects: ${JSON.stringify(masterOpts)}`);
    }
    const trackY = Math.round(masterOpts[0].rect.y + masterOpts[0].rect.h / 2);
    const rightX = Math.round(masterOpts[9].rect.x + masterOpts[9].rect.w / 2);
    const leftX = Math.round(masterOpts[0].rect.x - 6);
    const scrubLeft = [];
    for (let i = 0; i <= 8; i++) scrubLeft.push({ x: Math.round(rightX + ((leftX - rightX) * i) / 8), y: trackY });
    await touchPath(scrubLeft);
    const valAfterLeft = Number((await node('slider.settings.master')).value);
    if (!(valAfterLeft <= 10)) {
      throw new Error(`MF-P1-1 leftward touchMove scrub failed on slider.settings.master (got ${valAfterLeft})`);
    }
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `mf-p1-1-audio-slider-scrubbed-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    const farRightX = Math.round(masterOpts[10].rect.x + masterOpts[10].rect.w + 6);
    const scrubRight = [];
    for (let i = 0; i <= 8; i++) scrubRight.push({ x: Math.round(masterOpts[0].rect.x + ((farRightX - masterOpts[0].rect.x) * i) / 8), y: trackY });
    await touchPath(scrubRight);
    const valAfterRight = Number((await node('slider.settings.master')).value);
    if (!(valAfterRight >= 90)) {
      throw new Error(`MF-P1-1 rightward touchMove scrub failed on slider.settings.master (got ${valAfterRight})`);
    }
    await touchTap(center((await node('btn.settings.close')).bounds));

    // 2d. MM-2 on CompactTouch viewport (844x390 / 800x360): long arl1. map code modal fits strictly inside viewport.
    await ui('cmd', { reset: { relay_down: false, real: false, layout: 'desktop' } });
    await ui('cmd', { manual_clock: true });
    await synced();
    // At this point the touch viewport intentionally runs the desktop editor.
    // Exercise its profile shortcut inside Options, then shrink the editor to the phone gate.
    if ((await ui('snapshot')).nodes['badge.title.profile_preview']?.enabled !== false) {
      throw new Error('Lab profile must be read-only on desktop');
    }
    await touchTap(center((await node('station.hub.simulator')).bounds));
    await touchTap(center((await node('btn.hub.menu')).bounds));
    const profile = await node('badge.title.profile_preview');
    if (!profile?.enabled || !profile.bounds) throw new Error('missing desktop profile shortcut');
    await touchTap(center(profile.bounds));
    if (!(await node('tab.settings.profile'))?.selected) throw new Error('profile shortcut did not open Profile');
    await touchTap(center((await node('btn.settings.close')).bounds));
    await touchTap(center((await node('station.hub.customize')).bounds));
    if (!(await node('canvas.wardrobe.grid'))?.bounds) throw new Error('Wardrobe did not open');
    await ui('cmd', { layout: 'compact_touch' });
    await synced();
    const reduced = await ui('snapshot');
    if (!reduced.nodes['panel.mobile.editor_gate'] || reduced.nodes['canvas.wardrobe.grid']) {
      throw new Error('switching to touch left the wardrobe paint grid active');
    }
    await touchTap(center((await node('canvas.wardrobe.preview')).bounds));
    if ((await node('canvas.wardrobe.preview')).value !== 'facing left') {
      throw new Error('wardrobe portrait would not turn after the layout switch');
    }
    await touchTap(center((await node('btn.wardrobe.save_back')).bounds));
    const back = await ui('snapshot');
    if (back.active_screen !== 'screen.title' || back.nodes['badge.title.profile_preview']?.enabled !== false) {
      throw new Error('Back did not restore the compact title with its read-only profile');
    }
    await ui('cmd', { layout: 'desktop' });
    await synced();
    await touchTap(center((await node('station.hub.worlds')).bounds));
    await touchTap(center((await node('tool.canvas.spray')).bounds));
    const mobBrushOpts = await ui('options', 'slider.canvas.brush_size');
    const mobB32 = mobBrushOpts.find((o) => o.label === '32');
    if (mobB32?.rect) await touchTap(center(mobB32.rect));
    for (let row = 0; row < 4; row++) {
      await touchTap(center((await node(`palette.canvas.mat.${9 + row}`)).bounds));
      const y = 36 + row * 64;
      const pts = [];
      for (let x = 24; x <= 488; x += 24) pts.push(await canvasPoint('canvas.canvas.level', x, y + ((x / 24) % 2) * 14));
      await touchPath(pts);
    }
    await touchTap(center((await node('btn.canvas.export')).bounds));
    await ui('cmd', { layout: 'compact_touch' });
    await synced();
    const mobShareSnap = await ui('snapshot');
    const mobCode = mobShareSnap.nodes['readout.share.code']?.value ?? '';
    if (!mobCode.startsWith('arl1.') || mobCode.length < 3000) {
      throw new Error(`MM-2 mobile expected long arl1. share code, got len=${mobCode.length}`);
    }
    for (const id of ['modal.share_code', 'readout.share.code', 'btn.share.copy', 'btn.share.close']) {
      const b = mobShareSnap.nodes[id]?.bounds;
      if (!b || b.y < 0 || b.y + b.h > H || b.x < 0 || b.x + b.w > W) {
        throw new Error(`MM-2 overflow on mobile ${W}x${H}: ${id} bounds=${JSON.stringify(b)}`);
      }
    }
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `mm2-long-share-modal-mobile-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    await touchTap(center(mobShareSnap.nodes['btn.share.copy'].bounds));
    if ((await ui('view')).clipboard !== mobCode) {
      throw new Error('MM-2 mobile Copy did not copy full intact share code');
    }
    await touchTap(center((await node('btn.share.close')).bounds));
    await touchTap(center((await node('btn.canvas.exit')).bounds));

    // 2e. P1-2 regression: rapid 220-char P2P invite burst coalesces in shell.js with zero truncation.
    // The MF/MM-2 checks above leave the Join screen, so return to it from a fresh title first.
    await ui('cmd', { reset: { relay_down: false, real: false, layout: 'compact_touch' } });
    await synced();
    await touchTap(center((await node('station.hub.simulator')).bounds));
    await touchTap(center((await node('btn.title.join_room')).bounds));
    await touchTap(center((await node('btn.join.p2p_join')).bounds));
    await touchTap(center((await node('input.p2p.invite_code')).bounds));
    const longInvite = `#p2p=arp1-invite-${'A1b2C3d4E5'.repeat(20)}XYZ`;
    await evaluate(`(() => {
      const inp = document.getElementById('artificers-kb-input');
      const done = document.getElementById('artificers-kb-done');
      const full = ${JSON.stringify(longInvite)};
      inp.value = '';
      for (let i = 1; i <= full.length; i++) {
        inp.value = full.slice(0, i);
        inp.dispatchEvent(new Event('input', { bubbles: true }));
      }
      done.click();
    })()`);
    await synced();
    const p2pVal = (await ui('snapshot')).nodes['input.p2p.invite_code']?.value;
    if (p2pVal !== longInvite) {
      throw new Error(`#artificers-kb-bar truncated 220-char P2P invite (got ${p2pVal?.length ?? 0} chars)`);
    }
    if (await evaluate(`document.getElementById('artificers-kb-bar')?.dataset.open === '1'`)) {
      throw new Error('#artificers-kb-bar did not close on Done after 220-char burst');
    }
  }

  try {
    await releaseAllTouches();
    if (mobileInput !== 'gameplay') await checkMobileDom();
    // 3. Real multi-touch gameplay on the live lockstep sim (Quick Duel vs Easy Bot):
    //    default floating virtual joystick (diagonal move + hover simultaneously), clean release,
    //    Settings toggle Joystick <-> Buttons (+ localStorage persistence & classic hold pad),
    //    right-side slingshot pull + Cancel, 2-finger pinch, and real slingshot cast.
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'compact_touch' } });
    await ui('cmd', { manual_clock: false });
    await synced();
    await startQuickDuel('Quick Duel (gestures)');
    await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && s.nodes['hud.phase']?.value === 'action' && s.nodes['hud.banner.turn']?.value === 'Your Turn',
      'live Quick Duel Your Turn action phase',
    );
    const initView = await ui('view');
    const initSnap = await ui('snapshot');
    if (initView.touch_controls !== 'joystick') {
      throw new Error(`expected default touch_controls='joystick', got ${JSON.stringify(initView.touch_controls)}`);
    }
    if (initSnap.nodes['hold.hud.touch.left'] || initSnap.nodes['hold.hud.touch.right'] || initSnap.nodes['hold.hud.touch.hover']) {
      throw new Error('classic hold.hud.touch.* buttons must be hidden in Joystick mode');
    }
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `14-hud-joystick-rest-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }

    // 3a. Floating joystick spawn on left-zone touch & diagonal drag -> BOTH move + hover simultaneously!
    const obsBefore = await evaluate(`window.__artificers_game.observe('brief')`);
    const meBefore = (obsBefore?.artificers ?? obsBefore?.wizards)?.find((w) => w.you);
    if (!meBefore?.pos) throw new Error(`observe() missing artificer position: ${JSON.stringify(obsBefore)}`);
    const hoverBefore = meBefore.hover ?? 100;
    const goRight = (meBefore.walk_room?.right ?? 0) >= (meBefore.walk_room?.left ?? 0);
    const dirX = goRight ? 1 : -1;
    const wantMoveBit = goRight ? 2 : 1; // sim::buttons::RIGHT (2) | LEFT (1)
    const HOVER_BIT = 4; // sim::buttons::HOVER
    const joyAnchor = { x: Math.round(W * 0.16), y: Math.round(H * 0.64) };
    const joyDiag = { x: joyAnchor.x + dirX * 36, y: joyAnchor.y - 36 };
    const joyId = nextTouchId++;
    await touchDispatch('touchStart', [{ id: joyId, x: joyAnchor.x, y: joyAnchor.y }]);
    await synced();
    await touchDispatch('touchMove', [{ id: joyId, x: joyDiag.x, y: joyDiag.y }]);
    await sleep(450);
    const joyView = await ui('view');
    if (!joyView.joystick) {
      throw new Error(`floating joystick did not engage on left-zone touch at ${JSON.stringify(joyAnchor)}`);
    }
    const wantBits = wantMoveBit | HOVER_BIT;
    if ((joyView.joystick.buttons & wantBits) !== wantBits) {
      throw new Error(`diagonal joystick drag expected bits ${wantBits} (move+hover), got ${joyView.joystick.buttons} (${JSON.stringify(joyView.joystick)})`);
    }
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `15-hud-joystick-active-diag-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    await touchDispatch('touchEnd', [{ id: joyId, x: joyDiag.x, y: joyDiag.y }]);
    await synced();
    const afterJoyView = await ui('view');
    if (afterJoyView.joystick !== null) {
      throw new Error(`floating joystick did not clear on touchEnd: ${JSON.stringify(afterJoyView.joystick)}`);
    }
    const obsAfterJoy = await evaluate(`window.__artificers_game.observe('brief')`);
    const meAfterJoy = (obsAfterJoy?.artificers ?? obsAfterJoy?.wizards)?.find((w) => w.you);
    const joyDx = Math.abs((meAfterJoy?.pos?.[0] ?? meBefore.pos[0]) - meBefore.pos[0]);
    const joyDy = Math.abs((meAfterJoy?.pos?.[1] ?? meBefore.pos[1]) - meBefore.pos[1]);
    const hoverAfter = meAfterJoy?.hover ?? hoverBefore;
    if (joyDx < 2) {
      throw new Error(`diagonal joystick drag did not move artificer horizontally (before=${meBefore.pos}, after=${meAfterJoy?.pos})`);
    }
    if (hoverAfter >= hoverBefore && joyDy < 4) {
      throw new Error(`diagonal joystick drag did not engage hover jetpack (hover ${hoverBefore} -> ${hoverAfter}, dy=${joyDy})`);
    }

    // 3b. Settings toggle Joystick <-> Buttons (+ localStorage persistence + classic buttons hold check).
    await touchTap(center((await node('btn.hud.pause')).bounds));
    await touchTap(center((await node('btn.pause.settings')).bounds));
    await touchTap(center((await node('tab.settings.controls')).bounds));
    const tcBtnBefore = await node('btn.settings.touch_controls');
    if (tcBtnBefore.value !== 'Joystick') {
      throw new Error(`expected btn.settings.touch_controls='Joystick', got ${JSON.stringify(tcBtnBefore.value)}`);
    }
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, `16-settings-touch-controls-${W}x${H}.png`), Buffer.from(data, 'base64'));
    }
    await touchTap(center(tcBtnBefore.bounds));
    const tcBtnAfter = await node('btn.settings.touch_controls');
    if (tcBtnAfter.value !== 'Buttons') {
      throw new Error(`tapping btn.settings.touch_controls did not switch to 'Buttons' (got ${JSON.stringify(tcBtnAfter.value)})`);
    }
    const storedButtons = await evaluate(`localStorage.getItem('artificers.touch_controls.v1')`);
    if (storedButtons !== 'buttons') {
      throw new Error(`expected localStorage['artificers.touch_controls.v1']='buttons', got ${JSON.stringify(storedButtons)}`);
    }
    await touchTap(center((await node('btn.settings.close')).bounds));
    await touchTap(center((await node('btn.pause.resume')).bounds));
    const padId = goRight ? 'hold.hud.touch.right' : 'hold.hud.touch.left';
    const padCenter = center((await node(padId)).bounds);
    const holdPt = { id: nextTouchId++, x: padCenter.x, y: padCenter.y };
    await touchDispatch('touchStart', [holdPt]);
    await sleep(220);
    const heldSnap = await ui('snapshot');
    const heldView = await ui('view');
    if (!heldSnap.nodes[padId]?.selected || !heldView.held) {
      throw new Error(`Buttons fallback hold on ${padId} did not engage (selected=${heldSnap.nodes[padId]?.selected}, held=${heldView.held})`);
    }
    await touchDispatch('touchEnd', [holdPt]);
    await synced();
    if ((await ui('snapshot')).nodes[padId]?.selected) {
      throw new Error(`${padId} stayed selected after touchEnd`);
    }
    // Switch back to default Joystick mode and confirm classic buttons hide again.
    await touchTap(center((await node('btn.hud.pause')).bounds));
    await touchTap(center((await node('btn.pause.settings')).bounds));
    await touchTap(center((await node('tab.settings.controls')).bounds));
    await touchTap(center((await node('btn.settings.touch_controls')).bounds));
    const storedJoystick = await evaluate(`localStorage.getItem('artificers.touch_controls.v1')`);
    if (storedJoystick !== 'joystick') {
      throw new Error(`expected localStorage['artificers.touch_controls.v1']='joystick', got ${JSON.stringify(storedJoystick)}`);
    }
    await touchTap(center((await node('btn.settings.close')).bounds));
    await touchTap(center((await node('btn.pause.resume')).bounds));
    if ((await ui('snapshot')).nodes[padId]) {
      throw new Error(`${padId} stayed visible after switching back to Joystick`);
    }

    // Slingshot pull (> 16 px deadzone) -> btn.hud.touch.cancel_cast appears -> second finger taps Cancel -> no cast.
    const anchor = { x: Math.round(W * 0.58), y: Math.round(H * 0.44) };
    const pulled = { x: anchor.x - 64, y: anchor.y + 24 };
    const slingId = nextTouchId++;
    await touchDispatch('touchStart', [{ id: slingId, x: anchor.x, y: anchor.y }]);
    await synced();
    await touchDispatch('touchMove', [{ id: slingId, x: pulled.x, y: pulled.y }]);
    await waitLive((s) => !!s.nodes['btn.hud.touch.cancel_cast']?.bounds, 'btn.hud.touch.cancel_cast during slingshot pull', 3000);
    const cancelPos = center((await node('btn.hud.touch.cancel_cast')).bounds);
    const cancelPt = { id: nextTouchId++, x: cancelPos.x, y: cancelPos.y };
    await touchDispatch('touchStart', [cancelPt]);
    await synced();
    await touchDispatch('touchEnd', [cancelPt]);
    await synced();
    await touchDispatch('touchEnd', [{ id: slingId, x: pulled.x, y: pulled.y }]);
    await sleep(160);
    const postCancel = await ui('snapshot');
    if (postCancel.nodes['hud.phase']?.value !== 'action') {
      throw new Error(`cancelled slingshot fired a cast (phase=${postCancel.nodes['hud.phase']?.value})`);
    }

    // Two-finger pinch-zoom on open arena aborts slingshot without casting.
    const p1 = { id: nextTouchId++, x: Math.round(W * 0.45), y: Math.round(H * 0.44) };
    const p2 = { id: nextTouchId++, x: Math.round(W * 0.58), y: Math.round(H * 0.44) };
    await touchDispatch('touchStart', [p1]);
    await synced();
    await touchDispatch('touchStart', [p2]);
    await synced();
    const p1m = { id: p1.id, x: Math.round(W * 0.36), y: p1.y };
    const p2m = { id: p2.id, x: Math.round(W * 0.67), y: p2.y };
    await touchDispatch('touchMove', [p1m, p2m]);
    await synced();
    await touchDispatch('touchEnd', [p1m, p2m]);
    await sleep(160);
    const postPinch = await ui('snapshot');
    if (postPinch.nodes['hud.phase']?.value !== 'action') {
      throw new Error(`two-finger pinch fired a cast (phase=${postPinch.nodes['hud.phase']?.value})`);
    }

    // Slingshot pull + release fires a real cast (phase leaves 'action').
    const castId = nextTouchId++;
    await touchDispatch('touchStart', [{ id: castId, x: anchor.x, y: anchor.y }]);
    await synced();
    await touchDispatch('touchMove', [{ id: castId, x: anchor.x - 72, y: anchor.y + 28 }]);
    await synced();
    await touchDispatch('touchEnd', [{ id: castId, x: anchor.x - 72, y: anchor.y + 28 }]);
    await waitLive((s) => s.nodes['hud.phase']?.value !== 'action', 'slingshot release cast (phase leaving action)', 5000);

    // 4. Mobile Pass 2-tap isolation (P0B): tapping Pass arms Pass? without leaking aim to canvas,
    //    and tapping Pass? passes the turn cleanly!
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'compact_touch' } });
    await ui('cmd', { manual_clock: false });
    await synced();
    await startQuickDuel('Quick Duel (Pass)');
    const passReadySnap = await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && s.nodes['hud.phase']?.value === 'action'
        && s.nodes['hud.banner.turn']?.value === 'Your Turn' && s.nodes['btn.hud.touch.pass']?.enabled
        && s.nodes['btn.hud.touch.pass'].bounds && s.nodes['hud.aim.angle']?.value != null,
      'live Quick Duel Your Turn for Pass check',
    );
    const angleBeforePass = passReadySnap.nodes['hud.aim.angle'].value;
    const beforePass = await evaluate('window.__artificers_game.state()');
    await touchTap(center(passReadySnap.nodes['btn.hud.touch.pass'].bounds));
    const passArmedSnap = await ui('snapshot');
    if (!passArmedSnap.nodes['btn.hud.touch.pass']?.selected || !passArmedSnap.nodes['btn.hud.touch.pass']?.label.includes('Pass?')) {
      throw new Error(`first Pass tap did not arm Pass? (${JSON.stringify(passArmedSnap.nodes['btn.hud.touch.pass'])})`);
    }
    if (passArmedSnap.nodes['hud.aim.angle']?.value !== angleBeforePass) {
      throw new Error(`tapping Pass leaked touch to canvas aim (${angleBeforePass} -> ${passArmedSnap.nodes['hud.aim.angle']?.value})`);
    }
    await touchTap(center(passArmedSnap.nodes['btn.hud.touch.pass'].bounds));
    await waitLive(s => s.active_screen === 'screen.match_hud' &&
      (['turn_resolve', 'turn_intro'].includes(s.nodes['hud.phase']?.value) ||
        (s.nodes['hud.phase']?.value === 'action' && s.nodes['btn.hud.touch.pass']?.enabled === false)),
      'second Pass tap ending turn', 5000);
    const afterPass = await evaluate('window.__artificers_game.state()');
    checkPassCasts(beforePass, afterPass);

    // 5. Mobile Trial Lab real-time slingshot & Swift cast check.
    await ui('cmd', { reset: { relay_down: false, real: true, layout: 'compact_touch' } });
    await ui('cmd', { manual_clock: false });
    await synced();
    await touchTap(center((await node('station.hub.simulator')).bounds));
    await touchTap(center((await node('btn.title.sandbox')).bounds));
    const mobLabSnap = await waitLive(
      (s) => s.active_screen === 'screen.match_hud' && s.nodes['hud.phase']?.value === 'sandbox',
      'mobile Trial Lab sandbox HUD',
      10000,
    );
    checkPracticeHud(mobLabSnap);
    const waitMobAlive = async (label) => {
      const t = Date.now();
      while (Date.now() - t < 4000) {
        const st = await evaluate(`window.__artificers_game.state()`);
        if (st.player_alive === true) return;
        await sleep(32);
      }
      throw new Error(`mobile Trial Lab player stayed dead before ${label}`);
    };
    const labCastCheck = async (slot) => {
      await waitMobAlive(`slot ${slot}`);
      await touchTap(center((await node(`btn.hud.spell.${slot}`)).bounds));
      const before = (await evaluate(`window.__artificers_game.state()`)).cast_seq ?? 0;
      const sid = nextTouchId++;
      await touchDispatch('touchStart', [{ id: sid, x: anchor.x, y: anchor.y }]);
      await synced();
      await touchDispatch('touchMove', [{ id: sid, x: anchor.x - 64, y: anchor.y + 24 }]);
      await synced();
      await touchDispatch('touchEnd', [{ id: sid, x: anchor.x - 64, y: anchor.y + 24 }]);
      const start = Date.now();
      while (Date.now() - start < 6000) {
        const st = await evaluate(`window.__artificers_game.state()`);
        if ((st.cast_seq ?? 0) > before) {
          const last = st.recent_casts.at(-1);
          if (last.kind !== 'cast' || last.slot !== slot) {
            throw new Error(`mobile Trial Lab expected cast slot ${slot}, got ${JSON.stringify(last)}`);
          }
          return;
        }
        await sleep(32);
      }
      throw new Error(`mobile Trial Lab slot ${slot} cast timed out`);
    };
    await labCastCheck(2);
    await labCastCheck(5);
    await waitMobAlive('Swift');
    const beforeMobSwift = (await evaluate(`window.__artificers_game.state()`)).cast_seq ?? 0;
    await touchTap(center((await node('btn.hud.utility')).bounds));
    if (!(await ui('snapshot')).nodes['btn.hud.utility']?.selected ||
        ((await evaluate('window.__artificers_game.state()')).cast_seq ?? 0) !== beforeMobSwift) {
      throw Error('Mobile Swift must stay armed until a slingshot release');
    }
    const swiftFinger = nextTouchId++;
    await touchDispatch('touchStart', [{ id: swiftFinger, x: anchor.x, y: anchor.y }]);
    await synced();
    await touchDispatch('touchMove', [{ id: swiftFinger, x: anchor.x - 64, y: anchor.y + 24 }]);
    await synced();
    await touchDispatch('touchEnd', [{ id: swiftFinger, x: anchor.x - 64, y: anchor.y + 24 }]);
    const swT0 = Date.now();
    let swOk = false;
    while (Date.now() - swT0 < 6000) {
      const st = await evaluate(`window.__artificers_game.state()`);
      if ((st.cast_seq ?? 0) > beforeMobSwift && st.recent_casts.at(-1).kind === 'swift') {
        swOk = true;
        break;
      }
      await sleep(32);
    }
    if (!swOk) throw new Error('mobile Trial Lab Swift slingshot did not emit SwiftCast');
    await ui('cmd', { manual_clock: true });
  } catch (e) {
    mobFailure = e.message;
    if (shotDir) {
      const { data } = await send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, 'FAIL-mobile-input.png'), Buffer.from(data, 'base64'));
    }
  }
  const secs = ((Date.now() - t0) / 1000).toFixed(1);
  if (mobFailure) {
    failed++;
    console.log(`FAIL Mobile DOM & Multi-Touch Real Checks (${secs}s): ${mobFailure}`);
  } else {
    const parts = mobileInput === 'gameplay' ? '' : 'portrait gate, keyboard, ';
    console.log(`pass Mobile DOM & Multi-Touch Real Checks (${parts}joystick, buttons, slingshot, pinch, two-tap Pass, Trial Lab, ${secs}s)`);
  }
  results.push({ suite: 'mobile_real_dom_touch', pass: !mobFailure, failure: mobFailure });
}
if (opt.replay || files.some(f => basename(f) === 'suite_f_real_match.json' || basename(f) === 'suite_g_phone_play.json')) {
  const started = Date.now();
  const { replayRoundTrip } = await import('./replay-e2e.mjs');
  try {
    await replayRoundTrip({ send, ui, synced, runStep, checkLayout, sleep, mobile, repo, fixtureDir: opt["replay-dir"] });
    console.log('pass Real replay download, file round trip, seek and old summary (' + ((Date.now()-started)/1000).toFixed(1) + 's)');
    results.push({ suite: 'replay_e2e', pass: true });
  } catch (e) {
    failed++;
    console.log('FAIL replay round trip: ' + e.message);
    results.push({ suite: 'replay_e2e', pass: false, failure: e.message });
    if (shotDir) {
      await mkdir(shotDir, {recursive:true});
      const { data } = await send('Page.captureScreenshot', {format:'png'});
      await writeFile(join(shotDir, 'FAIL-replay.png'), Buffer.from(data, 'base64'));
    }
  }
}
if (testingMaps) {
  const { mapSlots } = await import('./map-slots-e2e.mjs');
  const checkpoint=async label=>{
    if(!shotDir)return;
    await mkdir(shotDir,{recursive:true});
    const {data}=await send('Page.captureScreenshot',{format:'png'});
    await writeFile(join(shotDir,'maps-'+label+'.png'),Buffer.from(data,'base64'));
  };
  try {
    await mapSlots({pageUrl,send,evaluate,ui,synced,runStep,checkLayout,sleep,checkpoint});
    console.log('pass Eight maps + one, cancel, explicit replacement and reload all eight thumbnails');
    results.push({suite:'map_slots',pass:true});
  } catch (e) {
    failed++;
    console.log('FAIL map slots: '+e.message);
    results.push({suite:'map_slots',pass:false,failure:e.message});
    await checkpoint('failed');
  }
}
if (opt.books || (!suitesOnly && files.some(f => ['suite_c_spellforge.json', 'suite_g_phone_play.json'].includes(basename(f))))) {
  const { walkBooks } = await import('./books-e2e.mjs');
  const checkpoint = async label => {
    if (!shotDir) return;
    await mkdir(shotDir, {recursive: true});
    const { data } = await send('Page.captureScreenshot', {format: 'png'});
    await writeFile(join(shotDir, `books-${W}x${H}-${label}.png`), Buffer.from(data, 'base64'));
  };
  try {
    const tap = async id => { await runStep({do:'click',id}); await runStep({do:'tick',ms:150}); };
    const shoot = async name => {
      await synced();
      await sleep(300);
      await checkpoint(name);
      const {nodes} = await ui('snapshot');
      console.log(name, JSON.stringify(Object.fromEntries(Object.entries(nodes)
        .filter(([id,n]) => ['canvas.anvil.grid','btn.anvil.save','badge.anvil.validator','palette.anvil.color.23','tab.anvil.shapes','input.anvil.hex'].includes(id) || (n.selected && id.startsWith('tab.craft.book')))
        .map(([id,n])=>[id,n.bounds]))));
    };
    const reset = async () => {
      await ui('cmd',{reset:{relay_down:false,real:true,layout:'compact_touch'}});
      await ui('cmd',{manual_clock:true});
      await ui('cmd',{safe_area:safeArea});
      await synced();
      await tap('station.hub.crafting');
      await runStep({do:'tick',ms:2300});
    };
    await reset();
    await send('Browser.grantPermissions',{origin:await evaluate('location.origin'),permissions:['clipboardReadWrite','clipboardSanitizedWrite']});
    const steps=JSON.parse(await readFile('tests/ui/mobile/suite_z_touch_anvil.json','utf8')).steps;
    let startGrid;
    let started=false;
    for(const step of steps) {
      if(!started && step.id !== 'btn.craft.paint_item') continue;
      if(step.id === 'btn.craft.export') break;
      started=true;
      if(step.note) continue;
      if(step.id === 'btn.import.paste') await shoot('bad-import');
      if(step.id === 'btn.anvil.undo' && !step.expect) await shoot('drawn');
      if(step.id === 'input.anvil.hex') {
        await runStep({do:'type',id:step.id,text:'#12XYZ'});
        await shoot('bad-hex');
      }
      if(step.option==='Mask') {
        await tap(step.id);
        await shoot('templates');
        for(const option of await ui('options',step.id)) {
          await runStep({do:'select',id:step.id,option:option.label});
          await runStep({expect:{node:step.id,value:option.label}});
        }
      }
      console.log('step',JSON.stringify(step));
      await runStep(step);
      if (step.id==='btn.import.paste') {
        for(let t=0;t<20;t++){
          if((await node('input.import.code')).value===(await ui('view')).clipboard)break;
          await synced();
        }
        if((await node('input.import.code')).value!==(await ui('view')).clipboard)throw Error('did not paste the exported art');
        await shoot('pasted');
      }
      if(!step.do) continue;
      const {nodes}=await ui('snapshot');
      const b=nodes['canvas.anvil.grid']?.bounds;
      if (b) {
        startGrid ??= JSON.stringify(b);
        if(JSON.stringify(b)!==startGrid) throw Error('grid moved '+JSON.stringify(b)+' first '+startGrid);
        console.log('grid',JSON.stringify(b));
      }
      if(step.id?.startsWith('palette.anvil.') && !nodes[step.id]?.selected) throw Error('did not select '+step.id);
      if (step.id==='btn.craft.paint_item') await shoot('opening');
      if (step.id==='btn.anvil.clear') await shoot('clear');
      if (step.id==='tab.anvil.shapes') await shoot('shapes');
      if (step.id==='list.anvil.preset.obsidian_pillar') await shoot('preset');
      if (step.id==='palette.anvil.color.23') await shoot('last');
      if (step.id==='palette.anvil.custom.6') await shoot('custom');
      if (step.id==='input.anvil.hex') await shoot('hex');
      if (step.id==='toggle.anvil.mirror_x' && nodes[step.id]?.selected) await shoot('mirror');
      if (step.id==='btn.anvil.export') await shoot('export');
      if (step.id==='btn.anvil.import') await shoot('import');
      if (step.id==='btn.anvil.save' && !b) await shoot('applied');
    }
    await tap('btn.craft.save_back');
    await tap('station.hub.crafting');
    await tap('btn.craft.paint_item');
    await shoot('saved');
    await tap('btn.anvil.clear');
    const pen=nextTouchId++;
    for(let y=0;y<=15;y++) {
      const pt = await canvasPoint('canvas.anvil.grid',0,y);
      await touchDispatch(y===0?'touchStart':'touchMove',[{id:pen,...pt}]);
      await synced();
      const n=await node('canvas.anvil.grid');
      if (JSON.stringify(n.bounds)!==startGrid)throw Error('surface moved while drawing');
      if(!n.value.startsWith((y+1)+'/'))throw Error('missed a live pixel '+y+' '+n.value);
    }
    await touchDispatch('touchEnd',[{id:pen,...await canvasPoint('canvas.anvil.grid',0,15)}]);
    await synced();
    await shoot('edge');
    await tap('btn.anvil.undo');
    await runStep({expect:{node:'badge.anvil.validator',value_contains:'fail: 0/16'}});
    if (await evaluate('scrollX!==0 || document.documentElement.scrollWidth>innerWidth')) throw Error('page overflows');
    console.log('pass Phone Anvil');
    results.push({suite: 'books', pass: true});
  } catch (e) {
    failed++;
    console.log('FAIL books: ' + e.message);
    results.push({suite: 'books', pass: false, failure: e.message});
    await checkpoint('FAIL');
  }
}
if (testingLinks) {
  const { spellLinks } = links;
  const checkpoint = async label => {
    if (!shotDir) return;
    await mkdir(shotDir, {recursive:true});
    const { data } = await send('Page.captureScreenshot', {format:'png'});
    await writeFile(join(shotDir, 'spell-' + label + '.png'), Buffer.from(data, 'base64'));
  };
  try {
    await spellLinks({ send, evaluate, ui, synced, runStep, checkLayout, sleep, pageUrl, checkpoint, mobile,
      safeArea: mobile ? safeArea : null });
    console.log('pass Spell links, clipboard, destination, discard, explicit save and reload');
    results.push({ suite: 'spell_links', pass: true });
  } catch (e) {
    failed++;
    console.log('FAIL spell link: ' + e.message);
    results.push({ suite: 'spell_links', pass: false, failure: e.message });
    await checkpoint('failure');
  }
}
if (opt.profile) {
  const started = Date.now();
  const { checkProfile } = await import('./profile-e2e.mjs');
  try {
    await checkProfile({ send, evaluate, ui, synced, runStep, checkLayout, sleep, mobile, pageUrl, W, H, shotDir,
      current: () => session, switchTo: id => { session = id; } });
    console.log('pass Profile saves, two tabs, backup preview + restore, denied storage (' + ((Date.now()-started)/1000).toFixed(1) + 's)');
    results.push({ suite: 'profile_e2e', pass: true });
  } catch (e) {
    failed++;
    console.log('FAIL profile: ' + e.message);
    results.push({ suite: 'profile_e2e', pass: false, failure: e.message });
    if (shotDir) {
      await mkdir(shotDir, {recursive:true});
      const { data } = await send('Page.captureScreenshot', {format:'png'});
      await writeFile(join(shotDir, 'FAIL-profile.png'), Buffer.from(data, 'base64'));
    }
  }
}
await finishWalk();

async function finishWalk() {
  const cov = mergeWelcomeCoverage(await ui('coverage'), welcomeEvidence);
  console.log(`UI-2 coverage (browser, real input): ${cov.summary}`);
  if (opt.verbose || cov.unseen.length < 40) console.log(`  unseen: ${cov.unseen.join(' ')}`);
  console.log(`  unactivated: ${cov.unactivated.join(' ')}`);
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
  process.exit(failed || layoutIssues.size || consoleErrors.length ? 1 : 0);
}
