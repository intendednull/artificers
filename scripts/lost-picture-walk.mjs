// The browser takes a page's WebGL picture away in the middle of an online match.
// scripts/lost-picture.sh runs every part. One match at a time:
//
//   ui-walk.mjs --e2e --lost-picture recovery [--live] [--mobile --size 667x375]
//       the picture comes back: one reload by itself, the same seat, a cast, equal worlds. A second loss
//       within two minutes: no reload, the dialog and its button. In turns also a loss in the player's own turn.
//   ui-walk.mjs --e2e --lost-picture forever [--live] ...   it never comes back: the dialog stays usable
//   ui-walk.mjs --e2e --lost-picture host [--live]          the page that made the room (and drives its bot) loses it
//   ui-walk.mjs --e2e --lost-picture out                    out of a match in turns, on the page that made the bots: still the own seat
//   ui-walk.mjs --e2e --lost-picture late --live            after three minutes of a Live Trial the relay refuses a return
//   ui-walk.mjs --watching --lost-picture watching [--live] ...   a second tab of the same browser watches its own player
//   ui-walk.mjs --watching --lost-picture one-tab [--live] ...    other tabs of the browser load while one plays: nobody takes its seat
//   ui-walk.mjs --watching --lost-picture way-back ...             a tab in the Lab takes the seat, returns to it, and reads that the game is over
//   ui-walk.mjs --watching --lost-picture way-back-trouble ...     a tab that can't reach the room asks for the seat, and two ask at once
//   ui-walk.mjs --watching --lost-picture tab-races                 the same, each page stopped where the order of events matters
//   ui-walk.mjs --watching --lost-picture gave-up [--live] ...    the same after the player gave up and looks on
//
// Only loopback relays. Room codes, seat tokens and invitations are never printed.
import assert from 'node:assert/strict';
import { mkdir, writeFile } from 'node:fs/promises';
import { acceptWelcome } from './welcome-e2e.mjs';
import { join } from 'node:path';

export const PARTS = ['recovery', 'forever', 'host', 'late', 'out', 'watching', 'gave-up', 'one-tab', 'way-back', 'way-back-trouble', 'tab-races'];
const COOLDOWN_MS = 120_000;
const RESTORE_WINDOW_MS = 10_000;
const RESTORE_AFTER_MS = 1_500;
// Long enough that a reload that was merely late would have happened.
const QUIET_MS = 13_000;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const secs = (ms) => Math.round(ms / 100) / 10;

