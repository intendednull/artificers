// Two-page relay e2e (Integration 2), run by `scripts/ui-walk.mjs --e2e` (which starts the relay
// and Chromium and passes its CDP helpers in). Two isolated browser contexts load the client from
// the relay's own origin:
//
//   host:  Create Room → lobby (Fly Relay badge) → ready → start
//   guest: Join Room by the host's code → ready
//   both:  play the match; the active local seat casts wand 1 at the nearest enemy through the
//          game bridge (window.__artificers_game, as an LLM would)
//   guest: its WebSocket is closed mid-match; the session must reconnect with its token and the
//          match must go on (state().reconnects === 1)
//   end:   the guest forfeits after a few turns (--full: play to the natural end); both pages
//          must report the same outcome and the same last confirmed turn hash.
//
// --live drops the guest while down. E2E_LIVE_AWAY_MS optionally holds the connection offline.
// Add E2E_LIVE_ONLINE=1 to signal a network return. Otherwise only normal retry timers run.
// A non-fallback placement must beat the original deadline on the same seat and life even if the
// match otherwise finishes in sync. Keeping the guest offline beyond that deadline should fail.
//
// E2E_DROP_BOTH=1 closes the host's connection in the same moment as the guest's, as Fly's proxy did
// on 2026-12-22, and keeps both offline for a second to show what the players see.
//
// Enter the Simulator with real clicks. Lobby and gameplay commands use the test bridge.
import { knockOutSelf, livePicker, PICKING, respawnWindow, verifyRejoinPick } from './live-pick.mjs';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { selectSharedArena, checkSharedArena } from './arena-e2e.mjs';
import { acceptWelcome, assertNoWelcome, browserClick } from './welcome-e2e.mjs';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

