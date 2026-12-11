#!/usr/bin/env node
// Drives the P2P proof page (built by scripts/p2p-proof.sh) in two headless Chromium tabs over
// the Chrome DevTools Protocol. No npm packages. The driver only carries the codes between the
// tabs, as players would through chat; each tab runs its own frame loop.
//
//   node scripts/p2p-proof.mjs <dir> [--mdns] [--stun url[,url]] [--verbose]
//
// Exit 0 when both tabs finish the match with identical turn-hash trails.
import { spawn } from 'node:child_process';
import { createServer } from 'node:http';
import { readFile, mkdtemp, readdir, rm } from 'node:fs/promises';
import { join, extname } from 'node:path';
import { tmpdir } from 'node:os';

const argv = process.argv.slice(2);
const root = argv[0];
const flag = (k) => argv.includes(`--${k}`);
const stun = flag('stun') ? argv[argv.indexOf('--stun') + 1] : '';
const verbose = flag('verbose');
const t0 = Date.now();
const log = (...a) => console.log(`[${((Date.now() - t0) / 1000).toFixed(1)}s]`, ...a);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// --- Static server.
const mime = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm' };
const server = createServer(async (req, res) => {
  const p = join(root, decodeURIComponent(new URL(req.url, 'http://x').pathname));
  try {
    const body = await readFile(p);
    res.writeHead(200, { 'content-type': mime[extname(p)] ?? 'application/octet-stream' });
    res.end(body);
  } catch {
    res.writeHead(404).end();
  }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const url = `http://127.0.0.1:${server.address().port}/index.html`;

// --- Chromium.
const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
if (!browsers) throw new Error('PLAYWRIGHT_BROWSERS_PATH unset: run inside `nix develop`');
const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
const chrome = join(browsers, dir, 'chrome-linux64', 'chrome');
const profile = await mkdtemp(join(tmpdir(), 'p2p-proof-'));
const args = [
  '--headless=new', '--remote-debugging-port=0', `--user-data-dir=${profile}`,
  '--no-first-run', '--no-default-browser-check',
  '--disable-background-timer-throttling', '--disable-renderer-backgrounding',
  '--disable-backgrounding-occluded-windows',
];
// Plain-IP host candidates: mDNS (`<uuid>.local`) resolution needs multicast, which a sandboxed
// CI box may not have. `--mdns` keeps Chrome's default to exercise that path.
if (!flag('mdns')) args.push('--disable-features=WebRtcHideLocalIpsWithMdns');
const proc = spawn(chrome, [...args, 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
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
const errors = [];
ws.addEventListener('message', (ev) => {
  const msg = JSON.parse(ev.data);
  if (msg.id && pending.has(msg.id)) {
    pending.get(msg.id)(msg);
    pending.delete(msg.id);
  } else if (msg.method === 'Runtime.consoleAPICalled') {
    const text = msg.params.args.map((a) => a.value ?? a.description ?? '').join(' ');
    if (msg.params.type === 'error' || /panicked/.test(text)) errors.push(text.slice(0, 400));
    if (verbose) log(`[console] ${text}`);
  } else if (msg.method === 'Runtime.exceptionThrown') {
    const d = msg.params.exceptionDetails;
    errors.push(`exception: ${d.exception?.description ?? d.text}`.slice(0, 400));
  }
});
const cdp = (sessionId, method, params = {}) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    const t = setTimeout(() => reject(new Error(`CDP ${method} timed out`)), 20_000);
    pending.set(id, (m) => {
      clearTimeout(t);
      m.error ? reject(new Error(`${method}: ${m.error.message}`)) : resolve(m.result);
    });
    ws.send(JSON.stringify({ id, method, params, sessionId }));
  });

async function tab(name) {
  const { targetId } = await cdp(undefined, 'Target.createTarget', { url: 'about:blank' });
  const { sessionId } = await cdp(undefined, 'Target.attachToTarget', { targetId, flatten: true });
  await cdp(sessionId, 'Runtime.enable');
  await cdp(sessionId, 'Page.navigate', { url });
  const evaluate = async (expr) => {
    const r = await cdp(sessionId, 'Runtime.evaluate', { expression: expr, returnByValue: true, awaitPromise: true });
    if (r.exceptionDetails) throw new Error(`${name}: ${r.exceptionDetails.exception?.description ?? r.exceptionDetails.text}`);
    return r.result.value;
  };
  for (let i = 0; !(await evaluate('!!window.p2p_ready').catch(() => false)); i++) {
    if (i > 200) throw new Error(`${name}: page never loaded`);
    await sleep(100);
  }
  const status = async () => JSON.parse(await evaluate('window.p2p_status'));
  return { name, targetId, evaluate, status };
}

async function until(what, ms, f) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out: ${what}`);
    await sleep(50);
  }
}

let failed = false;
const check = (ok, what) => {
  log(`${ok ? 'PASS' : 'FAIL'} ${what}`);
  if (!ok) failed = true;
};

try {
  const host = await tab('host');
  const guest = await tab('guest');
  const S = JSON.stringify(stun);

  // Error paths (UA §3.4 C): a malformed invite or answer is refused at once.
  const badInvite = await guest.evaluate(`(() => { try { p2p.guest_new(${S}, 'bsp1-invite-AAAA', 2); return 'accepted'; } catch (e) { return String(e); } })()`);
  check(/invalid invite/.test(badInvite), `malformed invite refused (${badInvite})`);

  await host.evaluate(`p2p.host_new(${S}, 1); p2p_run(); true`);
  const id = await host.evaluate('p2p.host_invite()');
  const invite = await until('invite code', 20_000, () => host.evaluate('p2p.take_invite()'));
  log(`invite ${id}: ${invite.length} chars: ${invite}`);
  const badAnswer = await host.evaluate(`(() => { try { p2p.host_accept('bsp1-answer-ice'); return 'accepted'; } catch (e) { return String(e); } })()`);
  check(/InvalidAnswer/.test(badAnswer), `malformed answer refused (${badAnswer})`);

  await guest.evaluate(`p2p.guest_new(${S}, ${JSON.stringify(invite)}, 2); p2p_run(); true`);
  const answer = await until('answer code', 20_000, () => guest.evaluate('p2p.take_answer()'));
  log(`answer: ${answer.length} chars: ${answer}`);
  const tHandshake = Date.now();
  await host.evaluate(`p2p.host_accept(${JSON.stringify(answer)})`);

  const lobby = await until('both in the lobby with 2 seats', 20_000, async () => {
    const [h, g] = [await host.status(), await guest.status()];
    return h.state === 'Lobby' && g.state === 'Lobby' && h.seats === 2 && g.seats === 2 && [h, g];
  });
  log(`connected in ${Date.now() - tHandshake} ms; host ${JSON.stringify(lobby[0])}`);
  check(lobby[1].badge === 'P2p', `guest badge is P2p (${lobby[1].badge})`);
  check(/GuestConnected/.test(lobby[0].note), `host saw GuestConnected (${lobby[0].note})`);

  await guest.evaluate('p2p.lobby(true, false)');
  await host.evaluate('p2p.lobby(true, false)');
  await until('both seats ready', 10_000, async () => (await host.status()).ready === 2);
  await until('match started', 10_000, async () => {
    await host.evaluate('p2p.lobby(true, true)');
    await sleep(100);
    return (await guest.status()).state === 'Playing';
  });
  const tMatch = Date.now();
  log('match started');

  const [h, g] = await until('both tabs finished the match', 60_000, async () => {
    const [h, g] = [await host.status(), await guest.status()];
    if (verbose) log(`host turns ${h.turns} guest turns ${g.turns}`);
    return h.outcome && g.outcome && h.turns === g.turns && [h, g];
  });
  log(`match over in ${Date.now() - tMatch} ms`);
  log(`host:  ${JSON.stringify(h)}`);
  log(`guest: ${JSON.stringify(g)}`);
  check(h.turns > 0 && h.trail === g.trail && h.last === g.last, `same hash trail (${h.turns} turns, trail ${h.trail}, last ${h.last})`);
  check(h.outcome === g.outcome, `same outcome (${h.outcome})`);

  // v1 limit (tech §4.6): the host leaving ends the room. A fresh pair; the host tab closes in
  // the lobby and the guest must notice (its Session drops the dead link and cannot reconnect).
  const host2 = await tab('host2');
  const guest2 = await tab('guest2');
  await host2.evaluate(`p2p.host_new(${S}, 3); p2p_run(); p2p.host_invite()`);
  const invite2 = await until('invite code 2', 20_000, () => host2.evaluate('p2p.take_invite()'));
  await guest2.evaluate(`p2p.guest_new(${S}, ${JSON.stringify(invite2)}, 4); p2p_run(); true`);
  const answer2 = await until('answer code 2', 20_000, () => guest2.evaluate('p2p.take_answer()'));
  await host2.evaluate(`p2p.host_accept(${JSON.stringify(answer2)})`);
  await until('guest 2 in the lobby', 20_000, async () => (await guest2.status()).state === 'Lobby');
  const tLeave = Date.now();
  await cdp(undefined, 'Target.closeTarget', { targetId: host2.targetId });
  const left = await until('guest notices the host left', 15_000, async () => {
    const s = await guest2.status();
    return s.state !== 'Lobby' && s;
  }).catch(() => null);
  check(!!left, `guest leaves the lobby state after the host tab closed (${left ? left.state + ' in ' + (Date.now() - tLeave) + ' ms' : 'still Lobby after 15 s'})`);

  check(errors.length === 0, `no console errors${errors.length ? ': ' + errors.join(' | ') : ''}`);
} catch (e) {
  log(`FAIL ${e.message}`);
  failed = true;
} finally {
  proc.kill();
  server.close();
  await rm(profile, { recursive: true, force: true }).catch(() => {});
}
log(failed ? 'p2p-proof: FAILED' : 'p2p-proof: all green');
process.exit(failed ? 1 : 0);