// Runs in every new document: when the page drew, showed the match and was in step again.
function recordReturn() {
  const t = window.__return = {};
  const now = () => Math.round(performance.now());
  const frame = () => {
    try {
      const ui = window.__artificers_ui;
      if (ui?.view()?.synced) {
        t.firstFrame ??= now();
        if (ui.snapshot().active_screen === 'screen.match_hud') {
          t.hud ??= now();
          const g = window.__artificers_game.state();
          if (g.running && !g.catching_up) { t.ready = now(); return; }
        }
      }
    } catch { /* still loading */ }
    if (now() < 90_000) requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
}

/** What the dialog shows and whether its button can really be pressed. */
function readDialog() {
  const el = document.querySelector('[data-qa="overlay.shell.context_lost"]');
  if (!el || getComputedStyle(el).display === 'none') return null;
  const button = el.querySelector('[data-qa="btn.shell.context_lost.reload"]');
  const r = button.getBoundingClientRect();
  const card = button.parentElement, c = card.getBoundingClientRect();
  const x = r.left + r.width / 2, y = r.top + r.height / 2;
  return {
    text: el.querySelector('.ar-ctx-body').textContent,
    button: button.textContent, x, y, w: r.width, h: r.height,
    inside: r.left >= 0 && r.top >= 0 && r.right <= innerWidth && r.bottom <= innerHeight,
    onTop: document.elementFromPoint(x, y) === button,
    whole: c.left >= 0 && c.top >= 0 && c.right <= innerWidth && c.bottom <= innerHeight
      && card.scrollHeight <= card.clientHeight && card.scrollWidth <= card.clientWidth,
  };
}

const LOSE = (restore) => `(() => {
  const ext = document.getElementById('artificers').getContext('webgl2')?.getExtension('WEBGL_lose_context');
  if (!ext) return null;
  window.__lostExt = ext;
  ext.loseContext();
  ${restore === null ? '' : `setTimeout(() => ext.restoreContext(), ${restore});`}
  return performance.timeOrigin;
})()`;

const ERRORS_OF_A_LOSS = /WebSocket|CONTEXT_LOST_WEBGL|webglcontextlost|Context lost|wgpu/i;

/** Everything about one page's picture, whichever walk opened the page. */
export function pictures({ send, log, until }) {
  const raw = (p, method, args) => send(method, args, p.sid);
  const origin = (p) => p.eval('performance.timeOrigin').catch(() => null);
  const dialog = (p) => p.eval(`(${readDialog})()`);

  async function lose(p, restore) {
    const doc = await p.eval(LOSE(restore));
    assert(doc, 'WEBGL_lose_context is missing');
    const at = Date.now();
    const seen = await until(`${p.name}'s dialog`, () => dialog(p), 5_000);
    return { doc, at, seen };
  }

  function usable(d, why) {
    assert(d, `${why}: the dialog is gone`);
    assert(d.inside && d.onTop, `${why}: the button is covered or outside the page ${JSON.stringify(d)}`);
    assert(d.whole, `${why}: part of the dialog is outside the page`);
    assert(d.h >= 44 && d.w >= 44, `${why}: the button is too small`);
  }

  async function press(p) {
    const d = await dialog(p);
    usable(d, p.name);
    const { x, y } = d;
    if (p.touch) {
      const point = { x: Math.round(x), y: Math.round(y), id: 90, force: 1 };
      await raw(p, 'Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [point] });
      await raw(p, 'Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] });
    } else {
      for (const [type, buttons] of [['mouseMoved', 0], ['mousePressed', 1], ['mouseReleased', 0]])
        await raw(p, 'Input.dispatchMouseEvent', { type, x, y, buttons, button: buttons || type === 'mouseReleased' ? 'left' : 'none', clickCount: type === 'mouseMoved' ? 0 : 1 });
    }
    return Date.now();
  }

  /** The dialog stays, the page does not navigate, and the button is usable throughout. */
  async function stays(p, loss, ms, each) {
    const texts = [loss.seen.text];
    while (Date.now() - loss.at < ms) {
      assert.equal(await origin(p), loss.doc, `${p.name} reloaded by itself ${secs(Date.now() - loss.at)} s after the loss`);
      const d = await dialog(p);
      usable(d, p.name);
      if (d.text !== texts.at(-1)) { texts.push(d.text); log(`${p.name}: after ${secs(Date.now() - loss.at)} s the dialog says "${d.text}"`); }
      await each?.();
      await sleep(250);
    }
    return texts;
  }

  const reloaded = (p, doc, ms = 30_000) => until(`${p.name}'s new page`, async () => {
    const now = await origin(p);
    return now && now !== doc && Date.now();
  }, ms);

  return { lose, press, stays, dialog, origin, reloaded, usable };
}

export async function walkLostPicture({ host, guest, send, shotDir, live, part, consoleErrors, checkDeadline, log }) {
  const A = part === 'host' || part === 'out' ? host : guest;
  const B = A === guest ? host : guest;
  const report = { part, mode: live ? 'live' : 'turns', size: `${A.width}x${A.height}` };

  async function until(what, check, ms = 60_000) {
    for (const end = Date.now() + ms; ;) {
      checkDeadline(what);
      const r = await check();
      if (r) return r;
      if (Date.now() > end) throw new Error(`timed out waiting for ${what}: ${JSON.stringify(await brief())}`);
      await sleep(80);
    }
  }
  const pic = pictures({ send, log, until });
  const both = () => Promise.all([A, B].map((p) => p.game('state')));
  const human = (g) => (g.your_seats ?? []).filter((s) => !(g.bot_seats ?? []).includes(s));
  const brief = async () => (await Promise.all([A, B].map((p) => p.game('state').catch(() => null)))).map((g) => g && ({
    running: g.running, turn: g.turn, phase: g.phase, driver: g.driver, left: g.ticks_left, tick: g.tick, hashes: g.hashes,
    live_hash: g.live_hash, seats: g.your_seats, bots: g.bot_seats, catching: g.catching_up, reconnects: g.reconnects, outcome: g.outcome }));
  // Only the shared prefix is compared, thus two pages a turn apart still count as agreeing.
  const last = (g) => (live ? g.live_hash : `${g.hashes}:${g.hash}`);
  const at = (g) => Number(last(g)?.split(':')[0] ?? 0);

  let name = 0;
  async function shot(p, tag) {
    if (!shotDir) return;
    const { data } = await send('Page.captureScreenshot', { format: 'png' }, p.sid);
    await mkdir(shotDir, { recursive: true });
    await writeFile(join(shotDir, `${String(++name).padStart(2, '0')}-${tag}.png`), Buffer.from(data, 'base64'));
  }

  const myTurn = (g) => g.driver === 'human' && g.phase === 'Action';
  const passed = new Map();
  async function pass(p) {
    const g = await p.game('state');
    if (!myTurn(g) || passed.get(p.name) === g.turn) return;
    passed.set(p.name, g.turn);
    await p.game('act', { steps: ['end_turn'] });
  }
  const turnOf = (p, other, left) => until(`${p.name}'s turn`, async () => {
    if (!myTurn(await p.game('state'))) { await pass(other); return false; }
    const g = await p.game('state');
    if (g.ticks_left != null && g.ticks_left < left) { await pass(p); return false; }
    return g;
  }, 120_000);

  /** A new common checkpoint after `after`, with the same hash on both pages. */
  const agree = (after, ms = 90_000) => until('equal worlds on both pages', async () => {
    if (!live) for (const p of [A, B]) await pass(p);
    const pair = await both();
    // The bots may end it first. Then the result has to be the same.
    if (part === 'out' && pair.every((g) => g.outcome)) { assert.deepEqual(pair[0].outcome, pair[1].outcome); return at(pair[0]); }
    if (!pair.every((g) => at(g) > after) || at(pair[0]) !== at(pair[1])) return false;
    assert.equal(last(pair[0]), last(pair[1]), 'the two pages show different worlds');
    return at(pair[0]);
  }, ms);

  async function pointer(p, type, x, y) {
    if (p.touch) {
      await send('Input.dispatchTouchEvent', { type: { down: 'touchStart', move: 'touchMove', up: 'touchEnd' }[type],
        touchPoints: type === 'up' ? [] : [{ id: 7, x: Math.round(x), y: Math.round(y), force: 1 }] }, p.sid);
    } else {
      await send('Input.dispatchMouseEvent', { type: { down: 'mousePressed', move: 'mouseMoved', up: 'mouseReleased' }[type], x, y,
        button: type === 'move' ? 'none' : 'left', buttons: type === 'down' ? 1 : 0, clickCount: type === 'move' ? 0 : 1 }, p.sid);
    }
  }
  const frames = async (p, n = 3) => {
    const want = (await p.ui('view')).frame + n;
    await until(`${p.name}'s next frames`, async () => (await p.ui('view')).frame >= want, 15_000);
  };

  /** A cast with the real mouse or finger from the recovered page, seen by both. */
  async function cast(tag) {
    if (live) await until('a living player', async () => (await A.game('state')).respawn?.alive, 30_000);
    else await turnOf(A, B, 420);
    const before = await both();
    const seat = human(before[0])[0];
    const from = Date.now();
    const [x, y] = A.touch ? [A.width * 0.58, A.height * 0.44] : [A.width * 0.63, A.height * 0.34];
    if (!A.touch) { await pointer(A, 'move', x, y); await frames(A, 2); }
    await pointer(A, 'down', x, y);
    await frames(A, 5);
    if (A.touch) { await pointer(A, 'move', x - 64, y + 24); await frames(A, 3); }
    await pointer(A, 'up', x, y);
    await until('the cast on both pages', async () => (await both()).every((g, i) => g.cast_seq > before[i].cast_seq
      && g.recent_casts.some((c) => c.kind === 'cast' && c.artificer === seat && c.tick >= before[i].tick)), 20_000);
    await shot(A, tag);
    log(`${A.name}: cast seen on both pages ${secs(Date.now() - from)} s after the press`);
    log(`both pages agree at ${live ? 'tick' : 'turn hash'} ${await agree(Math.max(...before.map(at)))}`);
  }

  // The page that kept its picture must go on, without a pause and without a reconnect.
  function watchPeer(from) {
    let running = true, tick = from.tick, since = Date.now(), gap = 0;
    const done = (async () => {
      while (running) {
        const g = await B.game('state');
        assert(g.running && g.reconnects === from.reconnects, 'the other player lost the match');
        if (g.tick > tick) { gap = Math.max(gap, Date.now() - since); since = Date.now(); tick = g.tick; }
        await sleep(150);
      }
      return { ticks: tick - from.tick, gap: Math.max(gap, Date.now() - since) };
    })();
    done.catch(() => {});
    return () => { running = false; return done; };
  }

  /** Back in the same seat and in step with the other page. Returns the seconds since `from`. */
  async function back(seat, level, from, tag) {
    await until('the player back in step', async () => {
      const [a, b] = await Promise.all([A.game('state').catch(() => null), B.game('state')]);
      if (!a?.running) return false;
      assert.deepEqual(human(a), [seat], 'another seat after the reload');
      assert.equal(a.level_hash, level, 'another map after the reload');
      return !a.catching_up && (live ? Math.abs(a.tick - b.tick) <= 45 : a.turn === b.turn && a.hashes === b.hashes);
    }, 90_000);
    const away = Date.now() - from;
    const s = await A.snap();
    assert.equal(s.active_screen, 'screen.match_hud');
    assert.deepEqual(s.open_modals, [], 'a question stands in the way of the match');
    assert.equal(await pic.dialog(A), null);
    await shot(A, tag);
    return { away_s: secs(away), page_ms: await A.eval('window.__return') };
  }

  async function automatic(tag) {
    const [a, b] = await both();
    const seat = human(a)[0];
    const stop = watchPeer(b);
    const loss = await pic.lose(A, RESTORE_AFTER_MS);
    assert.match(loss.seen.text, /^Restoring the picture/);
    const fresh = await pic.reloaded(A, loss.doc);
    const r = await back(seat, a.level_hash, loss.at, `${tag}-back`);
    const peer = await stop();
    if (live) assert(peer.gap < 2_500, `the other page stood still for ${peer.gap} ms`);
    const doc = await pic.origin(A);
    return { loss, doc, a, b, ...r, reload_after_s: secs(fresh - loss.at), peer_gap_ms: peer.gap };
  }
  const line = (r) => ({ away_s: r.away_s, picture_gone_s: RESTORE_AFTER_MS / 1000, reload_after_s: r.reload_after_s, page_ms: r.page_ms, peer_gap_ms: r.peer_gap_ms });

  async function manual(loss, before, tag) {
    const pressed = await pic.press(A);
    await pic.reloaded(A, loss.doc);
    const r = await back(human(before)[0], before.level_hash, pressed, `${tag}-back`);
    return { after_press_s: r.away_s, page_ms: r.page_ms };
  }

  // --- The match is running on both pages.
  await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${recordReturn})()` }, A.sid);
  if (live) await until('the middle of a Live Trial', async () => (await both()).every((g) => g.live && g.tick >= (part === 'late' ? 10_920 : 1_800)), 260_000);
  else {
    await until('the third turn', async () => { for (const p of [A, B]) await pass(p); return (await both()).every((g) => g.turn >= 2); }, 120_000);
    await turnOf(B, A, 900);
  }
  await shot(A, 'before');

  if (part === 'late') {
    const [a] = await both();
    const loss = await pic.lose(A, RESTORE_AFTER_MS);
    pic.usable(loss.seen, A.name);
    await shot(A, 'late-dialog');
    assert.match(loss.seen.text, /too late to rejoin/, 'promises a return that the relay refuses');
    await pic.reloaded(A, loss.doc);
    const s = await until('the page after its late return', async () => {
      const s = await A.snap().catch(() => null);
      return s?.active_screen === 'screen.title' && s.nodes['toast.lobby.late_return']?.bounds
        && await A.eval('!document.getElementById("artificers-loading")') && s;
    });
    report.late = { away_s: secs(Date.now() - loss.at), dialog: loss.seen.text, says: s.nodes['toast.lobby.late_return'].label };
    await shot(A, 'late-refused');
    const over = await until('the other player winning', async () => { const g = await B.game('state'); return g.outcome && g; }, 15_000);
    assert.equal(over.lives[human(a)[0]], 0);
  } else if (part === 'out') {
    const seat = human(await A.game('state'))[0];
    const health = async () => {
      const { nodes } = await A.snap();
      return [0, 1, 2, 3].map((k) => Number(nodes[`hud.artificer.${k}.hp`]?.value));
    };
    const hp = async () => (await health())[seat];
    let last = '', turn = -1, n = 0;
    // The player casts at their own feet, in turn the three spells that hurt most there. A plan with one that still
    // cools down is accepted and nothing comes of it. The other player passes: their shots wore the bot down first.
    const castAtFeet = async () => {
      const g = await A.game('state');
      if (!myTurn(g) || turn === g.turn) return;
      for (let k = 0; k < 3; k++) {
        const slot = [5, 4, 2][n++ % 3];
        const r = await A.game('act', { steps: [{ cast: { slot, aim_deg: -90, power: 0.9, retreat: 'stay' } }] });
        if (r.error) continue;
        turn = g.turn;
        last = `slot ${slot}`;
        return;
      }
      await pass(A);
    };
    let shown = '';
    await until('the player out of the match', async () => {
      const g = await A.game('state');
      const now = await health();
      if (String(now) !== shown) { shown = String(now); log(`turn ${g.turn}: health ${shown}, own ${last}`); }
      assert(!g.outcome, `PLAY AGAIN: the match ended too early, in turn ${g.turn}, health ${shown}`);
      if (now[seat] === 0) return true;
      await castAtFeet();
      await pass(B);
      return false;
    }, 420_000);
    await until('a turn of somebody else', async () => {
      const g = await A.game('state');
      assert(!g.outcome, 'PLAY AGAIN: the match ended together with the player');
      return g.running && g.phase === 'Action';
    });
    await frames(A, 5);
    await shot(A, 'out');
    const before = await both();
    const out = await automatic('out');
    report.out = { turn: before[0].turn, ...line(out) };
    // The relay hands the bot to the other page as soon as this one's connection closes, and leaves it there.
    const drivers = (await both()).map((g) => g.bot_seats);
    assert.deepEqual(drivers.flat().sort(), before[0].bot_seats, 'one of the two pages drives each bot');
    report.out.bots_with = drivers[0].length ? 'the player who returned' : 'the other player';
    assert.equal(await hp(), 0);
    // Through the turns of the two who are left. A turn can take 25 seconds on a slow runner.
    const since = Date.now();
    let tracing = true;
    // Whose turn it is on each page and how fast each page plays, so that a long turn explains itself.
    const trace = (async () => {
      const was = new Map();
      while (tracing) {
        for (const [p, g] of [[A, await A.game('state')], [B, await B.game('state')]]) {
          const now = `turn ${g.turn} seat ${g.active_seat} ${g.phase} ${g.driver}`;
          const before = was.get(p.name);
          if (before?.now === now) continue;
          const t = Date.now();
          const speed = before ? `, before that ${g.tick - before.tick} ticks in ${secs(t - before.t)} s` : '';
          log(`${p.name}: ${now}, tick ${g.tick}, left ${g.ticks_left}, hashes ${g.hashes}${speed}`);
          was.set(p.name, { now, t, tick: g.tick });
        }
        await sleep(150);
      }
    })();
    trace.catch(() => {});
    await agree(Math.max(...before.map(at)) + 2, 150_000);
    tracing = false;
    report.out.two_turns_s = secs(Date.now() - since);
    await shot(A, 'out-goes-on');
  } else if (part === 'forever') {
    const [a] = await both();
    const loss = await pic.lose(A, null);
    await shot(A, 'gone-restoring');
    const texts = await pic.stays(A, loss, QUIET_MS);
    assert.match(texts[0], /^Restoring the picture/);
    assert.equal(texts.length, 2, 'the dialog changes once');
    assert.doesNotMatch(texts[1], /Restoring/);
    await shot(A, 'gone-for-good');
    report.forever = { dialog: texts, ...await manual(loss, a, 'gone') };
    await cast('gone-cast');
  } else {
    const first = await automatic('first');
    report.first = line(first);
    log(`case 1: ${JSON.stringify(report.first)}`);
    await cast('first-cast');
    if (part === 'recovery') {
      assert(Date.now() - first.loss.at < COOLDOWN_MS - QUIET_MS - 5_000, 'too slow to lose the picture twice within two minutes');
      const [a] = await both();
      const again = await pic.lose(A, RESTORE_AFTER_MS);
      assert.doesNotMatch(again.seen.text, /Restoring/, 'promises a reload that will not come');
      const texts = await pic.stays(A, again, QUIET_MS);
      assert.equal(texts.length, 1);
      await shot(A, 'second-dialog');
      report.second = { seconds_after_first: secs(again.at - first.loss.at), dialog: texts[0], ...await manual(again, a, 'second') };
      log(`case 3: ${JSON.stringify(report.second)}`);
      await cast('second-cast');
      if (!live) await ownTurn(first.loss.at);
    }
  }

  // In the player's own turn, with a spell chosen and the aim set, after the two minutes have passed.
  async function ownTurn(firstLoss) {
    await until('two minutes since the first loss', async () => Date.now() - firstLoss > COOLDOWN_MS + 2_000, 130_000);
    await turnOf(B, A, 0);
    await turnOf(A, B, 900);
    const look = async () => {
      const [g, s, o] = [await A.game('state'), await A.snap(), await A.game('observe', 'brief')];
      const value = (id) => s.nodes[id]?.value ?? s.nodes[id]?.label ?? null;
      const me = (o.artificers ?? []).find((w) => w.you || w.seat === human(g)[0] || w.id === g.active_wizard);
      return { turn: g.turn, mine: myTurn(g), left_s: g.ticks_left == null ? null : secs(g.ticks_left / 60 * 1000),
        spell: value('hud.selected_spell'), angle: value('hud.aim.angle'), power: value('hud.aim.power'), at: me?.pos ?? null };
    };
    const start = await look();
    const key = (type, code, vk, text) => send('Input.dispatchKeyEvent', { type, code, key: text, windowsVirtualKeyCode: vk, ...(type === 'keyDown' && { text }) }, A.sid);
    await key('keyDown', 'Digit3', 51, '3'); await key('keyUp', 'Digit3', 51, '3');
    await key('keyDown', 'KeyD', 68, 'd'); await sleep(500); await key('keyUp', 'KeyD', 68, 'd');
    if (!A.touch) await pointer(A, 'move', A.width * 0.4, A.height * 0.2);
    await frames(A, 8);
    await shot(A, 'own-turn-aimed');
    const before = await look();
    const r = await automatic('own-turn');
    const after = await look();
    report.own_turn = { ...line(r), start, before, after, same_turn: after.turn === before.turn && after.mine };
    log(`case 2: ${JSON.stringify(report.own_turn)}`);
    await cast('own-turn-cast');
  }

  // With a bot left in the match a surrender does not end it. The equal worlds after the cast are the proof there.
  if (part !== 'late' && part !== 'out' && !(part === 'host' && live)) {
    await A.act({ Key: 'Escape' });
    await A.click('btn.pause.forfeit');
    await A.click('btn.forfeit.confirm');
    const end = await until('the same result on both pages', async () => {
      const pair = await both();
      return pair.every((g) => g.outcome) && last(pair[0]) === last(pair[1]) && pair;
    }, 30_000);
    assert.deepEqual(end[0].outcome, end[1].outcome);
    assert.equal(end[1].reconnects, 0, 'the other page was never dropped');
    report.end = last(end[0]).split(':')[0];
  }
  const errors = consoleErrors.filter((e) => !ERRORS_OF_A_LOSS.test(e));
  report.expected_errors = consoleErrors.length - errors.length;
  assert.deepEqual(errors, []);
  console.log(`lost-picture: PASS ${JSON.stringify(report)}`);
  return 0;
}

/** Two tabs of one browser in a party: one plays a friend, the other watches it and loses its picture. */
export async function watchingTab({ host, player, tab, send, until, hit, phase, shot, frames, chargedShot, live, mouse, log, gaveUp, oneTab, back, races, pageUrl }) {
  const pic = pictures({ send, log, until: (what, check, ms) => until(what, check, ms) });
  const lobby = (s) => s.active_screen === 'screen.lobby_room';
  const players = [host, player];
  const all = (f) => Promise.all(players.map(f));
  const race = races && tabRaces({ player, host, tab, send, until, log, phase, pageUrl });
  const early = race && await race.stopped('early');
  phase('the friend plays one tab, the other tab stays out');
  await hit(host, 'station.hub.simulator');
  await hit(host, 'btn.title.quick_duel');
  await Promise.all([hit(tab, 'btn.party.follow_cancel'), hit(player, 'btn.party.follow_now', lobby)]);
  await until('two players', async () => (await all((p) => p.snap())).every((s) => lobby(s) && s.nodes['list.lobby.players']?.value?.startsWith('2/')));
  if (live) {
    await hit(host, 'select.lobby.play_style');
    const b = await until('Live Trial option', () => host.eval("window.__artificers_ui.options('select.lobby.play_style').find(o=>o.label==='Live Trial')?.rect"));
    for (const type of ['mouseMoved', 'mousePressed', 'mouseReleased']) { await mouse(host, type, b.x + b.w / 2, b.y + b.h / 2); await frames(host); }
    await until('Live Trial', async () => (await all((p) => p.snap())).every((s) => s.nodes['select.lobby.play_style']?.value === 'Live Trial'));
  }
  if (gaveUp) {
    // Somebody has to play on against the friend.
    await hit(host, 'btn.lobby.add_bot');
    await until('three seats', async () => (await all((p) => p.snap())).every((s) => s.nodes['list.lobby.players']?.value?.startsWith('3/')));
  }
  await all((p) => hit(p, 'btn.lobby.toggle_ready', (s) => s.nodes['btn.lobby.toggle_ready']?.selected));
  await hit(host, 'btn.lobby.start_match');
  await until('the match', async () => (await all((p) => p.game())).every((g) => g.running));
  const owns = (p) => p.eval("localStorage.getItem('artificers.seat.v1') !== null");
  await until('the seat in the shared storage', () => owns(tab));
  if (race) return race.run(early);
  if (oneTab || back) return otherTabs({ player, host, tab, send, until, hit, log, phase, shot, live, pageUrl, pic, back });
  phase('watch the other tab');
  await hit(tab, 'btn.party.watch');
  const watching = () => until('the tab watching', async () => {
    const g = await tab.game().catch(() => null);
    return g?.running && !g.catching_up && !g.your_seats?.length;
  }, 90_000);
  await watching();
  await frames(tab, 4);
  await shot(tab, 'lost-watching');
  const before = await all((p) => p.game());
  const kept = async (why) => {
    const now = await all((p) => p.game());
    assert(now.every((g, i) => g.running && !g.outcome && g.reconnects === before[i].reconnects), `${why}: a player was dropped ${JSON.stringify(now.map((g) => [g.running, g.reconnects]))}`);
    assert.deepEqual(now.map((g) => g.your_seats), before.map((g) => g.your_seats), why);
  };
  const plays = async (why) => {
    const p = live ? player : await until('a turn with time left', async () => {
      const g = await player.game();
      if (g.driver === 'human' && g.phase === 'Action' && g.ticks_left > 300) return player;
      const h = await host.game();
      if (h.driver === 'human' && h.phase === 'Action') await host.eval("window.__artificers_game.act({steps:['end_turn']})");
      return false;
    }, 90_000);
    const from = await all((q) => q.game());
    await chargedShot(p);
    await until(`${why}: the player's cast on both pages`, async () => (await all((q) => q.game())).every((g, i) => g.cast_seq > from[i].cast_seq), 20_000);
    const at = (g) => Number((live ? g.live_hash?.split(':')[0] : g.hashes) ?? 0);
    await until(`${why}: equal worlds`, async () => {
      const [a, b] = await all((q) => q.game());
      if (at(a) !== at(b) || at(a) <= at(from[0])) return false;
      assert.equal(live ? a.live_hash : a.hash, live ? b.live_hash : b.hash, 'different worlds');
      return true;
    }, 60_000);
  };
  if (gaveUp) {
    phase('the player gives up and looks on');
    await hit(player, 'btn.hud.pause');
    await hit(player, 'btn.pause.forfeit');
    await hit(player, 'btn.forfeit.confirm');
    await until('the note of giving up', () => player.eval("localStorage.getItem('artificers.seat.gave_up.v1') !== null"));
    await until('the summary', async () => (await player.snap()).open_modals.includes('modal.post_match'));
    await frames(player, 4);
    const raw = async (p, tag) => shot.raw(p, tag, (await p.send('Page.captureScreenshot', { format: 'png' })).data);
    await raw(player, 'gave-up-summary');
    const place = (await player.game()).your_seats;
    const inPlace = async (why) => {
      const g = await player.game();
      assert(g.running && g.reconnects === before[1].reconnects, `${why}: thrown out of the room`);
      assert.deepEqual(g.your_seats, place, why);
      assert.equal((await player.snap()).active_screen, 'screen.match_hud', why);
      assert(await owns(player), `${why}: the seat is no longer stored`);
    };
    phase('the watching tab loses its picture and is reloaded');
    const lost = await pic.lose(tab, RESTORE_AFTER_MS);
    await pic.stays(tab, lost, 3_000);
    await pic.press(tab);
    await pic.reloaded(tab, lost.doc);
    for (const end = Date.now() + 12_000; Date.now() < end; await sleep(300)) await inPlace('after Reload in the watching tab');
    await watching();
    await raw(tab, 'gave-up-tab-again');
    phase('the player who gave up loses the picture');
    const mine = await pic.lose(player, RESTORE_AFTER_MS);
    await pic.reloaded(player, mine.doc);
    await until('the own place again', async () => {
      const [g, s] = [await player.game().catch(() => null), await player.snap().catch(() => null)];
      return g?.running && !g.catching_up && s?.open_modals.includes('modal.post_match') && g;
    }, 90_000);
    assert.deepEqual((await player.game()).your_seats, place);
    await frames(player, 4);
    await raw(player, 'gave-up-back');
    await watching();
    console.log(`lost-picture: PASS ${JSON.stringify({ part: 'gave-up', mode: live ? 'live' : 'turns', size: `${tab.width}x${tab.height}` })}`);
    return;
  }
  phase('the watching tab loses its picture');
  const loss = await pic.lose(tab, RESTORE_AFTER_MS);
  const texts = await pic.stays(tab, loss, QUIET_MS, () => kept('while the dialog is open'));
  assert.equal(texts.length, 1);
  assert.doesNotMatch(texts[0], /Restoring|rejoin/i, 'the watching tab has no seat to rejoin');
  const { data } = await tab.send('Page.captureScreenshot', { format: 'png' });
  await shot.raw(tab, 'lost-dialog', data);
  await plays('dialog open');
  phase('press Reload in the watching tab');
  await pic.press(tab);
  await pic.reloaded(tab, loss.doc);
  for (const end = Date.now() + 15_000; Date.now() < end; await sleep(300)) await kept('after Reload in the watching tab');
  await watching();
  await frames(tab, 4);
  await shot(tab, 'lost-watching-again');
  await shot(player, 'lost-player-kept');
  await plays('after the reload');
  await kept('at the end');
  phase('now the playing tab loses its picture');
  assert(await owns(player), 'the seat is no longer stored: the playing tab could not come back');
  const mine = await pic.lose(player, RESTORE_AFTER_MS);
  await pic.reloaded(player, mine.doc);
  await until('the player back in the same seat', async () => {
    const [g, h] = await Promise.all([player.game().catch(() => null), host.game()]);
    if (!g?.running || g.catching_up) return false;
    assert.deepEqual(g.your_seats, before[1].your_seats);
    return live ? Math.abs(g.tick - h.tick) <= 45 : g.turn === h.turn && g.hashes === h.hashes;
  }, 90_000);
  await frames(player, 4);
  await shot(player, 'lost-player-back');
  before[1].reconnects = (await player.game()).reconnects;
  await plays('the player back');
  await kept('after the player came back');
  await watching();
  console.log(`lost-picture: PASS ${JSON.stringify({ part: 'watching', mode: live ? 'live' : 'turns', size: `${tab.width}x${tab.height}`, dialog: texts[0] })}`);
}

// When each page asked for a lock and when the browser answered.
const TIMES = `(() => {
  const request = globalThis.LockManager?.prototype.request;
  if (!request) return;
  const times = window.__lockTimes = [], now = () => Math.round(performance.now());
  LockManager.prototype.request = function (name, options, f) {
    const asked = now();
    return request.call(this, name, options, (lock) => { times.push([asked, now(), !!lock]); return f(lock); });
  };
})()`;

/** One tab plays. Others of the same browser load in every way there is, and the seat stays where it is. */
async function otherTabs({ player, host, tab, send, until, hit, log, phase, shot, live, pageUrl, pic, back }) {
  const report = { part: back || 'one-tab', mode: live ? 'live' : 'turns', size: `${tab.width}x${tab.height}` };
  const seat = (await player.game()).your_seats;
  let reconnects = (await player.game()).reconnects;
  await send('Page.addScriptToEvaluateOnNewDocument', { source: TIMES }, player.sid);
  const raw = async (p, tag) => shot.raw(p, tag, (await send('Page.captureScreenshot', { format: 'png' }, p.sid)).data);
  const loaded = (p, old) => until(`${p.name} loaded`, async () => {
    if (old && await pic.origin(p) === old) return false;
    return p.eval(`!!window.__artificers_ui?.view()?.synced && !document.getElementById('artificers-loading') && Math.round(performance.now())`).catch(() => false);
  }, 60_000);
  async function open(name, newWindow = false) {
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId: player.context, newWindow }, '');
    const { sessionId: sid } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
    const p = { ...tab, name, sid, targetId, eval: (e) => send('Runtime.evaluate', { expression: e, returnByValue: true, awaitPromise: true }, sid).then((r) => {
      if (r.exceptionDetails) throw new Error('page error');
      return r.result.value;
    }) };
    p.snap = () => p.eval('window.__artificers_ui.snapshot()');
    p.game = () => p.eval('window.__artificers_game.state()');
    await send('Page.enable', {}, sid);
    await send('Page.addScriptToEvaluateOnNewDocument', { source: TIMES }, sid);
    await send('Emulation.setDeviceMetricsOverride', { width: p.width, height: p.height, deviceScaleFactor: 1, mobile: p.touch }, sid);
    const url = new URL(pageUrl);
    if (p.touch) url.searchParams.set('layout', 'compact_touch');
    await send('Page.navigate', { url: url.href }, sid);
    return p;
  }
  // The newcomer is in the Lab and was told why, and the player never lost the connection.
  async function leftAlone(p, old, why) {
    const ms = await loaded(p, old);
    let told = false;
    for (const end = Date.now() + 5_000; Date.now() < end; await sleep(100)) {
      const s = await p.snap();
      assert.equal(s.active_screen, 'screen.title', `${why}: ${p.name} took the seat`);
      told ||= Object.values(s.nodes).some((n) => n.label === 'Room is open in another tab');
    }
    const g = await player.game();
    assert(g.running && g.reconnects === reconnects, `${why}: the player was thrown out ${g.reconnects - reconnects} times`);
    assert.deepEqual(g.your_seats, seat, why);
    // The word stands for a few seconds after the load.
    assert(told || why === 'after the hang', `${why}: nobody said where the room is`);
    report[why] = ms;
    log(`${why}: the seat stays, the Lab after ${ms} ms`);
  }
  async function reload(p, script) {
    const old = await pic.origin(p);
    const { identifier } = script ? await send('Page.addScriptToEvaluateOnNewDocument', { source: script }, p.sid) : {};
    await send('Page.reload', {}, p.sid);
    return { old, clean: () => identifier && send('Page.removeScriptToEvaluateOnNewDocument', { identifier }, p.sid) };
  }
  // Back in the match, in the same seat and in step with the other player.
  async function seated(p, why, old) {
    await loaded(p, old);
    await until(`${why}: the seat`, async () => {
      const [g, h] = [await p.game().catch(() => null), await host.game()];
      if (!g?.running || g.catching_up) return false;
      assert.deepEqual(g.your_seats, seat, why);
      return live ? Math.abs(g.tick - h.tick) <= 45 : g.turn === h.turn;
    }, 60_000);
    const [now, lock] = await p.eval('[Math.round(performance.now()), window.__lockTimes ?? null]');
    report[why] = now;
    log(`${why}: in step ${now} ms after the load began, lock asked and answered at ${JSON.stringify(lock)} ms`);
  }

  if (back) return wayBack();
  /** The Lab's line about the seat, with its one button, as a player and as the keyboard find it. */
  async function wayBack() {
    const LINE = 'panel.seat.open', BUTTON = 'btn.seat.return';
    const line = async (p) => { const s = await p.snap(); return s.active_screen === 'screen.title' && !!s.nodes[LINE]?.bounds?.w && !!s.nodes[BUTTON]?.bounds?.w; };
    const shows = (p, why) => until(`${p.name}: the line, ${why}`, () => line(p), 15_000);
    const gone = (p, why) => until(`${p.name}: no line, ${why}`, async () => !(await p.snap()).nodes[LINE], 15_000);
    const close = async (p) => send('Target.closeTarget', { targetId: p.targetId ?? (await send('Target.getTargetInfo', {}, p.sid)).targetInfo.targetId }, '');
    const size = (p, width, height) => send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: p.touch }, p.sid);
    // Not the walk's own press: these tabs are not among its pages.
    async function push(p, id) {
      const b = await until(`${p.name}: ${id}`, async () => { const n = (await p.snap()).nodes[id]; return n?.enabled && n.bounds?.w > 0 && n.bounds; }, 15_000);
      const x = Math.round(b.x + b.w / 2), y = Math.round(b.y + b.h / 2);
      if (p.touch) {
        await send('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{ x, y, id: 1, force: 1 }] }, p.sid);
        await send('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [] }, p.sid);
      } else for (const [type, buttons] of [['mouseMoved', 0], ['mousePressed', 1], ['mouseReleased', 0]]) {
        await send('Input.dispatchMouseEvent', { type, x, y, buttons, button: type === 'mouseMoved' ? 'none' : 'left', clickCount: type === 'mouseMoved' ? 0 : 1 }, p.sid);
        await sleep(150);
      }
    }
    const state = async (p) => { const [s, g] = [await p.snap().catch(() => null), await p.game().catch(() => null)]; return `${p.name} ${s?.active_screen} reconnects ${g?.reconnects}`; };
    async function picture(p, tag) {
      const own = [p.width, p.height];
      for (const [w, h] of p.touch ? [[568, 320], [667, 375], [844, 390]] : [[960, 540], [1280, 720]]) {
        await size(p, w, h);
        await sleep(1_000);
        await raw(p, `${tag}-${w}x${h}`);
      }
      await size(p, ...own);
      await sleep(1_000);
    }
    if (back === 'way-back-trouble') return trouble();
    /** A press that can't reach the room, and two presses at once. Each tab has its own window, so all of them draw. */
    async function trouble() {
      const next = await open('next', true);
      await leftAlone(next, null, 'a second tab');
      await shows(next, 'beside the tab that plays');
      phase('a tab without a connection asks for the seat');
      await next.eval(`void (window.__WebSocket = window.WebSocket, window.WebSocket = new Proxy(window.WebSocket, { construct: (ws) => Reflect.construct(ws, ['ws://127.0.0.1:59999/']) }))`);
      await push(next, BUTTON);
      await until('the word about the failure', async () => Object.values((await next.snap()).nodes).some((n) => n.label === "Couldn't get back in. Try again."), 60_000);
      await shows(next, 'after the failure');
      await seated(player, 'plays on');
      assert.equal((await player.game()).reconnects, reconnects, 'the player was thrown out');
      phase('the connection of the player drops for a moment');
      await player.eval('window.__roomSockets.at(-1).close()');
      await until('the player connected again', async () => {
        assert.equal((await player.snap()).active_screen, 'screen.match_hud', 'the player lost a running game');
        return (await player.game()).reconnects === reconnects + 1;
      }, 15_000);
      await sleep(3_000);
      await seated(player, 'after the drop');
      reconnects = (await player.game()).reconnects;
      const third = await open('third');
      await leftAlone(third, null, 'a third tab');
      await close(third);

      phase('two tabs ask at the same time');
      await next.eval('void (window.WebSocket = window.__WebSocket)');
      const all = [player, next, tab];
      let plays = player;
      for (const round of [1, 2, 3, 4]) {
        const two = all.filter((p) => p !== plays);
        for (const p of two) await shows(p, `round ${round}`);
        await Promise.all(two.map((p) => push(p, BUTTON)));
        const inside = async () => { const at = await Promise.all(all.map(async (p) => [p, (await p.snap()).active_screen === 'screen.match_hud'])); return at.filter(([, yes]) => yes).map(([p]) => p); };
        plays = await until(`round ${round}: one tab in the seat`, async () => {
          const now = await inside();
          if (now.length !== 1 || now[0] === plays) return false;
          await sleep(4_000);
          const then = await inside();
          return then.length === 1 && then[0] === now[0] && then[0];
        }, 40_000);
        await seated(plays, `round ${round}`);
        log(`round ${round}: ${(await Promise.all(all.map(state))).join(', ')}`);
      }
      console.log(`lost-picture: PASS ${JSON.stringify(report)}`);
    }
    phase('the tab that plays is replaced on purpose');
    await send('Page.bringToFront', {}, player.sid);
    assert(!(await player.snap()).nodes[LINE], 'the tab that plays has no such line');
    const next = await open('next');
    await leftAlone(next, null, 'a second tab');
    await shows(next, 'beside the tab that plays');
    await picture(next, 'way-back');
    await shows(tab, 'in the party');
    assert((await tab.snap()).nodes['btn.party.watch']?.bounds?.w, 'the party can still watch');
    await send('Page.bringToFront', {}, tab.sid);
    await sleep(500);
    await shot(tab, 'way-back-party');
    await send('Page.bringToFront', {}, next.sid);
    await push(next, BUTTON);
    await seated(next, 'played here').catch(async (e) => { log(`RACE: ${await state(next)}, ${await state(player)}`); throw e; });
    // It was behind the new one and drew nothing. In front again, it must not come back into the match.
    await send('Page.bringToFront', {}, player.sid);
    await until('the word in the tab that was replaced', async () => Object.values((await player.snap()).nodes).some((n) => n.label === 'Room is open in another tab'), 15_000);
    await shows(player, 'in the tab that was replaced');
    await sleep(5_000);
    await shows(player, 'still');
    await send('Page.bringToFront', {}, next.sid);
    await seated(next, 'kept');
    log(`kept: ${await state(next)}`);
    await seated(next, 'reloaded', (await reload(next)).old);

    phase('the tab that plays is closed while another one watches it');
    await send('Page.bringToFront', {}, tab.sid);
    await push(tab, 'btn.party.watch');
    await until('the watching tab', async () => (await tab.snap()).active_screen === 'screen.match_hud', 30_000);
    await close(next);
    await sleep(5_000);
    assert.equal((await tab.snap()).active_screen, 'screen.match_hud', 'the tab goes on watching');
    await push(tab, 'btn.hud.leave');
    await shows(tab, 'after watching');
    await raw(tab, 'way-back-after-watching');
    await push(tab, BUTTON);
    await seated(tab, 'played after watching');

    phase('with the keyboard, or a finger');
    await shows(player, 'beside the tab that plays now');
    await send('Page.bringToFront', {}, player.sid);
    if (player.touch) await push(player, BUTTON);
    else {
      const key = async (key, code) => { for (const type of ['keyDown', 'keyUp']) await send('Input.dispatchKeyEvent', { type, key, code: key, windowsVirtualKeyCode: code }, player.sid); await sleep(150); };
      for (let k = 0; (await player.eval('window.__artificers_ui.view().focus')) !== BUTTON; k++) {
        assert(k < 20, 'Tab does not reach the button');
        await key('Tab', 9);
      }
      await key('Enter', 13);
    }
    await seated(player, 'returned');
    // Both are in front here, each in its own window.
    await shows(tab, 'replaced in front');
    await sleep(5_000);
    await shows(tab, 'still out');
    await seated(player, 'kept in front');

    phase('the match ends');
    await shows(tab, 'before the end');
    await player.eval("window.__artificers_ui.act({ Key: 'Escape' })");
    await hit(player, 'btn.pause.forfeit');
    await hit(player, 'btn.forfeit.confirm');
    await gone(tab, 'after the end');

    phase('the room has gone');
    await player.eval(`localStorage.setItem('artificers.seat.v1', JSON.stringify({ room: 'ZZZZ22', token: '${'12'.repeat(16)}', origin: location.origin }))`);
    await send('Page.bringToFront', {}, tab.sid);
    await shows(tab, 'for a room that has gone');
    await push(tab, BUTTON);
    await until('the word about the end', async () => Object.values((await tab.snap()).nodes).some((n) => n.label === 'That game is over'), 30_000);
    await shot(tab, 'way-back-over');
    await gone(tab, 'after the word');
    assert.equal(await tab.eval("localStorage.getItem('artificers.seat.v1')"), null);
    console.log(`lost-picture: PASS ${JSON.stringify(report)}`);
  }

  phase('an idle tab in its own window is reloaded');
  await leftAlone(tab, (await reload(tab)).old, 'two windows');
  phase('a new tab in the same window, in front of the player');
  await send('Page.bringToFront', {}, player.sid);
  const next = await open('next');
  await loaded(next);
  report.player_was = await player.eval('document.visibilityState');
  await leftAlone(next, null, 'one window');
  await raw(next, 'one-tab-told');
  // Without the membership in the party, which is not what this is about.
  phase('a duplicated tab, with the session of the one that plays');
  const copied = await player.eval('JSON.stringify(Object.entries(sessionStorage))');
  await next.eval(`(() => { for (const [k, v] of ${copied}) if (!k.startsWith('artificers.party')) sessionStorage.setItem(k, v); })()`);
  await leftAlone(next, (await reload(next)).old, 'duplicated');
  phase('the playing tab hangs while another one loads');
  const hangs = player.eval('(() => { const end = Date.now() + 5000; while (Date.now() < end); })()');
  const hung = await reload(next);
  const ms = await loaded(next, hung.old);
  assert.equal((await next.snap()).active_screen, 'screen.title', 'took the seat of a tab that hangs');
  await hangs;
  report.hangs = ms;
  await leftAlone(next, null, 'after the hang');

  phase('the playing tab is reloaded and loses its picture');
  await send('Page.bringToFront', {}, player.sid);
  const WITHOUT = 'Object.defineProperty(Navigator.prototype, "locks", { get: () => undefined })';
  for (const k of ['', ' again']) {
    await seated(player, `player reloads${k}`, (await reload(player)).old);
    const bare = await reload(player, WITHOUT);
    await seated(player, `without Web Locks${k}`, bare.old);
    await bare.clean();
  }
  await seated(player, 'player reloads a third time', (await reload(player)).old);
  const gone = await pic.lose(player, RESTORE_AFTER_MS);
  await pic.reloaded(player, gone.doc);
  await seated(player, 'picture lost', gone.doc);
  report.picture_away_s = secs(Date.now() - gone.at);
  await raw(player, 'one-tab-player');

  phase('every tab is closed and the page opened anew');
  // Nobody moves the mouse in them any more.
  for (const p of [tab, player]) p.idle = true;
  // The storage of this kind of profile may go with its last tab, so an empty one stays.
  await send('Target.createTarget', { url: 'about:blank', browserContextId: player.context }, '');
  for (const p of [next, tab, player]) await send('Target.closeTarget', { targetId: p.targetId ?? (await send('Target.getTargetInfo', {}, p.sid)).targetInfo.targetId }, '');
  const reopened = await open('reopened');
  await loaded(reopened);
  await sleep(1_500);
  const found = await reopened.eval(`(async () => ({ screen: window.__artificers_ui.snapshot().active_screen, modals: window.__artificers_ui.snapshot().open_modals,
    stored: localStorage.getItem('artificers.seat.v1') !== null, keys: localStorage.length, times: window.__lockTimes,
    locks: (await navigator.locks.query()).held.length }))()`);
  log(`the page opened anew found ${JSON.stringify(found)}`);
  await seated(reopened, 'reopened');
  await raw(reopened, 'one-tab-reopened');
  console.log(`lost-picture: PASS ${JSON.stringify(report)}`);
}