// Keeps every WebSocket the page opens so the test can drop one or block reconnects during a
// simulated mobile background-tab window (installed before page scripts).
const TRACK_WS = `(() => {
  const Orig = window.WebSocket;
  window.__sockets = [];
  window.__closes = [];
  window.__blockWs = false;
  window.WebSocket = class {
    constructor(...a) {
      if (!window.__blockWs) {
        const ws = new Orig(...a);
        window.__sockets.push(ws);
        const from = performance.now();
        ws.addEventListener('close', (e) => window.__closes.push(
          'code ' + e.code + ' "' + e.reason + '" clean=' + e.wasClean + ' after ' + ((performance.now() - from) / 1000).toFixed(1) + ' s'));
        return ws;
      }
      const et = new EventTarget();
      const fake = {
        readyState: 0,
        binaryType: 'arraybuffer',
        send() { throw new Error('blocked'); },
        close() { this.readyState = 3; },
        addEventListener: (...x) => et.addEventListener(...x),
        removeEventListener: (...x) => et.removeEventListener(...x),
        dispatchEvent: (e) => et.dispatchEvent(e),
      };
      setTimeout(() => {
        fake.readyState = 3;
        const ev = new CloseEvent('close', { code: 1006, wasClean: false });
        if (typeof fake.onclose === 'function') fake.onclose(ev);
        et.dispatchEvent(ev);
      }, 20);
      return fake;
    }
  };
  Object.assign(window.WebSocket, { CONNECTING: 0, OPEN: 1, CLOSING: 2, CLOSED: 3 });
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

export async function runE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H, live = false, arena, finalTide = false, ownBody = false, hiddenPage = false, newcomer = false, stallProxy = null, lostPicture, phone = false }) {
  // Live Trial (--live): no turns, a host-owned bot, one mid-match socket drop, natural end.
  const full = live || process.argv.includes('--full');
  const overallSecs = Number(process.env.E2E_TIMEOUT_S ?? (lostPicture === 'out' ? 840 : full || lostPicture ? 600 : 240));
  const awayMs = Number(process.env.E2E_AWAY_MS ?? 60_000);
  // Opt-in live backlog measurement. Keep the normal single-drop walk
  // unchanged. A guest in the log window can replay missed bundles.
  const liveAway = live ? Number(process.env.E2E_LIVE_AWAY_MS ?? 0) : 0;
  if (!Number.isSafeInteger(liveAway) || liveAway<0 || liveAway>60_000)
    throw Error('E2E_LIVE_AWAY_MS must be an integer from 0 to 60000');
  const dropBoth = process.env.E2E_DROP_BOTH === '1';
  if (dropBoth && liveAway) throw Error('E2E_DROP_BOTH keeps its own second offline: leave E2E_LIVE_AWAY_MS unset');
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
      const mobile = (finalTide || phone) && name === 'guest';
      const [width, height] = finalTide && mobile ? [800, 360] : phone && !mobile ? [1280, 720] : [W, H];
      const url = new URL(pageUrl);
      if (stallProxy && name === 'guest') url.port = stallProxy.port;
      if (phone && !mobile) url.searchParams.delete('layout');
      if (mobile) {
        url.searchParams.set('layout','compact_touch');
        await send('Emulation.setTouchEmulationEnabled',{enabled:true,maxTouchPoints:5},sessionId);
      }
      await send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile }, sessionId);
      await send('Page.addScriptToEvaluateOnNewDocument', { source: TRACK_WS }, sessionId);
      if (ownBody && name === 'guest') {
        const { recorderSource } = await import('./own-body-walk.mjs');
        await send('Page.addScriptToEvaluateOnNewDocument', { source: recorderSource }, sessionId);
      }
      await send('Page.navigate', { url: url.href }, sessionId);
      const p = {
        name, width, height, touch: mobile,
        sid: sessionId,
        eval: (e) => evaluate(e, sessionId),
        ui: (m, a) => evaluate(`window.__artificers_ui.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
        game: (m, a) => evaluate(`window.__artificers_game.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
        act: (a) => p.ui('act', a),
        click: (id) => p.act({ Click: id }),
        clickReal: browserClick({ send, evaluate, sid: sessionId, mobile }),
        type: (id, text) => p.act({ Type: { id, text } }),
        snap: () => p.ui('snapshot'),
        shot: async (tag) => {
          if (!shotDir || (finalTide && !tag.startsWith('tide-'))) return;
          const { data } = await send('Page.captureScreenshot', { format: 'png' }, sessionId);
          await mkdir(shotDir, { recursive: true });
          await writeFile(join(shotDir, `${tag}.png`), Buffer.from(data, 'base64'));
        },
      };
      const w0 = Date.now();
      while (!(await p.eval('!!window.__artificers_ui && !document.getElementById("artificers-loading") && !!window.__artificers_game').catch(() => false))) {
        checkDeadline(`loading ${name}`);
        if (Date.now() - w0 > 180_000) throw new Error(`${name}: bridges never appeared`);
        await sleep(250);
      }
      await acceptWelcome({ send, evaluate, sid:sessionId, mobile, beforeChoice: async () => {
        if (await p.eval('window.__sockets.length')) throw Error('Relay opened before choosing a name');
      } });
      await p.ui('cmd', {reset: {real: true, ...(mobile ? {layout:'compact_touch'} : {})}});
      if (finalTide && mobile) await p.ui('cmd',{safe_area:{top:0,right:44,bottom:16,left:44}});
      await assertNoWelcome({send, evaluate, sid:sessionId, mobile});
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

    // One turn of play for whichever local human seat is active: cast toward the nearest enemy
    // (or pass while the opponent is intentionally hidden so the match stays alive for 60 s).
    const planned = new Map();
    async function play(p, passOnly = false) {
      const st = await p.game('state');
      if (st.running && st.driver === 'human' && st.phase === 'Action' && planned.get(p.name) !== st.turn) {
        planned.set(p.name, st.turn);
        if (passOnly) {
          const r = await p.game('act', { steps: ['end_turn'] });
          if (r.error) log(`${p.name}: pass refused on turn ${st.turn}: ${r.error}`);
          return st;
        }
        const obs = await p.game('observe', 'brief');
        const rel = (obs.artificers ?? []).find((w) => w.rel && typeof w.rel === 'object');
        const bearing = rel?.rel?.bearing_deg ?? 0;
        const r = await p.game('act', { steps: [{ cast: { slot: 1, aim_deg: bearing + 8, power: 0.8, retreat: 'stay' } }] });
        if (r.error) log(`${p.name}: plan refused on turn ${st.turn}: ${r.error}`);
      }
      return st;
    }

    async function clickDom(p, selector) {
      const pt = await p.eval(`(() => {
        const el = document.querySelector(${JSON.stringify(selector)});
        if (!el) return null;
        const r = el.getBoundingClientRect();
        return { x: r.left + r.width / 2, y: r.top + r.height / 2, w: r.width, h: r.height };
      })()`);
      if (!pt || pt.w <= 0 || pt.h <= 0) {
        throw new Error(`${p.name}: DOM element ${selector} not visible for click`);
      }
      await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x: pt.x, y: pt.y }, p.sid);
      await send('Input.dispatchMouseEvent', { type: 'mousePressed', x: pt.x, y: pt.y, button: 'left', clickCount: 1 }, p.sid);
      await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x: pt.x, y: pt.y, button: 'left', clickCount: 1 }, p.sid);
    }

    if (process.env.HOST_AWAY) {
      const { walkHostAway } = await import('./host-away-walk.mjs');
      return walkHostAway({ what: process.env.HOST_AWAY, openPage, until, send, checkDeadline, log });
    }
    const host = await openPage('host');
    const guest = await openPage('guest');
    log('both pages up');

    // Host creates a relay room.
    await host.clickReal('station.hub.simulator');
    await host.clickReal('btn.title.create_room');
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
    if (!/^[0-9A-Z]{6}$/.test(code ?? '')) throw new Error('host: invalid room code');
    if (!/Fly Relay/.test(badge ?? '')) throw new Error(`host: transport badge ${badge}`);
    log(`host created a room (${badge})`);

    if (finalTide) {
      const {enableReducedFlash} = await import('./final-tide.mjs');
      await enableReducedFlash(guest, until);
    } else if (!ownBody && !newcomer && !stallProxy && !lostPicture) {
      // For Neon: the lobby with bots and an LLM Harness Slot showing its (masked) claim token.
      for (let i = 0; i < 3; i++) {
        await host.click('btn.lobby.add_bot');
        await until(host, `seat ${i + 1}`, 10, (s) => !!s.nodes[`btn.lobby.team.${i + 1}`]);
      }
      hs = await until(host, 'the claim token', 10, (s) => !!s.nodes['readout.lobby.llm_token.3']);
      if (!/^[0-9a-f]{32}$/.test(val(hs, 'readout.lobby.llm_token.3') ?? '')) throw new Error('Invalid harness slot claim');
      await sleep(500);
      await host.shot('00-relay-lobby-llm-token');
      for (const i of [3, 2, 1]) {
        await host.click(`btn.lobby.kick.${i}`);
        await until(host, `kick ${i}`, 10, (s) => !s.nodes[`btn.lobby.team.${i}`]);
      }
    }

    // Guest joins by code.
    await guest.clickReal('station.hub.simulator');
    await guest.clickReal('btn.title.join_room');
    await guest.type('input.join.player_name', 'Hecate');
    await guest.type('input.join.room_code', code);
    await guest.click('btn.join.confirm');
    let gs = await until(guest, 'the joined lobby', 20, (s) => {
      if (s.active_screen === 'screen.lobby_room') return true;
      const err = Object.keys(s.nodes ?? {}).find((k) => k.startsWith('err.join.'));
      if (err) throw new Error(`guest: join failed (${diag(s)})`);
      return false;
    });
    if (val(gs, 'badge.lobby.room_code') !== code) throw new Error('guest: joined an unexpected room');
    if (gs.nodes['btn.lobby.start_match']) throw new Error('guest sees the start button');
    log(`guest joined (${val(gs, 'badge.lobby.transport')})`);
    // Verify seat token persisted in localStorage (never log the token itself).
    const storedOk = await guest.eval(
      `(() => {
        const raw = localStorage.getItem('artificers.seat.v1');
        if (!raw) return 'missing';
        const o = JSON.parse(raw);
        if (o.room !== ${JSON.stringify(code)}) return 'wrong room: ' + o.room;
        if (!/^[0-9a-f]{32}$/.test(o.token ?? '')) return 'bad token format';
        if (o.origin !== window.location.origin) return 'wrong origin: ' + o.origin;
        return 'ok';
      })()`,
    );
    if (storedOk !== 'ok') throw new Error(`guest: localStorage seat token check failed: ${storedOk}`);
    log('guest: relay seat token persisted in localStorage (artificers.seat.v1)');

    if (arena) await selectSharedArena({host, guest, until, arena});
    // The finale would end the match under a walk that takes its time.
    const noSuddenDeath = async () => {
      for (const p of [host, guest]) await p.click('btn.lobby.toggle_rules');
      await host.act({ Select: { id: 'select.lobby.sudden_death', option: 'Off' } });
      await until(guest, 'Sudden Death off', 10, (s) => val(s, 'select.lobby.sudden_death') === 'Off');
      for (const p of [host, guest]) await p.click('btn.lobby.toggle_rules');
    };
    if (live) {
      await host.act({ Select: { id: 'select.lobby.play_style', option: 'Live Trial' } });
      await until(guest, 'synced play style', 10, (s) => val(s, 'select.lobby.play_style') === 'Live Trial');
      if (lostPicture) await noSuddenDeath();
      // Only the part about the page that drives a bot has one: nobody else disturbs the measurements.
      if (!finalTide && !ownBody && (!lostPicture || lostPicture === 'host')) {
        await host.click('btn.lobby.add_bot');
        await until(guest, 'bot seat', 10, (s) => !!s.nodes['btn.lobby.team.2']);
      }
    }
    if (lostPicture === 'out') {
      await noSuddenDeath();
      // Two, as the first knocks itself out now and then, and the match has to outlive the player.
      for (const seat of [2, 3]) {
        await host.click('btn.lobby.add_bot');
        await until(guest, `bot seat ${seat}`, 10, (s) => !!s.nodes[`btn.lobby.team.${seat}`]);
      }
    }
    if (process.env.STORM_WALK === '1') {
      for (const p of [host, guest]) await p.click('btn.lobby.toggle_rules');
      await host.act({Select: {id: 'select.lobby.sudden_death', option: 'Alchemical Storm'}});
      await until(guest, 'storm chosen', 10, s => val(s, 'select.lobby.sudden_death') === 'Alchemical Storm');
      for (const p of [host, guest]) await p.click('btn.lobby.toggle_rules');
    }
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
    if (arena) {
      await checkSharedArena({host, guest, arena});
      log('both peers previewed and started on '+arena);
    }
    log('match started on both pages');
    if (finalTide) {
      const {watchFinalTide} = await import('./final-tide.mjs');
      return watchFinalTide({host, guest, checkDeadline, consoleErrors, send, shotDir, log});
    }
    if (ownBody) {
      if (hiddenPage) {
        const { walkHiddenPage } = await import('./hidden-page-walk.mjs');
        return walkHiddenPage({ host, guest, send, shotDir, consoleErrors, checkDeadline, log });
      }
      const { walkOwnBody } = await import('./own-body-walk.mjs');
      return walkOwnBody({ host, guest, send, shotDir, consoleErrors, checkDeadline, log });
    }
    if (newcomer) {
      const { walkNewcomer } = await import('./newcomer-walk.mjs');
      return walkNewcomer({ host, guest, openPage, until, play, code, live, consoleErrors, log });
    }
    if (lostPicture) {
      const { walkLostPicture } = await import('./lost-picture-walk.mjs');
      return walkLostPicture({ host, guest, send, shotDir, live, part: lostPicture, consoleErrors, checkDeadline, log });
    }
    if (stallProxy) {
      const { walkStall } = await import('./stall-walk.mjs');
      return walkStall({ host, guest, proxy: stallProxy, checkDeadline, consoleErrors, log });
    }
    // Frame rate per page over the match, to tell CPU starvation from the network path.
    const frames0 = await Promise.all([host, guest].map(async (p) => [(await p.ui('view')).frame, Date.now()]));

    // Play:
    //  1. Turn 2: brief guest socket drop → reconnects (reconnects >= 1).
    //  2. Turn 3: guest hidden for 60 s (socket closed + reconnects blocked) → forfeits turns
    //     at leave_grace_ms (10 s) and on subsequent turns, keeps seat (< 120 s away_grace_ms),
    //     and resumes immediately on visibilitychange -> visible.
    //  3. After guest resumes and plays a turn: WebGL context loss mid-match on guest →
    //     DOM overlay `overlay.shell.context_lost` → real click on reload button → auto-rejoin
    //     from CLIP's `artificers.seat.v1` and catch up.
    //  4. Match finishes with identical outcome and final confirmed turn hash on both pages.
    let dropped = false;
    let reconnected = false;
    let backlog = null;
    // The away-grace and context-loss stages are keyed on turns; Live Trial covers the drop.
    let awayDone = live;
    let guestPlayedAfterAway = false;
    let ctxReloaded = live;
    let ctxReloadTurn = 0;
    let forfeited = false;
    let shotMid = false;
    const over = new Set();
    let firstOverAt = null;
    // Live Trial: both idle humans drop in by clicking when knocked out. The guest's socket is
    // dropped during its first knockout, so it rejoins and then picks inside the same window.
    const picker = livePicker(log, send);
    let droppedAt = null;
    let rejoinWindow = null;
    let rejoinPlacement = null;
    let hostTick = 0;
    while (over.size < 2) {
      checkDeadline('match loop');
      for (const p of [host, guest]) {
        if (over.has(p.name)) continue;
        // Live humans use real clicks. Sample the camera, countdown and HUD
        // together, since a rejoining guest can catch up by hundreds of ticks
        // between two round trips to the browser.
        const [st, s] = live
          ? await p.eval('[window.__artificers_game.state(), window.__artificers_ui.snapshot()]')
          : [await play(p), await p.snap()];
        for (const why of await p.eval('window.__closes.splice(0)')) log(`${p.name}: connection closed: ${why}`);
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
        if (live && p === host) hostTick = st.tick;
        // Wait until the guest is standing so a bot-caused pick finishes first and
        // `knockOutSelf` always opens a full 10 s window before closing the socket.
        const dropNow = p === guest && !dropped &&
          (live ? st.tick >= 600 && !st.respawn?.down && st.respawn?.alive : st.turn >= 2);
        if (live && p === guest && dropped && !reconnected && st.reconnects >= 1) {
          reconnected = true;
          log(`guest: reconnected at tick ${st.tick} (transport ${st.transport})`);
        }
        if (live && !dropNow && (p !== guest || !dropped || reconnected)) {
          const rejoin = p === guest && dropped && !rejoinPlacement;
          await picker.step(p, s, st, rejoin ? 'after rejoin' : '');
          if (rejoin) {
            log(`guest: verifying pick at tick ${st.tick}, down=${st.respawn?.down}, open=${st.respawn?.open}, catchup=${st.catching_up}, syncing=${st.respawn?.syncing}, prompt=${PICKING.test(val(s, "hud.banner.turn") ?? "")}, spots=${st.respawn?.spots?.length}, sent=${st.respawn?.sent?.count}, cell=${st.respawn?.sent?.cell}, host=${hostTick}, echo=${st.respawn?.input_delay_ms}`);
            const clicked = picker.picks.find(k => k.label === 'after rejoin' && k.page === guest.name);
            rejoinPlacement = verifyRejoinPick(rejoinWindow, st, clicked);
            if (rejoinPlacement)
              log(`confirmed guest pick at tick ${rejoinPlacement.tick}, original fallback due at ${rejoinWindow.end}, seat ${rejoinWindow.seat}, ${rejoinWindow.lives} lives`);
          }
        }
        // Live Trial: the guest knocks itself out (seconds, not minutes of waiting for the bot)
        // and loses its socket during the 2 s knockout beat, then must rejoin and pick.
        if (dropNow) {
          if (live && !st.respawn?.down) await knockOutSelf(guest, send, log);
          // Read the actual clock in the same browser task as the drop.
          // Several CDP round trips can consume the whole knockout beat.
          const offline = liveAway || dropBoth;
          const hostDrop = dropBoth && host.eval(`(() => {
            window.__blockWs = true;
            const sockets = window.__sockets.filter(w => w.readyState === 1);
            sockets.forEach(w => w.close());
            return sockets.length;
          })()`);
          const {n, before} = await p.eval(`(() => {
            const before = ${live} ? window.__artificers_game.state() : null;
            if (${offline}) window.__blockWs = true;
            const sockets = window.__sockets.filter(w => w.readyState === 1);
            sockets.forEach(w => w.close());
            return {n:sockets.length, before};
          })()`);
          if (!n || (dropBoth && !(await hostDrop))) throw Error('No live socket to close');
          if (dropBoth) {
            const both = [host, guest];
            const from = Date.now();
            await sleep(500);
            for (const q of both) {
              const qs = await q.snap();
              log(`${q.name}: while offline the HUD says "${val(qs, 'hud.net.transport')}", banner "${val(qs, 'hud.banner.turn')}", ${diag(qs)}`);
              await q.shot(`03-both-offline-${q.name}`);
            }
            await sleep(Math.max(0, 1_000 - (Date.now() - from)));
            await Promise.all(both.map((q) => q.eval('window.__blockWs = false')));
            const up = Date.now();
            for (const q of both) await until(q, 'the reconnect after both dropped', 10, async () => (await q.game('state')).reconnects >= 1);
            const seats = await Promise.all(both.map((q) => q.game('state')));
            log(`both back ${Date.now() - up} ms after the network, ${seats.map((x, i) => `${both[i].name} seats ${JSON.stringify(x.your_seats)} bots ${JSON.stringify(x.bot_seats)}`).join(', ')}`);
            await sleep(500);
            for (const q of both) await q.shot(`03-both-back-${q.name}`);
          }
          if (live) {
            rejoinWindow = respawnWindow(before);
            droppedAt = rejoinWindow.start;
            log(`guest: original fallback due at tick ${rejoinWindow.end}`);
          }
          dropped = true;
          log(`guest: closed ${n} open socket(s) at turn ${st.turn}, tick ${droppedAt ?? st.tick}`);
          if (liveAway) {
            const start=Date.now();
            await sleep(liveAway);
            const [head,tail]=await Promise.all([host.game('state'),guest.game('state')]);
            if (!n || head.tick<=tail.tick) throw Error('The simulated outage did not produce a backlog');
            backlog={start:Date.now(),target:head.tick,away:Date.now()-start,gap:head.tick-tail.tick};
            if (process.env.E2E_LIVE_ONLINE === '1') {
              await p.eval("(() => { window.__blockWs = false; window.dispatchEvent(new Event('online')); })()");
              log('guest: visible network returned');
            } else {
              await p.eval('window.__blockWs = false');
            }
          }
        }
        if (!live && p === guest && dropped && !reconnected) {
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
        if (p===guest && reconnected && backlog && !st.catching_up && st.tick>=backlog.target) {
          log(`live recovery: ${backlog.away}ms blocked, ${backlog.gap} ticks behind, ${Date.now()-backlog.start}ms to recover through tick ${backlog.target} including reconnect`);
          backlog=null;
        }
        // 60 s hidden-tab away test: close guest socket, block reconnects for 60 s, verify
        // host advances through guest's forfeited turns while guest keeps its seat & resumes.
        if (p === guest && reconnected && !awayDone && st.turn >= 3) {
          const reconnectsBefore = st.reconnects;
          const hStart = await host.game('state');
          const turnBefore = hStart.turn;
          await guest.eval(
            '(() => { window.__blockWs = true; window.__sockets.filter((w) => w.readyState <= 1).forEach((w) => w.close()); })()',
          );
          log(`guest: simulated hidden tab for ${(awayMs / 1000).toFixed(0)}s at turn ${turnBefore}`);
          const awayStart = Date.now();
          let lastHostTurn = turnBefore;
          while (Date.now() - awayStart < awayMs) {
            checkDeadline('guest 60s away window');
            const hst = await play(host, true);
            const hs2 = await host.snap();
            if (hs2.open_modals.includes('modal.post_match')) {
              throw new Error(`host finished prematurely during guest 60s away window (turn ${hst.turn})`);
            }
            if (hs2.active_screen !== 'screen.match_hud') {
              throw new Error(`host left match during guest away window (${diag(hs2)})`);
            }
            if (hst.turn > lastHostTurn) {
              lastHostTurn = hst.turn;
              log(`host: advanced to turn ${lastHostTurn} while guest away (${((Date.now() - awayStart) / 1000).toFixed(1)}s)`);
            }
            const gs2 = await guest.snap();
            if (gs2.active_screen !== 'screen.match_hud') {
              throw new Error(`guest gave up or lost seat during ${(awayMs / 1000).toFixed(0)}s away window (${diag(gs2)})`);
            }
            await sleep(100);
          }
          if (lastHostTurn < turnBefore + 2) {
            throw new Error(`expected host to advance >= 2 turns during guest 60s away (start=${turnBefore}, end=${lastHostTurn})`);
          }
          // Tab returns to foreground (`visibilitychange -> visible`): unblock WS & retry at once.
          const resumeT0 = Date.now();
          await guest.eval("(() => { window.__blockWs = false; document.dispatchEvent(new Event('visibilitychange')); })()");
          let resumedSt = null;
          while (Date.now() - resumeT0 < 20_000) {
            checkDeadline('guest resuming after 60s away');
            await play(host, true);
            const gst = await guest.game('state');
            const gs2 = await guest.snap();
            if (gs2.active_screen !== 'screen.match_hud') {
              throw new Error(`guest lost seat on resume (${diag(gs2)})`);
            }
            if (gst.reconnects > reconnectsBefore && gst.turn >= lastHostTurn) {
              resumedSt = gst;
              break;
            }
            await sleep(100);
          }
          if (!resumedSt) {
            const gst = await guest.game('state');
            throw new Error(`guest did not reconnect and catch up after 60s away (${JSON.stringify(gst)})`);
          }
          log(`guest: resumed after ${(awayMs / 1000).toFixed(0)}s away in ${Date.now() - resumeT0}ms (turn ${resumedSt.turn}, reconnects ${resumedSt.reconnects})`);
          planned.delete('guest');
          awayDone = true;
          continue;
        }
        if (p === guest && awayDone && !guestPlayedAfterAway && st.driver === 'human' && st.phase === 'Action') {
          guestPlayedAfterAway = true;
          log(`guest: actively playing turn ${st.turn} after 60s away`);
        }
        // WebGL context loss mid-match on guest: verify DOM overlay, click Reload & Rejoin,
        // auto-rejoin from CLIP's localStorage seat token, and catch up.
        if (p === guest && awayDone && guestPlayedAfterAway && !ctxReloaded && st.phase === 'Action') {
          ctxReloadTurn = st.turn;
          log(`guest: triggering WebGL context loss mid-match at turn ${ctxReloadTurn}, tick ${st.tick}`);
          const lostOk = await guest.eval(`(() => {
            const c = document.getElementById('artificers');
            const gl = c && c.getContext('webgl2');
            const ext = gl && gl.getExtension('WEBGL_lose_context');
            if (!ext) return false;
            ext.loseContext();
            return true;
          })()`);
          if (!lostOk) throw new Error('guest: WEBGL_lose_context extension unavailable');
          // Wait for DOM overlay `data-qa="overlay.shell.context_lost"` to appear.
          const wOv = Date.now();
          let ovInfo = null;
          while (Date.now() - wOv < 5_000) {
            ovInfo = await guest.eval(`(() => {
              const el = document.querySelector('[data-qa="overlay.shell.context_lost"]');
              if (!el || getComputedStyle(el).display === 'none') return null;
              const btn = el.querySelector('[data-qa="btn.shell.context_lost.reload"]');
              const warn = el.querySelector('.ar-ctx-warn');
              return {
                btnText: btn ? btn.textContent : '',
                warnVisible: warn ? getComputedStyle(warn).display !== 'none' : false,
                bodyText: el.textContent || '',
              };
            })()`);
            if (ovInfo) break;
            await sleep(50);
          }
          if (!ovInfo) throw new Error('guest: overlay.shell.context_lost never appeared after loseContext()');
          if (ovInfo.warnVisible) {
            throw new Error(`guest: relay context-lost overlay unexpectedly showed local/P2P warning (${JSON.stringify(ovInfo)})`);
          }
          log(`guest: context-lost overlay visible (button="${ovInfo.btnText}")`);
          await guest.shot('04a-context-lost-relay');
          // Keep the real localStorage seat, but make the display name unreadable.
          // A reconnect must never stop for onboarding during an active match.
          await send('Page.addScriptToEvaluateOnNewDocument', {
            source: 'Object.defineProperty(window,"indexedDB",{get(){throw Error("Storage disabled for test")}})',
          }, guest.sid);
          await guest.eval('window.__before_reload = true');
          await clickDom(guest, '[data-qa="btn.shell.context_lost.reload"]');
          const wReload = Date.now();
          // Wait for the reloaded document's bridges to appear (do NOT call cmd({reset})).
          while (
            !(await guest
              .eval('window.__before_reload !== true && !!window.__artificers_ui && !document.getElementById("artificers-loading") && !!window.__artificers_game')
              .catch(() => false))
          ) {
            checkDeadline('reloading guest after context loss');
            if (Date.now() - wReload > 60_000) throw new Error('guest: bridges never reappeared after overlay reload');
            await sleep(150);
          }
          await assertNoWelcome({send, evaluate, sid:guest.sid});
          await until(guest, 'auto-rejoin screen.match_hud after context-lost reload', 20, (rs) =>
            rs.active_screen === 'screen.match_hud' && !rs.open_modals.includes('modal.welcome'));
          const wCatch = Date.now();
          for (;;) {
            checkDeadline('guest catching up after context-lost reload');
            const gst = await guest.game('state');
            if (gst.running && gst.turn >= ctxReloadTurn) {
              log(`guest: clicked overlay, auto-rejoined from localStorage and caught up to turn ${gst.turn} in ${Date.now() - wReload} ms`);
              break;
            }
            if (Date.now() - wCatch > 20_000) {
              throw new Error(`guest: did not catch up to turn ${ctxReloadTurn} after overlay reload (${JSON.stringify(gst)})`);
            }
            await sleep(100);
          }
          planned.delete('guest');
          ctxReloaded = true;
          await guest.shot('04b-relay-reloaded-guest');
        }
        if (process.env.STORM_WALK === '1' && st.storm_ticks != null && !p.weather) {
          p.weather = true;
          log(p.name + ' reached the storm at ' + st.tick);
          await p.shot('storm-' + p.name);
        }
        if (p === host && !shotMid && (live ? st.tick >= 900 : st.turn >= 3)) {
          shotMid = true;
          await host.shot('04-relay-match-host');
        }
        if (!full && reconnected && awayDone && ctxReloaded && !forfeited && st.turn >= ctxReloadTurn + 1 && p === guest) {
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
    if (backlog) throw new Error('The live guest did not catch up within the match');
    if (!awayDone) throw new Error('the 60s away-grace test never ran');
    if (!ctxReloaded) throw new Error('the guest never reloaded via context-lost overlay');
    const hostCleared = await host.eval("localStorage.getItem('artificers.seat.v1') === null");
    const guestCleared = await guest.eval("localStorage.getItem('artificers.seat.v1') === null");
    if (!hostCleared || !guestCleared) {
      throw new Error(`localStorage seat token not cleared after match end (hostCleared=${hostCleared}, guestCleared=${guestCleared})`);
    }
    log('both pages cleared localStorage seat token on match end');
    const [hEnd, gEnd] = [await host.game('state'), await guest.game('state')];
    for (const [k, p] of [host, guest].entries()) {
      const [f0, t0f] = frames0[k];
      const fps = ((await p.ui('view')).frame - f0) / ((Date.now() - t0f) / 1000);
      log(`${p.name}: ${fps.toFixed(1)} frames/s over the match`);
    }
    const sum = (s) =>
      JSON.stringify({ outcome: s.outcome, hash: s.hash, hashes: s.hashes, live_hash: s.live_hash, live_hashes: s.live_hashes, lives: s.lives, input_ms: s.respawn?.input_delay_ms, stutters_10s: s.respawn?.stutters_10s, predict: s.predict, tick: s.tick, reconnects: s.reconnects });
    log(`host  ${sum(hEnd)}`);
    log(`guest ${sum(gEnd)}`);
    const rejoinPick = picker.picks.find((k) => k.label === 'after rejoin');
    if (live) {
      log(`picks: ${picker.picks.length} dropped in by click, ${picker.failures.length} placed by the fallback after a click; guest socket dropped at tick ${droppedAt}, rejoin pick ${JSON.stringify(rejoinPick ?? null)}`);
    }
    const same = live
      ? !!rejoinPlacement && !!rejoinPick && picker.failures.length === 0 &&
        hEnd.live && gEnd.live && JSON.stringify(hEnd.outcome) === JSON.stringify(gEnd.outcome) && !!hEnd.live_hash && hEnd.live_hash === gEnd.live_hash && hEnd.live_hashes === gEnd.live_hashes
      : JSON.stringify(hEnd.outcome) === JSON.stringify(gEnd.outcome) && hEnd.hash === gEnd.hash && hEnd.hashes === gEnd.hashes;
    // Intentional socket drops & WEBGL_lose_context emit browser-native WS / WebGL loss warnings.
    const errors = consoleErrors.filter((e) => !/WebSocket|websocket|CONTEXT_LOST_WEBGL|webglcontextlost|Context lost|wgpu/i.test(e));
    console.log(
      live
        ? `e2e: ${same ? 'PASS' : 'FAIL'}: Live Trial: a WS drop while knocked out, a reconnect and a pick in the same window; ${picker.picks.length} picks; same outcome and final live hash; console errors ${errors.length}`
        : `e2e: ${same ? 'PASS' : 'FAIL'}: same outcome and final confirmed turn hash after WS drop + 60s away + context-lost reload; console errors ${errors.length}`,
    );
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
