// Two-page relay e2e (Integration 2), run by `scripts/ui-walk.mjs --e2e` (which starts the relay
// and Chromium and passes its CDP helpers in). Two isolated browser contexts load the client from
// the relay's own origin:
//
//   host:  Create Room → lobby (Fly Relay badge) → ready → start
//   guest: Join Room by the host's code → ready
//   both:  play the match; the active local seat casts wand 1 at the nearest enemy through the
//          game bridge (window.__brimstroke_game, as an LLM would)
//   guest: its WebSocket is closed mid-match; the session must reconnect with its token and the
//          match must go on (state().reconnects === 1)
//   end:   the guest forfeits after a few turns (--full: play to the natural end); both pages
//          must report the same outcome and the same last confirmed turn hash.
//
// UI actions go through window.__brimstroke_ui.act (the browser walker covers real input).
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Keeps every WebSocket the page opens so the test can drop one (installed before page scripts).
const TRACK_WS = `(() => {
  const Orig = window.WebSocket;
  window.__sockets = [];
  window.WebSocket = class extends Orig {
    constructor(...a) { super(...a); window.__sockets.push(this); }
  };
})();`;

function diag(s) {
  const errs = Object.entries(s.nodes ?? {})
    .filter(([k]) => k.startsWith('err.'))
    .map(([k, n]) => `${k}=${JSON.stringify(n.error_text ?? n.label ?? '')}`);
  const toasts = Object.entries(s.nodes ?? {})
    .filter(([k]) => k.startsWith('toast.'))
    .map(([k, n]) => `${k}=${JSON.stringify(n.label ?? '')}`);
  const parts = [`screen=${s.active_screen}`, `modals=${JSON.stringify(s.open_modals)}`];
  if (errs.length) parts.push(`errs=[${errs.join(', ')}]`);
  if (toasts.length) parts.push(`toasts=[${toasts.join(', ')}]`);
  return parts.join(' ');
}