/**
 * Every order of events in which the wrong tab once got the seat, or the right one did not. A page is stopped when its
 * scripts have run and its game is about to start, for as long as the case needs. All cases run, then the walk fails.
 */
function tabRaces({ player, host, tab, send, until, log, phase, pageUrl }) {
  const STOP = `(() => {
    const start = WebAssembly.instantiateStreaming;
    WebAssembly.instantiateStreaming = (...a) => {
      window.__stopped = true;
      return new Promise((go) => { window.__go = go; }).then(() => start.apply(WebAssembly, a));
    };
  })()`;
  const call = (sid) => async (expression) => {
    const r = await send('Runtime.evaluate', { expression, returnByValue: true, awaitPromise: true }, sid);
    if (r.exceptionDetails) throw new Error('page error');
    return r.result.value;
  };
  const go = (p) => p.eval('(window.__go(), true)');
  const atStop = (p) => until(`${p.name} stopped`, () => p.eval('!!window.__stopped').catch(() => false), 60_000);
  const loaded = (p) => until(`${p.name} loaded`, () => p.eval(
    "!!window.__artificers_ui?.view()?.synced && !document.getElementById('artificers-loading')").catch(() => false), 60_000);
  async function stopped(name, hash = '') {
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId: player.context, newWindow: true }, '');
    const { sessionId: sid } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
    const p = { name, sid, targetId, eval: call(sid) };
    opened.add(p);
    await send('Page.enable', {}, sid);
    await send('Emulation.setDeviceMetricsOverride', { width: 1280, height: 720, deviceScaleFactor: 1, mobile: false }, sid);
    await send('Page.addScriptToEvaluateOnNewDocument', { source: STOP }, sid);
    await send('Page.navigate', { url: new URL(pageUrl).href + hash }, sid);
    await atStop(p);
    return p;
  }
  const opened = new Set();
  const close = (p) => { opened.delete(p); return send('Target.closeTarget', { targetId: p.targetId }, '').catch(() => {}); };
  const holders = () => tab.eval("navigator.locks.query().then((q) => q.held.filter((l) => l.name.startsWith('artificers.seat.')).length)");
  // Somewhere else, and only then on: the cases are about what comes after the old page has gone.
  async function leave() {
    await send('Page.navigate', { url: 'about:blank' }, player.sid);
    const from = Date.now();
    while (await holders() && Date.now() - from < 5_000) await sleep(20);
    log(`the player left, and ${await holders()} page still holds the seat after ${Date.now() - from} ms`);
    return !await holders();
  }
  const enter = () => send('Page.navigate', { url: new URL(pageUrl).href }, player.sid);
  async function withScript(source, f) {
    const { identifier } = await send('Page.addScriptToEvaluateOnNewDocument', { source }, player.sid);
    try { await f(); } finally { await send('Page.removeScriptToEvaluateOnNewDocument', { identifier }, player.sid); }
  }
  const screen = (p) => p.eval('window.__artificers_ui.snapshot().active_screen');

  async function run(early) {
    const seat = (await player.game()).your_seats;
    const failures = [];
    await send('Page.addScriptToEvaluateOnNewDocument', { source: TIMES }, player.sid);
    const seated = async (why, ms = 25_000) => until(`${why}: the player in the seat`, async () => {
      const g = await player.game().catch(() => null);
      return g?.running && !g.catching_up && JSON.stringify(g.your_seats) === JSON.stringify(seat);
    }, ms);
    const alone = async (p, why) => {
      const { reconnects } = await player.game();
      await go(p);
      await loaded(p);
      for (const end = Date.now() + 4_000; Date.now() < end; await sleep(100)) {
        assert.equal(await screen(p), 'screen.title', `${why}: the other tab took the seat`);
        assert.equal((await player.game()).reconnects, reconnects, `${why}: the player was thrown out`);
      }
    };
    async function check(why, f) {
      phase(why);
      try {
        await f();
        log(`RACE pass: ${why}`);
      } catch (e) {
        failures.push(why);
        const found = await player.eval(`({ screen: window.__artificers_ui?.snapshot().active_screen, stored: localStorage.getItem('artificers.seat.v1') !== null,
          watched: sessionStorage.getItem('artificers.watch.room') !== null, p2p: location.hash.startsWith('#p2p'), locks: window.__lockTimes,
          told: Object.values(window.__artificers_ui?.snapshot().nodes ?? {}).some((n) => n.label === 'Room is open in another tab') })`).catch(() => null);
        log(`RACE FAIL: ${why}: ${e.message}; the player's page: ${JSON.stringify(found)}, ${await holders()} holds the seat`);
      }
      // For the next case, whatever became of this one: the player alone in the seat.
      for (const p of [...opened]) await close(p);
      await tab.eval('window.__free?.()');
      const g = await player.game().catch(() => null);
      if (!g?.running || failures.at(-1) === why) { await leave(); await sleep(1_500); await enter(); await seated('between two cases', 60_000); }
    }

    await check('the player joined while another tab loaded', async () => {
      await alone(early, 'joined');
    });
    const watched = ['a watching tab loads while the player reloads', '', "sessionStorage.setItem('artificers.watch.room', 'ABC234')"];
    // RACE_REPEAT=10 plays only this one, so often.
    const repeat = Number(process.env.RACE_REPEAT ?? 0);
    for (const [why, hash, before] of repeat ? Array(repeat).fill(watched) : [
      watched,
      ['a direct invitation loads while the player reloads', '#p2p=none', ''],
    ]) {
      await check(why, async () => {
        await leave();
        const other = await stopped('other', hash);
        try {
          if (before) {
            await other.eval(before);
            await send('Page.reload', {}, other.sid);
            await sleep(300);
            await atStop(other);
          }
          await enter();
          await seated(why);
        } finally { await close(other); }
      });
    }
    if (repeat) {
      console.log(`lost-picture: the watching case: ${repeat - failures.filter((w) => w === watched[0]).length} of ${repeat} pass`);
      assert.deepEqual(failures, []);
      return;
    }
    await check('the player goes to another address and comes back', async () => {
      assert(await leave(), 'the page that was left still holds the seat');
      await enter();
      await seated('came back');
    });
    await check('the old page needs three seconds to go', async () => {
      // The idle tab stands for it: it is next in line for the lock and lets go of it when told.
      const found = await tab.eval(`(async () => {
        const name = (await navigator.locks.query()).held.map((l) => l.name).find((n) => n.startsWith('artificers.seat.'));
        if (name) navigator.locks.request(name, () => new Promise((free) => { window.__free = free; }));
        return !!name;
      })()`);
      assert(found, 'the player holds no lock');
      await leave();
      await until('the lock with the old page', () => tab.eval('!!window.__free'));
      await withScript(STOP, async () => {
        await enter();
        await atStop(player);
        await sleep(3_000);
        await tab.eval('(window.__free(), true)');
        await go(player);
        await seated('slow to go');
      });
    });
    await check('an invitation to a party is opened beside the player', async () => {
      const code = (await host.snap()).nodes['badge.party.code']?.value ?? await host.eval("window.__artificers_ui.snapshot().nodes['readout.party.code']?.value")
        ?? inviteOf();
      assert(code, 'no party');
      const guest = await stopped('guest', `#p=${code}`);
      try {
        await go(guest);
        await acceptWelcome({ send, evaluate: (e, sid) => call(sid)(e), sid: guest.sid, party: 'returning' });
        await until('the guest in the party', () => guest.eval("window.__artificers_party?.in_party && window.__artificers_party.state === 'connected'"), 20_000);
      } finally { await close(guest); }
    });
    for (const [why, request] of [['never answer', 'new Promise(() => {})'], ['throw', "(() => { throw new Error('at once'); })()"]]) {
      await check(`Web Locks that ${why}`, () => withScript(`LockManager.prototype.request = function () { return ${request}; }`, async () => {
        await leave();
        await sleep(500);
        await enter();
        const from = Date.now();
        // A browser that never answers is given up after 150 frames, and a slow runner draws few.
        await seated(why, 90_000);
        log(`locks that ${why}: in the seat ${Date.now() - from} ms after the load began`);
      }));
    }
    console.log(`lost-picture: races: ${8 - failures.length} of 8 pass`);
    assert.deepEqual(failures, [], 'some orders of events give the seat to the wrong tab');
    console.log('lost-picture: PASS {"part":"tab-races"}');
  }
  let invite = null;
  const inviteOf = () => invite;
  return { stopped: async (name) => { invite = (await host.snap()).nodes['badge.party.code']?.value ?? null; return stopped(name); }, run };
}
