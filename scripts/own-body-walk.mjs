// The player's own body drawn ahead of the room, in a real browser at a 100 ms round trip
// (`ui-walk.mjs --e2e --own-body`, docs/handoff/own-movement-review.md). Two pages, no bot. The
// guest walks, falls while aiming, is thrown by its own blast, is knocked out and drops in again,
// stalls, and turns the setting off. Every rendered frame is recorded and judged.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';
import {cellToScreen, knockOutSelf, livePicker} from './live-pick.mjs';

/** `predict::LEAD_PX`. */
export const LEAD = 6;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const far = (a, b) => Math.max(Math.abs(a[0] - b[0]), Math.abs(a[1] - b[1]));

/** Page script (before navigation): `__own.frames`, `__own.keys` and the pictures asked for. */
export const recorderSource = `(() => {
  const raf = window.requestAnimationFrame.bind(window);
  const own = window.__own = {frames: [], keys: [], want: null, best: null, error: null};
  addEventListener('keydown', (e) => { if (!e.repeat) own.keys.push({t: performance.now(), code: e.code, down: true}); }, true);
  addEventListener('keyup', (e) => own.keys.push({t: performance.now(), code: e.code, down: false}), true);
  window.requestAnimationFrame = (cb) => raf((t) => {
    cb(t);
    try {
      const src = document.getElementById('artificers');
      if (!src?.width || !window.__artificers_game) return;
      const st = window.__artificers_game.state();
      if (!st?.live || !st.respawn) return;
      const p = st.predict;
      const f = {raf: t, t: performance.now(), tick: st.tick, room: p.room, drawn: p.drawn, launch: p.launch,
        down: !st.respawn.alive || st.respawn.down > 0, placed: st.respawn.placement?.tick ?? 0};
      // Other callbacks of the same refresh see the picture before this frame's.
      const all = own.frames;
      if (all.at(-1)?.raf === t) all[all.length - 1] = f; else all.push(f);
      // The picture is only in the canvas until this task ends.
      const {want} = own;
      if (!want) return;
      const at = f.drawn ?? f.room;
      const score = want === 'gap' ? (f.launch ? Math.abs(f.launch[1] - at[1]) : 0) : 1;
      // The refresh's last callback wins a tie: before the game has drawn, the canvas is empty.
      const best = own.best;
      if (score > (best?.score ?? 0) || (best?.frame.raf === t && score === best.score)) {
        const c = own.best?.c ?? document.createElement('canvas');
        c.width = src.width; c.height = src.height;
        c.getContext('2d').drawImage(src, 0, 0);
        own.best = {score, c, frame: f};
      }
    } catch (e) { own.error = String(e); }
  });
})()`;

/** Where the body was on screen: the room's when nothing is predicted. */
const shown = (f) => f.drawn ?? f.room;

/** Frames that drew a standing body further from the room's than the limit. */
export function overLimit(frames) {
  return frames.filter((f) => !f.down && f.room && far(shown(f), f.room) > LEAD);
}

/**
 * How long after `at` the drawn and the room's body first moved `way` (1 right, -1 left), ms.
 * Each frame is compared with the one before, so a body still going the other way does not count.
 */
export function answers(frames, at, way) {
  const first = (of) => {
    for (let i = 1; i < frames.length; i++) {
      if (frames[i].t <= at) continue;
      if ((of(frames[i])[0] - of(frames[i - 1])[0]) * way > 0) return Math.round(frames[i].t - at);
    }
    return null;
  };
  return {drawn: first(shown), room: first((f) => f.room)};
}

/** The first frame of each life after the first, and how far from the room's body it was drawn. */
export function newLives(frames) {
  return frames.flatMap((f, i) => i > 0 && frames[i - 1].placed !== f.placed && f.placed > 0 && !f.down
    ? [{tick: f.tick, off: far(shown(f), f.room)}] : []);
}

