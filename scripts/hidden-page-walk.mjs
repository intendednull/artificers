// A page hidden for 30 s in a Live Trial on the real relay, at a 100 ms round trip
// (`ui-walk.mjs --e2e --own-body --hidden-page`). Another tab covers the guest's, so the browser
// itself stops its frames; the relay drops a page it has not heard for ten seconds. Back in view
// the guest must reconnect, catch up, predict again and play the same match.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {LEAD, overLimit} from './own-body-walk.mjs';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const HIDDEN_MS = 30_000;
/** Ticks between two slow pages at a 100 ms round trip that still count as in step. */
const IN_STEP = 45;

export async function walkHiddenPage({host, guest, send, shotDir, consoleErrors, checkDeadline, log}) {
  const both = () => Promise.all([host.game('state'), guest.game('state')]);
  const now = () => guest.eval('performance.now()');
  const key = ([code, text, vk], down) => send('Input.dispatchKeyEvent', {type: down ? 'keyDown' : 'keyUp', code, key: text,
    windowsVirtualKeyCode: vk, ...(down ? {text} : {})}, guest.sid);
  const [RIGHT, LEFT] = [['KeyD', 'd', 68], ['KeyA', 'a', 65]];
  for (const end = Date.now() + 30_000; ;) {
    const [, g] = await both();
    if (g.live && g.tick > 200 && g.predict.drawn) break;
    assert(Date.now() < end, 'the match never ran');
    await sleep(100);
  }
  // Every socket's end, in the page's own time.
  await guest.eval(`(() => { window.__ends = [];
    for (const ws of window.__sockets) if (ws.readyState === 1)
      ws.addEventListener('close', (e) => window.__ends.push({t: performance.now(), code: e.code, clean: e.wasClean})); })()`);
  const {targetInfo} = await send('Target.getTargetInfo', {}, guest.sid);
  const before = (await both())[1];

  // Hidden in the middle of a walk: what was predicted then is stale on the return.
  await key(RIGHT, true);
  await sleep(300);
  const cover = await send('Target.createTarget', {url: 'about:blank', browserContextId: targetInfo.browserContextId}, '');
  await send('Target.activateTarget', {targetId: cover.targetId}, '');
  await sleep(500);
  assert.equal(await guest.eval('document.visibilityState'), 'hidden', 'the page is hidden');
  const hid = await now();
  for (const end = Date.now() + HIDDEN_MS; Date.now() < end; await sleep(500)) checkDeadline('hidden page');
  const drawnHidden = await guest.eval(`window.__own.frames.filter((f) => f.t > ${hid}).length`);
  const back = await now();
  await send('Target.activateTarget', {targetId: targetInfo.targetId}, '');
  await send('Target.closeTarget', {targetId: cover.targetId}, '');

  // A key at once, long before the page is in step.
  await key(RIGHT, false);
  await key(LEFT, true);

  // Both pages, until the guest has been in step for two seconds.
  const trail = [];
  let inStep = null;
  for (const end = Date.now() + 60_000; ;) {
    const [h, g] = await both();
    const at = Math.round(await now() - back);
    trail.push({at, tick: g.tick, behind: h.tick - g.tick, reconnects: g.reconnects, catching: g.catching_up});
    const ok = g.reconnects > before.reconnects && !g.catching_up && Math.abs(h.tick - g.tick) <= IN_STEP && g.predict.drawn;
    if (!ok) inStep = null; else inStep ??= at;
    if (inStep !== null && at - inStep > 2_000) break;
    assert(Date.now() < end, `never back in step: ${JSON.stringify(trail.slice(-5))}`);
    await sleep(50);
  }
  await key(LEFT, false);
  const ends = await guest.eval('window.__ends');
  const after = await guest.eval(`window.__own.frames.filter((f) => f.t > ${back})`);
  if (shotDir) {
    await mkdir(shotDir, {recursive: true});
    await writeFile(join(shotDir, 'hidden-page.json'), JSON.stringify({hid, back, ends, trail, after}));
  }
  const rejoined = trail.find((x) => x.reconnects > before.reconnects).at;
  const stale = after.filter((f) => f.t - back < rejoined && f.drawn);
  const gap = (a, b) => Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]));
  const lead = Math.max(0, ...after.filter((f) => !f.down && f.drawn).map((f) => gap(f.drawn, f.room)));
  const aim = Math.max(0, ...after.filter((f) => f.t - back < inStep && f.launch && f.room).map((f) => gap(f.launch, f.room)));
  const walked = Math.max(0, ...after.map((f) => gap(f.room, after[0].room)));
  log(`hidden page: ${drawnHidden} frames while hidden; socket closed ${JSON.stringify(ends.map((e) =>
    ({ms_after_hiding: Math.round(e.t - hid), code: e.code, clean: e.clean})))}; back in view: first frame after ` +
    `${after.length ? Math.round(after[0].t - back) : '?'} ms, rejoined after ${rejoined} ms, in step after ${inStep} ms; ` +
    `most behind ${Math.max(...trail.map((x) => x.behind))} ticks; frames predicted before the rejoin ${stale.length} of ` +
    `${after.filter((f) => f.t - back < rejoined).length}; the room's body walked ${walked} px, was ` +
    `drawn at most ${lead} px away, aim at most ${aim} px before it was in step`);
  assert(ends.length >= 1, 'the relay closed the silent page');
  assert(drawnHidden <= 1, 'the browser drew no frames while hidden');
  assert.equal(stale.length, 0, 'the body was drawn from a stale prediction');
  assert(walked > 5, 'the body never walked after the return');
  assert.equal(overLimit(after).length, 0, `over ${LEAD} px`);

  let same = false;
  // A hash every 120 ticks: one made after the return.
  for (let i = 0; i < 200 && !same; i++) {
    const [a, b] = await both();
    same = !!a.live_hash && a.live_hash === b.live_hash && Number(a.live_hash.split(':')[0]) > trail.at(-1).tick;
    if (same) log(`hidden page: same live hash on both pages: ${a.live_hash}`);
    else await sleep(50);
  }
  assert(same, 'the pages never agreed on a live hash');
  assert.deepEqual(consoleErrors, []);
  console.log('hidden page: PASS');
  return 0;
}
