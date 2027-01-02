// Throwaway: the dialog of a lost picture at its smallest page, and the cards of every spell of the first book.
import { createServer } from 'node:http';
import { readFile, readdir, mkdir, writeFile, mkdtemp } from 'node:fs/promises';
import { spawn } from 'node:child_process';
import { join, extname } from 'node:path';
import { tmpdir } from 'node:os';
const [root, out] = process.argv.slice(2);
await mkdir(out, { recursive: true });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const mime = { '.html': 'text/html', '.js': 'text/javascript', '.wasm': 'application/wasm', '.css': 'text/css', '.json': 'application/json' };
const server = createServer(async (q, r) => {
  const p = join(root, new URL(q.url, 'http://x').pathname);
  try { const f = p.endsWith('/') ? p + 'index.html' : p; const b = await readFile(f); r.writeHead(200, { 'content-type': mime[extname(f)] ?? 'application/octet-stream' }); r.end(b); } catch { r.writeHead(404).end(); }
});
await new Promise((r) => server.listen(0, '127.0.0.1', r));
const browsers = process.env.PLAYWRIGHT_BROWSERS_PATH;
const dir = (await readdir(browsers)).find((d) => d.startsWith('chromium-'));
const exe = join(browsers, dir, (await readdir(join(browsers, dir))).find((d) => d.startsWith('chrome-linux')), 'chrome');
const profile = await mkdtemp(join(tmpdir(), 'pics-'));
const chrome = spawn(exe, ['--no-sandbox', '--mute-audio', '--remote-debugging-port=0', `--user-data-dir=${profile}`, '--headless=new',
  '--use-angle=swiftshader', '--enable-unsafe-swiftshader', 'about:blank'], { stdio: ['ignore', 'ignore', 'pipe'] });
const url = await new Promise((ok) => { let t = ''; chrome.stderr.on('data', (d) => { t += d; const m = t.match(/ws:\/\/\S+/); if (m) ok(m[0]); }); });
const ws = new WebSocket(url); await new Promise((r) => { ws.onopen = r; });
let n = 0; const waiting = new Map();
ws.onmessage = (m) => { const d = JSON.parse(m.data); const w = waiting.get(d.id); if (w) { waiting.delete(d.id); d.error ? w[1](Error(JSON.stringify(d.error))) : w[0](d.result); } };
const send = (method, params = {}, sessionId) => new Promise((a, b) => { waiting.set(++n, [a, b]); ws.send(JSON.stringify({ id: n, method, params, sessionId })); });
let bad = 0;
async function page(w, h, touch) {
  const { browserContextId } = await send('Target.createBrowserContext');
  const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId });
  const { sessionId: s } = await send('Target.attachToTarget', { targetId, flatten: true });
  const c = (m, p) => send(m, p, s);
  await c('Emulation.setDeviceMetricsOverride', { width: w, height: h, deviceScaleFactor: 1, mobile: touch });
  if (touch) await c('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
  await c('Page.enable');
  await c('Page.navigate', { url: `http://127.0.0.1:${server.address().port}/?qa=1` });
  const ev = async (e) => { const r = await c('Runtime.evaluate', { expression: e, returnByValue: true, awaitPromise: true }); if (r.exceptionDetails) throw Error(JSON.stringify(r.exceptionDetails).slice(0, 400)); return r.result.value; };
  const until = async (what, e, ms = 120000) => { for (const t = Date.now(); Date.now() - t < ms; await sleep(100)) { const v = await ev(e).catch(() => null); if (v) return v; } throw Error('timed out: ' + what + ' ' + JSON.stringify(await ev('window.__artificers_ui?.snapshot()?.active_screen').catch(() => null))); };
  const shot = async (name) => { const { data } = await c('Page.captureScreenshot', { format: 'png' }); await writeFile(join(out, name + '.png'), Buffer.from(data, 'base64')); };
  const mouse = (x, y, type = 'mouseMoved') => c('Input.dispatchMouseEvent', { type, x, y, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1 });
  const click = async (id) => { await until(id, `!!window.__artificers_ui.snapshot().nodes[${JSON.stringify(id)}]`); await ev(`window.__artificers_ui.act({Click:${JSON.stringify(id)}})`); await sleep(400); };
  await until('the game', '!!window.__artificers_ui && !document.getElementById("artificers-loading") && window.__artificers_ui.snapshot().active_screen');
  if (await ev('window.__artificers_ui.snapshot().open_modals.includes("modal.welcome")')) await click('btn.welcome.solo').catch(() => click('btn.welcome.guest'));
  await sleep(800);
  const match = async () => {
    await click('station.hub.simulator'); await click('btn.title.quick_duel');
    await click('btn.lobby.toggle_ready'); await click('btn.lobby.start_match');
    await until('the match', 'window.__artificers_ui.snapshot().active_screen==="screen.match_hud"'); await sleep(2500);
  };
  const lose = async (name) => {
    await ev(`(()=>{const e=document.getElementById('artificers').getContext('webgl2').getExtension('WEBGL_lose_context');window.__e=e;e.loseContext();})()`);
    await until('the dialog', `(()=>{const e=document.querySelector('[data-qa="overlay.shell.context_lost"]');return e&&getComputedStyle(e).display!=='none'})()`);
    for (const when of ['', '-after-10-s']) {
      if (when) await sleep(11000);
      await shot(name + when);
      const r = await ev(`(()=>{const b=document.querySelector('.ar-ctx-btn').parentElement,c=b.getBoundingClientRect();return{text:b.innerText.replace(/\\n+/g,' | '),box:[c.left,c.top,c.right,c.bottom],page:[innerWidth,innerHeight],cut:b.scrollHeight>b.clientHeight||b.scrollWidth>b.clientWidth}})()`);
      const ok = !r.cut && r.box[0] >= 0 && r.box[1] >= 0 && r.box[2] <= r.page[0] && r.box[3] <= r.page[1];
      if (!ok) bad++;
      console.log(ok ? 'ok  ' : 'BAD ', name + when, JSON.stringify(r));
    }
  };
  return { ev, until, shot, mouse, click, match, lose };
}
async function tryIt(name, f) { try { await f(); } catch (e) { bad++; console.log('BAD ', name, e.message); } }
for (const [w, h, touch] of [[568, 320, true], [1280, 720, false]]) {
  await tryIt('lab', async () => { const p = await page(w, h, touch); await p.lose(`dialog-lab-${w}`); });
  await tryIt('match', async () => { const p = await page(w, h, touch); await p.match(); await p.lose(`dialog-match-${w}`); });
}
for (const [w, h] of [[1280, 720], [1024, 600]]) await tryIt('cards', async () => {
  const p = await page(w, h, false);
  await p.match();
  for (let i = 0; i < 7; i++) {
    const b = await p.ev(`(()=>{const n=window.__artificers_ui.snapshot().nodes['btn.hud.spell.${i}'];return n&&{b:n.bounds,l:n.label,c:n.tooltip?.chips}})()`);
    const r = b.b; await p.mouse(w / 2, h / 3); await sleep(300);
    await p.mouse(r.x + r.w / 2, r.y + r.h / 2); await sleep(1500);
    await p.shot(`card-${w}-${i + 1}`);
    console.log('card', w, i + 1, b.l, JSON.stringify(b.c));
  }
});
chrome.kill(); server.close();
process.exit(bad ? 1 : 0);