export async function walkOwnBody(o) {
  try {
    return await steps(o);
  } catch (e) {
    // Every frame, to see why.
    const all = await o.guest.eval('({frames: window.__own.frames, keys: window.__own.keys, error: window.__own.error})').catch(() => null);
    if (o.shotDir && all) await writeFile(join(o.shotDir, 'own-body-failed.json'), JSON.stringify(all));
    throw e;
  }
}

async function steps({host, guest, send, shotDir, consoleErrors, checkDeadline, log}) {
  const p = guest;
  const keys = {right: ['KeyD', 'd', 68], left: ['KeyA', 'a', 65], hover: ['Space', ' ', 32]};
  const key = (name, down) => {
    const [code, text, vk] = keys[name];
    return send('Input.dispatchKeyEvent', {type: down ? 'keyDown' : 'keyUp', code, key: text,
      windowsVirtualKeyCode: vk, ...(down ? {text} : {})}, p.sid);
  };
  const mouse = (type, pt) => send('Input.dispatchMouseEvent', {type, x: pt.x, y: pt.y, clickCount: 1,
    button: type === 'mouseMoved' ? 'none' : 'left', buttons: type === 'mousePressed' ? 1 : 0}, p.sid);
  const state = async () => { checkDeadline('own-body walk'); return p.game('state'); };
  const frames = (from = 0) => p.eval(`window.__own.frames.filter((f) => f.t >= ${from})`);
  const now = () => p.eval('performance.now()');
  const picture = async (name) => {
    const got = await p.eval(`(() => { const b = window.__own.best; window.__own.want = window.__own.best = null;
      if (!b) return null;
      const d = b.c.getContext('2d').getImageData(0, 0, b.c.width, b.c.height).data;
      let seen = 0;
      for (let i = 3; i < d.length; i += 4) if (d[i]) seen++;
      return {score: b.score, frame: b.frame, seen: seen / (d.length / 4), url: b.c.toDataURL('image/png')}; })()`);
    assert(got, `no picture for ${name}`);
    assert(got.seen > 0.5, `the ${name} picture is empty`);
    if (shotDir) {
      await mkdir(shotDir, {recursive: true});
      await writeFile(join(shotDir, `own-body-${name}.png`), Buffer.from(got.url.split(',')[1], 'base64'));
    }
    return got;
  };
  const want = (what) => p.eval(`(window.__own.best = null, window.__own.want = ${JSON.stringify(what)})`);
  const until = async (what, secs, pred) => {
    for (const end = Date.now() + secs * 1000; ;) {
      const st = await state();
      if (pred(st)) return st;
      assert(Date.now() < end, `own-body: timed out waiting for ${what}`);
      await sleep(50);
    }
  };
  // Aim at a point of the map relative to the body, kept on the page.
  const aim = async (dx, dy) => {
    const {respawn: r} = await state();
    const pt = cellToScreen(r.view, r.map, [r.me[0] + dx, r.me[1] + dy]);
    const [w, h] = r.view.size;
    await mouse('mouseMoved', {x: Math.min(Math.max(pt.x, 40), w - 40), y: Math.min(Math.max(pt.y, 80), h - 160)});
  };

  await until('the match to run', 30, (st) => st.live && st.tick > 200 && st.predict.drawn);
  await p.click('btn.hud.spell.2'); // a Ball: its guide is a flight
  await aim(120, -40);

  // 1. Walk and turn. The way with room is found by trying.
  const press = async (name, way, held) => {
    const at = await now();
    await key(name, true);
    await sleep(held);
    const [k] = await p.eval(`window.__own.keys.filter((k) => k.down && k.t >= ${at})`);
    assert(k, 'the page saw the key');
    // Far enough back for the frame before the press, however slow the frames are.
    return {...answers(await frames(k.t - 1_000), k.t, way), way: name};
  };
  const pressed = [];
  await want('walk');
  for (let i = 0; i < 4; i++) {
    pressed.push(await press('right', 1, 700));
    await key('right', false);
    if (i % 2) await sleep(500); // else turn at once
    pressed.push(await press('left', -1, 700));
    await key('left', false);
    await sleep(500);
  }
  await picture('walk');
  // The frames behind the numbers, for when a check fails.
  const walked = await frames();
  if (shotDir) await writeFile(join(shotDir, 'own-body-walk.json'),
    JSON.stringify({frames: walked, keys: await p.eval('window.__own.keys'), predict: (await state()).predict}));
  const gaps = walked.slice(1).map((f, i) => Math.round(f.t - walked[i].t)).sort((x, y) => x - y);
  const gap = gaps[gaps.length >> 1];
  log(`own-body: ${gaps.length} frames, ms apart: median ${gap}, most ${gaps.at(-1)}`);
  log(`own-body: presses, ms until the drawn and the room's body moved: ${JSON.stringify(pressed)}`);
  const good = pressed.filter((x) => x.drawn !== null && x.room !== null);
  assert(good.length >= 4, 'too few presses moved the body: a wall on both sides?');
  const mid = (v) => v.sort((a, b) => a - b)[v.length >> 1];
  const [drawnMs, roomMs] = [mid(good.map((x) => x.drawn)), mid(good.map((x) => x.room))];
  assert(roomMs >= 100, `the delay is not there: the room's body moved after ${roomMs} ms`);
  // Three frames at 60 a second, or the next frame on a slow software renderer.
  assert(drawnMs <= Math.max(50, gap * 1.25) && good.every((x) => x.drawn < x.room), `drawn after ${drawnMs} ms`);

  // 2. Hover up, let go and aim to the side while falling: the widest gap is the picture.
  // Slow frames can miss the fast part of a drop, so it gets three.
  const fallFrom = await now();
  let fall;
  for (let drop = 0; drop < 3 && !(fall?.score > 25); drop++) {
    if (drop) await sleep(2_000); // the tank fills again
    await aim(150, -30);
    await key('hover', true);
    await sleep(2_000);
    await want('gap');
    await key('hover', false);
    for (let i = 0; i < 6; i++) { await aim(150, -30); await sleep(150); }
    fall = await picture('fall');
  }
  log(`own-body: the shot started ${fall.score} px below the drawn body at tick ${fall.frame.tick}`);
  assert(fall.score > 25, `the fall was too short for the picture: ${fall.score} px`);
  assert.equal(overLimit(await frames(fallFrom)).length, 0, 'the fall broke the limit');

  // 3. Its own blast at its feet, standing still: only the room can move it.
  let thrown = null;
  for (const slot of [4, 5, 2, 6, 4, 5]) {
    await until('standing still', 20, (st) => st.respawn.alive && st.predict.drawn);
    await sleep(600);
    const from = await now();
    await want('blast');
    await p.click(`btn.hud.spell.${slot}`);
    const {respawn: r} = await state();
    const feet = cellToScreen(r.view, r.map, [r.me[0], r.me[1] + 6]);
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) await mouse(type, feet);
    await sleep(900);
    const got = await frames(from);
    const moved = Math.max(...got.map((f) => far(f.room, got[0].room)));
    // Knocked out by this blast or by a bot: try again in the next life.
    if (got.some((f) => f.down)) continue;
    if (moved < 8) continue;
    thrown = {slot, moved};
    // Once the room's body has stood still for five frames, the drawn one stands there too.
    let rest = [];
    for (const end = Date.now() + 10_000; ; await sleep(100)) {
      rest = (await frames(from)).slice(-5);
      if (rest.length === 5 && rest.every((f) => far(f.room, rest[0].room) === 0)) break;
      assert(Date.now() < end, 'the room\'s body never came to rest');
    }
    assert(rest.slice(-2).every((f) => far(shown(f), f.room) <= 1), 'the drawn body did not settle on the room\'s');
    await picture('blast');
    break;
  }
  assert(thrown, 'no blast threw the player');
  log(`own-body: slot ${thrown.slot} threw it ${thrown.moved} px`);

  // 4. Knocked out, then a click on a new place.
  const lifeFrom = await now();
  await knockOutSelf(p, send, log);
  await want('new life');
  const picker = livePicker(log, send);
  await (async () => {
    for (const end = Date.now() + 20_000; Date.now() < end; await sleep(50)) {
      checkDeadline('own-body respawn');
      const [st, s] = await p.eval('[window.__artificers_game.state(), window.__artificers_ui.snapshot()]');
      await picker.step(p, s, st);
      if (picker.picks.length && st.respawn.alive) return;
    }
    assert.fail('never dropped in again');
  })();
  const lives = newLives(await frames(lifeFrom));
  assert(lives.length >= 1 && lives.every((l) => l.off <= LEAD), `new lives: ${JSON.stringify(lives)}`);
  await sleep(300);
  await picture('new-life');
  log(`own-body: new lives ${JSON.stringify(lives)}`);

  // 5. The page holds still for two seconds in the middle of a walk.
  await sleep(1_500);
  await key('right', true);
  await sleep(300);
  await p.eval('(() => { const end = performance.now() + 2000; while (performance.now() < end); })()');
  await until('the page to catch up', 20, (st) => !st.catching_up && st.predict.drawn);
  await sleep(500);
  await key('right', false);

  // Everything so far, frame by frame.
  const all = await frames();
  assert.equal(await p.eval('window.__own.error'), null);
  const over = overLimit(all);
  assert.equal(over.length, 0, `over ${LEAD} px: ${JSON.stringify(over.slice(0, 5))}`);
  assert(all.filter((f) => f.down).every((f) => f.drawn === null), 'a body that is down is the room\'s');
  const moving = all.filter((f, i) => i > 0 && !f.down && !all[i - 1].down && f.drawn && far(f.room, all[i - 1].room) > 0);
  const ahead = moving.filter((f) => far(f.drawn, f.room) > 0).length;
  log(`own-body: ahead of the room in ${ahead} of the ${moving.length} frames where it moved`);
  assert(moving.length >= 30 && ahead * 2 > moving.length, 'the body was hardly ever ahead');

  // 6. The setting off: the room's body, exactly.
  for (const id of ['btn.hud.pause', 'btn.pause.settings', 'tab.settings.video', 'toggle.settings.instant_movement']) {
    await p.clickReal(id);
  }
  await p.clickReal('btn.settings.close');
  if ((await p.snap()).nodes['btn.pause.resume']) await p.clickReal('btn.pause.resume');
  await sleep(500);
  const offFrom = await now();
  await key('left', true);
  await sleep(500);
  await key('left', false);
  await key('right', true);
  await sleep(500);
  await key('right', false);
  const off = await frames(offFrom);
  const moved = Math.max(...off.map((f) => far(f.room, off[0].room)));
  assert(moved > 5, 'it walked with the setting off');
  assert(off.every((f) => f.drawn === null), 'the setting is off and a body was still drawn ahead');

  // Both pages played the same match.
  const lost = (await state()).predict.changes.lost;
  assert.equal(lost, 0, `${lost} changes were lost`);
  let same = false;
  for (let i = 0; i < 100 && !same; i++) {
    const [a, b] = await Promise.all([host.game('state'), guest.game('state')]);
    same = !!a.live_hash && a.live_hash === b.live_hash;
    if (!same) await sleep(50);
  }
  assert(same, 'the pages never agreed on a live hash');
  assert.deepEqual(consoleErrors, []);
  console.log(`own-body: PASS: ${all.length} frames, never over ${LEAD} px; a press moved the drawn body after ${drawnMs} ms ` +
    `and the room's after ${roomMs} ms (medians of ${good.length}); fall gap ${fall.score} px; same live hash`);
  return 0;
}