export async function runE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H }) {
  const full = process.argv.includes('--full');
  const overallSecs = Number(process.env.E2E_TIMEOUT_S ?? (full ? 600 : 180));
  const peerGraceMs = Number(process.env.E2E_PEER_GRACE_MS ?? 20_000);
  const t0 = Date.now();
  const deadline = t0 + overallSecs * 1000;
  const log = (m) => console.log(`[e2e ${((Date.now() - t0) / 1000).toFixed(1)}s] ${m}`);
  let timedOut = false;
  const contexts = [];

  function checkDeadline(phase) {
    if (timedOut || Date.now() >= deadline) {
      timedOut = true;
      throw new Error(`relay-e2e: overall timeout after ${overallSecs}s (during ${phase})`);
    }
  }

  async function body() {
    async function openPage(name) {
      checkDeadline(`openPage(${name})`);
      const { browserContextId } = await send('Target.createBrowserContext', {}, '');
      contexts.push(browserContextId);
      const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
      const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
      await send('Runtime.enable', {}, sessionId);
      await send('Page.enable', {}, sessionId);
      await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false }, sessionId);
      await send('Page.addScriptToEvaluateOnNewDocument', { source: TRACK_WS }, sessionId);
      await send('Page.navigate', { url: pageUrl }, sessionId);
      const p = {
        name,
        sid: sessionId,
        eval: (e) => evaluate(e, sessionId),
        ui: (m, a) => evaluate(`window.__brimstroke_ui.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
        game: (m, a) => evaluate(`window.__brimstroke_game.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
        act: (a) => p.ui('act', a),
        click: (id) => p.act({ Click: id }),
        type: (id, text) => p.act({ Type: { id, text } }),
        snap: () => p.ui('snapshot'),
        shot: async (tag) => {
          if (!shotDir) return;
          const { data } = await send('Page.captureScreenshot', { format: 'png' }, sessionId);
          await mkdir(shotDir, { recursive: true });
          await writeFile(join(shotDir, `${tag}.png`), Buffer.from(data, 'base64'));
        },
      };
      const w0 = Date.now();
      while (!(await p.eval('!!window.__brimstroke_ui && !!window.__brimstroke_game').catch(() => false))) {
        checkDeadline(`loading ${name}`);
        if (Date.now() - w0 > 180_000) throw new Error(`${name}: bridges never appeared`);
        await sleep(250);
      }
      await p.ui('cmd', { reset: { real: true } });
      return p;
    }

    async function until(p, what, secs, pred) {
      const w0 = Date.now();
      for (;;) {
        checkDeadline(`${p.name} waiting for ${what}`);
        const s = await p.snap();
        if (await pred(s)) return s;
        if (Date.now() - w0 > secs * 1000)
          throw new Error(`${p.name}: timed out waiting for ${what} (${diag(s)})`);
        await sleep(100);
      }
    }
    const val = (s, id) => s.nodes[id]?.value;

    // One turn of play for whichever local human seat is active: cast toward the nearest enemy.
    const planned = new Map();
    async function play(p) {
      const st = await p.game('state');
      if (st.running && st.driver === 'human' && st.phase === 'Action' && planned.get(p.name) !== st.turn) {
        planned.set(p.name, st.turn);
        const obs = await p.game('observe', 'brief');
        const rel = (obs.wizards ?? []).find((w) => w.rel && typeof w.rel === 'object');
        const bearing = rel?.rel?.bearing_deg ?? 0;
        const r = await p.game('act', { steps: [{ cast: { wand: 1, aim_deg: bearing + 8, power: 0.8, retreat: 'stay' } }] });
        if (r.error) log(`${p.name}: plan refused on turn ${st.turn}: ${r.error}`);
      }
      return st;
    }

    const host = await openPage('host');
    const guest = await openPage('guest');
    log('both pages up');

    // Host creates a relay room.
    await host.click('btn.title.create_room');
    await host.type('input.create.player_name', 'Morgana');
    await host.click('btn.create.confirm');
    let hs = await until(host, 'the created lobby', 20, (s) => {
      if (s.active_screen === 'screen.lobby_room') return true;
      const err = Object.keys(s.nodes ?? {}).find((k) => k.startsWith('err.create.'));
      if (err) throw new Error(`host: create room failed (${diag(s)})`);
      return false;
    });
    const code = val(hs, 'badge.lobby.room_code');
    const badge = val(hs, 'badge.lobby.transport');
    if (!/^[0-9A-Z]{6}$/.test(code ?? '')) throw new Error(`host: room code ${code}`);
    if (!/Fly Relay/.test(badge ?? '')) throw new Error(`host: transport badge ${badge}`);
    log(`host created room ${code} (${badge})`);

    // For Neon: the lobby with bots and an LLM Harness Slot showing its (masked) claim token.
    for (let i = 0; i < 3; i++) {
      await host.click('btn.lobby.add_bot');
      await until(host, `seat ${i + 1}`, 10, (s) => !!s.nodes[`btn.lobby.team.${i + 1}`]);
    }
    hs = await until(host, 'the claim token', 10, (s) => !!s.nodes['readout.lobby.llm_token.3']);
    if (!/^[0-9a-f]{32}$/.test(val(hs, 'readout.lobby.llm_token.3') ?? '')) throw new Error(`token ${val(hs, 'readout.lobby.llm_token.3')}`);
    await sleep(500);
    await host.shot('00-relay-lobby-llm-token');
    for (const i of [3, 2, 1]) {
      await host.click(`btn.lobby.kick.${i}`);
      await until(host, `kick ${i}`, 10, (s) => !s.nodes[`btn.lobby.team.${i}`]);
    }

    // Guest joins by code.
    await guest.click('btn.title.join_room');
    await guest.type('input.join.player_name', 'Hecate');
    await guest.type('input.join.room_code', code);
    await guest.click('btn.join.confirm');
    let gs = await until(guest, 'the joined lobby', 20, (s) => {
      if (s.active_screen === 'screen.lobby_room') return true;
      const err = Object.keys(s.nodes ?? {}).find((k) => k.startsWith('err.join.'));
      if (err) throw new Error(`guest: join room ${code} failed (${diag(s)})`);
      return false;
    });
    if (val(gs, 'badge.lobby.room_code') !== code) throw new Error(`guest: room code ${val(gs, 'badge.lobby.room_code')}`);
    if (gs.nodes['btn.lobby.start_match']) throw new Error('guest sees the start button');
    log(`guest joined (${val(gs, 'badge.lobby.transport')})`);
    // Verify seat token persisted in localStorage (never log the token itself).
    const storedOk = await guest.eval(
      `(() => {
        const raw = localStorage.getItem('brimstroke.seat.v1');
        if (!raw) return 'missing';
        const o = JSON.parse(raw);
        if (o.room !== ${JSON.stringify(code)}) return 'wrong room: ' + o.room;
        if (!/^[0-9a-f]{32}$/.test(o.token ?? '')) return 'bad token format';
        if (o.origin !== window.location.origin) return 'wrong origin: ' + o.origin;
        return 'ok';
      })()`,
    );
    if (storedOk !== 'ok') throw new Error(`guest: localStorage seat token check failed: ${storedOk}`);
    log('guest: relay seat token persisted in localStorage (brimstroke.seat.v1)');

    // Ready up and start.
    await guest.click('btn.lobby.toggle_ready');
    await until(host, "the guest's ready", 20, (s) => s.nodes['badge.lobby.ready.1']?.selected);
    await host.click('btn.lobby.toggle_ready');
    await until(host, 'start enabled', 20, (s) => s.nodes['btn.lobby.start_match']?.enabled);
    await host.shot('01-relay-lobby-host');
    await guest.shot('02-relay-lobby-guest');
    await host.click('btn.lobby.start_match');
    await until(host, 'the match', 20, (s) => s.active_screen === 'screen.match_hud');
    await until(guest, 'the match', 20, (s) => s.active_screen === 'screen.match_hud');
    log('match started on both pages');

    // Play; drop the guest's socket at turn 2, then reload the guest page mid-match at turn 4.
    let dropped = false;
    let reconnected = false;
    let reloaded = false;
    let forfeited = false;
    let shotMid = false;
    const over = new Set();
    let firstOverAt = null;
    while (over.size < 2) {
      checkDeadline('match loop');
      for (const p of [host, guest]) {
        if (over.has(p.name)) continue;
        const st = await play(p);
        const s = await p.snap();
        if (s.open_modals.includes('modal.post_match')) {
          over.add(p.name);
          firstOverAt ??= Date.now();
          log(`${p.name}: post-match (${val(s, 'readout.post.winner') ?? '?'})`);
          await p.shot(`05-post-match-${p.name}`);
          continue;
        }
        // If a player dropped back to title/lobby (e.g. lost its seat during a drain or room drop),
        // fail immediately instead of hanging until the overall timeout.
        if (s.active_screen !== 'screen.match_hud') {
          throw new Error(
            `${p.name}: lost its seat during the match (${diag(s)}, transport=${st.transport ?? '?'}, reconnects=${st.reconnects ?? 0})`,
          );
        }
        if (firstOverAt !== null && Date.now() - firstOverAt > peerGraceMs) {
          throw new Error(
            `match finished for ${[...over].join(', ')} but ${p.name} did not reach post-match within ${(peerGraceMs / 1000).toFixed(0)}s (${diag(s)}, transport=${st.transport ?? '?'}, running=${st.running})`,
          );
        }
        if (p === guest && !dropped && st.turn >= 2) {
          const n = await p.eval('(() => { const s = window.__sockets.filter((w) => w.readyState === 1); s.forEach((w) => w.close()); return s.length; })()');
          dropped = true;
          log(`guest: closed ${n} open socket(s) at turn ${st.turn}, tick ${st.tick}`);
        }
        if (p === guest && dropped && !reconnected) {
          const t = val(s, 'hud.net.transport') ?? '';
          if (/Reconnecting/.test(t)) {
            log('guest: HUD shows Reconnecting');
            await p.shot('03-relay-reconnecting');
          }
          if (st.reconnects >= 1) {
            reconnected = true;
            log(`guest: reconnected (transport ${st.transport}, HUD "${t}")`);
          }
        }
        if (p === guest && reconnected && !reloaded && st.turn >= 4) {
          const reloadTurn = st.turn;
          log(`guest: reloading page mid-match at turn ${reloadTurn}, tick ${st.tick}`);
          await guest.eval('window.__before_reload = true');
          await send('Page.reload', {}, guest.sid);
          const wReload = Date.now();
          // Wait for the reloaded document's bridges to appear (do NOT call cmd({reset})).
          while (
            !(await guest
              .eval('window.__before_reload !== true && !!window.__brimstroke_ui && !!window.__brimstroke_game')
              .catch(() => false))
          ) {
            checkDeadline('reloading guest');
            if (Date.now() - wReload > 60_000) throw new Error('guest: bridges never reappeared after reload');
            await sleep(150);
          }
          await until(guest, 'auto-rejoin screen.match_hud after reload', 20, (rs) => rs.active_screen === 'screen.match_hud');
          const wCatch = Date.now();
          for (;;) {
            checkDeadline('guest catching up after reload');
            const gst = await guest.game('state');
            if (gst.running && gst.turn >= reloadTurn) {
              log(`guest: auto-rejoined from localStorage and caught up to turn ${gst.turn} in ${Date.now() - wReload} ms`);
              break;
            }
            if (Date.now() - wCatch > 20_000) {
              throw new Error(`guest: did not catch up to turn ${reloadTurn} after reload (${JSON.stringify(gst)})`);
            }
            await sleep(100);
          }
          planned.delete('guest');
          reloaded = true;
          await guest.shot('04b-relay-reloaded-guest');
        }
        if (p === host && !shotMid && st.turn >= 3) {
          shotMid = true;
          await host.shot('04-relay-match-host');
        }
        if (!full && reconnected && reloaded && !forfeited && st.turn >= 6 && p === guest) {
          forfeited = true;
          log(`guest: forfeits at turn ${st.turn}`);
          await guest.act({ Key: 'Escape' });
          await guest.click('btn.pause.forfeit');
          await guest.click('btn.forfeit.confirm');
        }
      }
      await sleep(50);
    }
    if (!reconnected) throw new Error('the guest never reconnected');
    if (!reloaded) throw new Error('the guest never reloaded mid-match');
    const hostCleared = await host.eval("localStorage.getItem('brimstroke.seat.v1') === null");
    const guestCleared = await guest.eval("localStorage.getItem('brimstroke.seat.v1') === null");
    if (!hostCleared || !guestCleared) {
      throw new Error(`localStorage seat token not cleared after match end (hostCleared=${hostCleared}, guestCleared=${guestCleared})`);
    }
    log('both pages cleared localStorage seat token on match end');
    const [hEnd, gEnd] = [await host.game('state'), await guest.game('state')];
    const sum = (s) => JSON.stringify({ outcome: s.outcome, hash: s.hash, hashes: s.hashes, tick: s.tick, reconnects: s.reconnects });
    log(`host  ${sum(hEnd)}`);
    log(`guest ${sum(gEnd)}`);
    const same = JSON.stringify(hEnd.outcome) === JSON.stringify(gEnd.outcome) && hEnd.hash === gEnd.hash && hEnd.hashes === gEnd.hashes;
    const errors = consoleErrors.filter((e) => !/WebSocket|websocket/.test(e));
    console.log(`e2e: ${same ? 'PASS' : 'FAIL'}: same outcome and final confirmed turn hash after WS drop + page reload; console errors ${errors.length}`);
    for (const e of errors.slice(0, 10)) console.log(`  ${e}`);
    return same && hEnd.outcome && errors.length === 0 ? 0 : 1;
  }

  let timer;
  const watchdog = new Promise((_, reject) => {
    timer = setTimeout(() => {
      timedOut = true;
      reject(new Error(`relay-e2e: overall timeout after ${overallSecs}s`));
    }, overallSecs * 1000);
    timer.unref?.();
  });
  try {
    return await Promise.race([body(), watchdog]);
  } finally {
    clearTimeout(timer);
    for (const browserContextId of contexts) {
      await send('Target.disposeBrowserContext', { browserContextId }, '').catch(() => {});
    }
  }
}
