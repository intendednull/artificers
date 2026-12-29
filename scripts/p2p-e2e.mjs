// Two-page P2P WebRTC e2e (Integration 2b-2), run by `scripts/ui-walk.mjs --p2p` (which serves
// dist/ statically with NO relay and launches headless Chromium).
//
// Part 1 — Full P2P lobby + real-Sim match to natural end:
//   - Checks privacy subtitle on `modal.p2p_host` and `modal.p2p_join` (UA §3.4 C).
//   - Checks invalid invite (`err.p2p.invalid_invite`) and invalid answer (`err.p2p.invalid_answer`).
//   - Host creates a P2P room (`btn.create.p2p_host`), generates an invite link, copies it.
//   - Guest pastes the invite link into `modal.p2p_join`, generates an answer, copies it.
//   - Host pastes the answer and accepts; both reach `screen.lobby_room` with `P2P Fallback` badge
//     and the host-tab visibility hint.
//   - Both ready up, host starts the match, and both play a real-Sim match to its natural end via
//     `window.__artificers_game`. Both must agree on outcome, final turn hash, and hash count.
//
// Part 2 — URL `#p2p=` auto-fill + Host tab close (`pagehide` -> `P2pHost::shutdown()`):
//   - A fresh host creates a P2P room and generates an invite link `{origin}/#p2p=...`.
//   - A fresh guest opens that invite link directly: verifies `modal.p2p_join` opens with
//     `input.p2p.invite_code` pre-filled, generates an answer, and joins the lobby.
//   - CDP `Page.close` closes the host tab (firing `pagehide`).
//   - Verifies the guest transitions to `screen.title` with `toast.lobby.host_left` quickly.
import { knockOutSelf, livePicker } from './live-pick.mjs';
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { selectSharedArena, checkSharedArena } from './arena-e2e.mjs';
import { matchKeepsRunning } from './feedback-e2e.mjs';
import { acceptWelcome, assertNoWelcome } from './welcome-e2e.mjs';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PRIVACY = 'Share P2P codes only with people you trust — codes and direct play reveal your IP address.';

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

// Live Trial publishes a checkpoint every 120 ticks. Its turn trail is empty.
export function peerResult(state) {
  return state.live
    ? state.live_hashes+' live checkpoints, last '+state.live_hash
    : state.hashes+' turns, hash '+state.hash;
}

export async function runP2pE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H, live = false, arena, hiddenHost = false }) {
  const overallSecs = Number(process.env.P2P_E2E_TIMEOUT_S ?? process.env.E2E_TIMEOUT_S ?? 480);
  const peerGraceMs = Number(process.env.E2E_PEER_GRACE_MS ?? 20_000);
  const t0 = Date.now();
  const deadline = t0 + overallSecs * 1000;
  const log = (m) => console.log(`[p2p-e2e ${((Date.now() - t0) / 1000).toFixed(1)}s] ${m}`);
  let timedOut = false;
  const contexts = new Set();

  function checkDeadline(phase) {
    if (timedOut || Date.now() >= deadline) {
      timedOut = true;
      throw new Error(`p2p-e2e: overall timeout after ${overallSecs}s (during ${phase})`);
    }
  }

  async function body() {
  async function openPage(name, url = pageUrl, { reset = true, clipboard = true } = {}) {
    checkDeadline(`openPage(${name})`);
    const { browserContextId } = await send('Target.createBrowserContext', {}, '');
    contexts.add(browserContextId);
    if (clipboard) {
      await send(
        'Browser.grantPermissions',
        {
          permissions: ['clipboardReadWrite', 'clipboardSanitizedWrite'],
          origin: new URL(url).origin,
          browserContextId,
        },
        '',
      );
    }
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
    await send('Runtime.enable', {}, sessionId);
    await send('Page.enable', {}, sessionId);
    await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false }, sessionId);
    await send('Page.navigate', { url }, sessionId);
    const p = {
      name,
      sid: sessionId,
      browserContextId,
      eval: (e) => evaluate(e, sessionId),
      ui: (m, a) => evaluate(`window.__artificers_ui.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
      game: (m, a) => evaluate(`window.__artificers_game.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
      act: (a) => p.ui('act', a),
      click: (id) => p.act({ Click: id }),
      type: (id, text) => p.act({ Type: { id, text } }),
      snap: () => p.ui('snapshot'),
      view: () => p.ui('view'),
      synced: async (frames = 2) => {
        const initial = await p.view();
        if (frames === 0 && initial.synced) return initial;
        const f0 = initial.frame;
        const w0 = Date.now();
        while (Date.now() - w0 < 5000) {
          const v = await p.view();
          if (v.synced && v.frame >= f0 + frames) return v;
          await sleep(16);
        }
        return p.view();
      },
      clickReal: async (id) => {
        // Use the latest settled bounds. Waiting for multiple extra frames
        // at each mouse edge can leave the guest waiting minutes for the
        // host to receive its handshake on a software renderer.
        await p.synced(0);
        const s = await p.snap();
        const n = s.nodes[id];
        if (!n) throw new Error(`${name}: ${id} is not visible (${diag(s)})`);
        if (!n.enabled) throw new Error(`${name}: ${id} is disabled`);
        if (!n.bounds) throw new Error(`${name}: ${id} has no bounds`);
        const x = n.bounds.x + n.bounds.w / 2;
        const y = n.bounds.y + n.bounds.h / 2;
        await send('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y }, sessionId);
        await send('Input.dispatchMouseEvent', { type: 'mousePressed', x, y, button: 'left', buttons: 1, clickCount: 1 }, sessionId);
        await p.synced(1);
        await send('Input.dispatchMouseEvent', { type: 'mouseReleased', x, y, button: 'left', buttons: 0, clickCount: 1 }, sessionId);
        // The next operation on every signaling button explicitly waits
        // for its result (including clipboard and lobby acknowledgements).
        if (!id.startsWith('btn.p2p.')) await p.synced();
      },
      ctrlV: async () => {
        await send('Input.dispatchKeyEvent', { type: 'rawKeyDown', code: 'ControlLeft', key: 'Control', windowsVirtualKeyCode: 17, modifiers: 2 }, sessionId);
        await send('Input.dispatchKeyEvent', { type: 'keyDown', code: 'KeyV', key: 'v', windowsVirtualKeyCode: 86, modifiers: 2 }, sessionId);
        await send('Input.dispatchKeyEvent', { type: 'keyUp', code: 'KeyV', key: 'v', windowsVirtualKeyCode: 86, modifiers: 2 }, sessionId);
        await send('Input.dispatchKeyEvent', { type: 'keyUp', code: 'ControlLeft', key: 'Control', windowsVirtualKeyCode: 17, modifiers: 0 }, sessionId);
        await p.synced();
      },
      close: () => send('Page.close', {}, sessionId),
      dispose: async () => {
        contexts.delete(browserContextId);
        await send('Target.disposeBrowserContext', { browserContextId }, '').catch(() => {});
      },
      shot: async (tag) => {
        if (!shotDir) return;
        await p.synced();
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
    await acceptWelcome({send, evaluate, sid:sessionId});
    if (reset) {
      await p.ui('cmd', { reset: { real: true } });
      await assertNoWelcome({send, evaluate, sid:sessionId});
    }
    return p;
  }

  async function until(p, what, secs, pred) {
    const w0 = Date.now();
    for (;;) {
      checkDeadline(`${p.name} waiting for ${what}`);
      const s = await p.snap();
      if (await pred(s)) return s;
      if (Date.now() - w0 > secs * 1000) {
        throw new Error(`${p.name}: timed out waiting for ${what} (${diag(s)})`);
      }
      await sleep(80);
    }
  }
  const val = (s, id) => s.nodes[id]?.value;

  const planned = new Map();
  async function play(p) {
    const st = await p.game('state');
    if (st.running && st.driver === 'human' && st.phase === 'Action' && planned.get(p.name) !== st.turn) {
      planned.set(p.name, st.turn);
      const obs = await p.game('observe', 'brief');
      const enemy = (obs.artificers ?? []).find((w) => w.rel && typeof w.rel === 'object');
      const bearing = enemy?.rel?.bearing_deg ?? 0;
      const hps = (obs.artificers ?? []).map((w) => `${w.id}:${w.hp}`).join(' ');
      // Sweep low-arc lobs over the platform toward the opponent with slot 1 (or first ready).
      const ready = (obs.spells ?? []).filter((w) => w.ready);
      const slot = ready[0]?.slot ?? 1;
      const right = Math.cos((bearing * Math.PI) / 180) >= 0;
      const lift = [10, 14, 18][Math.floor(st.turn / 2) % 3];
      const aim = (bearing + (right ? lift : -lift) + 360) % 360;
      const power = 0.85;
      log(`${p.name}: turn ${st.turn} (round ${st.round}, ${hps}) casting slot ${slot} @ ${aim.toFixed(1)}°`);
      const r = await p.game('act', { steps: [{ cast: { slot, aim_deg: aim, power, retreat: 'stay' } }] });
      if (r.error) log(`${p.name}: plan refused on turn ${st.turn}: ${r.error}`);
      else if (p.name === 'host' && !frozen) await freezeGuest(st);
    }
    return st;
  }

  // The guest's page stops for a second just as the host casts. It must still show that cast
  // once it is level again (`play/catch_up.rs`): `recent_casts` lists only what was shown.
  let frozen = false;
  async function freezeGuest(before) {
    frozen = true;
    await guest.eval(`(() => {
      const w = window.__thaw = { gaps: [], at: 0 };
      setTimeout(() => {
        const t = performance.now();
        while (performance.now() - t < 1000);
        w.at = performance.now();
        let last = w.at;
        const frame = () => { const n = performance.now(); w.gaps.push(n - last); last = n; if (n - w.at < 3000) requestAnimationFrame(frame); };
        requestAnimationFrame(frame);
      }, 0);
    })()`);
    const casts = async (p) => (await p.game('state')).recent_casts.filter((c) => c.tick > before.tick && c.artificer === before.active_wizard && c.kind === 'cast');
    const until2 = async (what, test) => {
      for (const end = Date.now() + 20_000; Date.now() < end; await sleep(100)) { const v = await test(); if (v) return v; }
      throw new Error('p2p-e2e: ' + what);
    };
    const [cast] = await until2('the host never cast', async () => { const c = await casts(host); return c.length && c; });
    await until2('the guest did not get past the cast', async () => (await guest.game('state')).tick > cast.tick + 60);
    const seen = await casts(guest);
    const thaw = await until2('the guest never thawed', () => guest.eval('window.__thaw.at && performance.now() - window.__thaw.at > 3000 && window.__thaw.gaps'));
    const sorted = [...thaw].sort((a, b) => a - b);
    log(`guest frozen for 1 s at the host's cast: shown ${seen.filter((c) => c.tick === cast.tick).length} time(s); its first frames after took ${thaw.slice(0, 4).map(Math.round).join(', ')} ms (usual ${Math.round(sorted[sorted.length >> 1])}, longest ${Math.round(sorted.at(-1))})`);
    if (seen.filter((c) => c.tick === cast.tick).length !== 1) throw new Error('p2p-e2e: a guest that froze for a second was not shown the cast exactly once');
  }

  // ---------------------------------------------------------------------------
  // Part 1: Full P2P handshake through modals + real-Sim match to natural end.
  const host = await openPage('host');
  const guest = await openPage('guest');
  log('part 1: both pages up (serverless, no relay)');

  // Guest opens modal.lobby_join (screenshot of room-code Paste button) then modal.p2p_join:
  // check privacy copy and invalid invite rejection, then reopen clean for the real Ctrl+V paste.
  await guest.clickReal('station.hub.simulator');
  await guest.clickReal('btn.title.join_room');
  await until(guest, 'modal.lobby_join', 10, (s) => s.open_modals.includes('modal.lobby_join') && !!s.nodes['btn.join.paste_code']);
  await guest.shot('00a-join-modal-paste');
  await guest.click('btn.join.p2p_join');
  let gs = await until(guest, 'modal.p2p_join', 10, (s) => s.open_modals.includes('modal.p2p_join') && !!s.nodes['btn.p2p.paste_invite']);
  if (val(gs, 'modal.p2p_join') !== PRIVACY) {
    throw new Error(`guest: modal.p2p_join privacy copy mismatch: ${JSON.stringify(val(gs, 'modal.p2p_join'))}`);
  }
  await guest.type('input.p2p.invite_code', 'definitely not a valid invite');
  await guest.click('btn.p2p.generate_answer');
  await until(guest, 'err.p2p.invalid_invite', 10, (s) => !!s.nodes['err.p2p.invalid_invite']);
  log('guest: malformed invite rejected with err.p2p.invalid_invite');
  // Reopen modal.p2p_join with an empty invite field for the real Ctrl+V clipboard test.
  await guest.click('btn.p2p.cancel');
  await until(guest, 'title', 10, (s) => s.active_screen === 'screen.title' && s.open_modals.length === 0);
  await guest.clickReal('station.hub.simulator');
  await guest.clickReal('btn.title.join_room');
  await guest.type('input.join.player_name', 'Hecate');
  await guest.click('btn.join.p2p_join');
  await until(guest, 'clean modal.p2p_join', 10, (s) => s.open_modals.includes('modal.p2p_join') && val(s, 'input.p2p.invite_code') === '');

  // Host creates a P2P room: check privacy copy, generate invite, copy with REAL mouse click.
  await host.clickReal('station.hub.simulator');
  await host.clickReal('btn.title.create_room');
  await host.type('input.create.player_name', 'Morgana');
  await host.click('btn.create.p2p_host');
  let hs = await until(host, 'modal.p2p_host', 15, (s) => s.active_screen === 'screen.lobby_room' && s.open_modals.includes('modal.p2p_host'));
  if (val(hs, 'modal.p2p_host') !== PRIVACY) {
    throw new Error(`host: modal.p2p_host privacy copy mismatch: ${JSON.stringify(val(hs, 'modal.p2p_host'))}`);
  }
  await host.clickReal('btn.p2p.generate_invite');
  hs = await until(host, 'invite link', 15, (s) => /#p2p=arp1-invite-/.test(val(s, 'readout.p2p.invite_link') ?? ''));
  await host.clickReal('btn.p2p.copy_invite');
  const hostToast = await until(host, 'toast.p2p.invite_copied', 5, (s) => !!s.nodes['toast.p2p.invite_copied']);
  if (!/Invite copied/.test(hostToast.nodes['toast.p2p.invite_copied']?.label ?? '')) {
    throw new Error(`host: unexpected copy toast ${JSON.stringify(hostToast.nodes['toast.p2p.invite_copied'])}`);
  }
  const realInviteClip = await host.eval('navigator.clipboard.readText()');
  if (!realInviteClip || !realInviteClip.includes('#p2p=arp1-invite-')) {
    throw new Error('host: navigator.clipboard missing invite link');
  }
  log(`host: invite link copied to real browser clipboard (${realInviteClip.length} chars)`);
  await host.shot('01-p2p-host-modal');

  await host.type('input.p2p.answer_code', 'arp1-answer-garbage');
  await host.click('btn.p2p.accept_answer');
  await until(host, 'err.p2p.invalid_answer', 10, (s) => !!s.nodes['err.p2p.invalid_answer']);
  log('host: malformed answer rejected with err.p2p.invalid_answer');

  // Guest focuses the invite field with a REAL click and pastes with REAL Ctrl+V keyboard input!
  await guest.clickReal('input.p2p.invite_code');
  const gFocus = (await guest.view()).focus;
  if (gFocus !== 'input.p2p.invite_code') {
    throw new Error(`guest: clicking input.p2p.invite_code did not focus it (focus=${gFocus})`);
  }
  await guest.ctrlV();
  gs = await until(guest, 'invite pasted via Ctrl+V', 10, (s) => /#p2p=arp1-invite-/.test(val(s, 'input.p2p.invite_code') ?? ''));
  log(`guest: invite pasted via real Ctrl+V (${val(gs, 'input.p2p.invite_code').length} chars)`);
  const exchangeStart = Date.now();
  await guest.clickReal('btn.p2p.generate_answer');
  gs = await until(guest, 'answer code', 15, (s) => /^arp1-answer-/.test(val(s, 'readout.p2p.answer_code') ?? ''));
  if (val(gs, 'badge.p2p.handshake_state') !== 'Waiting for Host...') {
    throw new Error(`guest: unexpected handshake badge ${JSON.stringify(val(gs, 'badge.p2p.handshake_state'))}`);
  }
  await guest.clickReal('btn.p2p.copy_answer');
  const guestToast = await until(guest, 'toast.p2p.answer_copied', 5, (s) => !!s.nodes['toast.p2p.answer_copied']);
  if (!/Answer copied/.test(guestToast.nodes['toast.p2p.answer_copied']?.label ?? '')) {
    throw new Error(`guest: unexpected copy toast ${JSON.stringify(guestToast.nodes['toast.p2p.answer_copied'])}`);
  }
  const realAnswerClip = await guest.eval('navigator.clipboard.readText()');
  if (!realAnswerClip || !realAnswerClip.startsWith('arp1-answer-')) {
    throw new Error('guest: navigator.clipboard missing answer code');
  }
  log(`guest: answer code copied to real browser clipboard (${realAnswerClip.length} chars)`);
  await guest.shot('02-p2p-join-modal');

  // Host pastes the answer using the visible Paste button (REAL click, no bridge typing) and accepts!
  const tHandshake = Date.now();
  await host.clickReal('btn.p2p.paste_answer');
  hs = await until(host, 'answer pasted via Paste button', 10, (s) => {
    const v = val(s, 'input.p2p.answer_code') ?? '';
    return v.startsWith('arp1-answer-') && v !== 'arp1-answer-garbage';
  });
  log(`host: answer pasted via Paste button (${val(hs, 'input.p2p.answer_code').length} chars)`);
  await host.clickReal('btn.p2p.accept_answer');
  log('Signal exchange completed in '+(Date.now()-exchangeStart)+' ms');
  try {
    gs = await until(guest, 'guest in P2P lobby', 20, (s) => s.active_screen === 'screen.lobby_room' && s.open_modals.length === 0);
  } catch (err) {
    const state=await host.snap();
    const errors=Object.keys(state.nodes).filter(k=>k.startsWith('err.'));
    log('host join state '+JSON.stringify({
      screen:state.active_screen, modals:state.open_modals, errors,
      accepting:state.nodes['btn.p2p.accept_answer']?.enabled===false,
      joined:!!state.nodes['btn.lobby.team.1'],
    }));
    throw err;
  }
  // P2-1: modal.p2p_host must auto-close once the guest joins, without manually clicking Close.
  hs = await until(host, 'host lobby auto-closed modal with 2 seats', 20, (s) => s.open_modals.length === 0 && !!s.nodes['btn.lobby.team.1']);
  log(`connected over WebRTC in ${Date.now() - tHandshake} ms`);

  // Verify P2P badges, host visibility hint, P2-2 guest name preservation, and P2-6 omitted Copy Link.
  if (val(hs, 'badge.lobby.room_code') !== 'P2P HOST') throw new Error(`host: room code ${val(hs, 'badge.lobby.room_code')}`);
  if (val(gs, 'badge.lobby.room_code') !== 'P2P GUEST') throw new Error(`guest: room code ${val(gs, 'badge.lobby.room_code')}`);
  if (hs.nodes['btn.lobby.team.1']?.label !== 'Hecate') {
    throw new Error(`host: guest display name not preserved (${JSON.stringify(hs.nodes['btn.lobby.team.1'])})`);
  }
  if (gs.nodes['btn.lobby.team.1']?.label !== 'Hecate (You)') {
    throw new Error(`guest: display name not preserved (${JSON.stringify(gs.nodes['btn.lobby.team.1'])})`);
  }
  if (gs.nodes['btn.lobby.copy_link']) {
    throw new Error('guest: P2P Guest lobby must omit permanently disabled btn.lobby.copy_link');
  }
  if (!/P2P Fallback/.test(val(hs, 'badge.lobby.transport') ?? '')) throw new Error(`host: badge ${val(hs, 'badge.lobby.transport')}`);
  if (!/Keep this tab visible/.test(val(hs, 'screen.lobby_room') ?? '')) throw new Error(`host: visibility hint ${val(hs, 'screen.lobby_room')}`);
  if (!/P2P Fallback/.test(val(gs, 'badge.lobby.transport') ?? '')) throw new Error(`guest: badge ${val(gs, 'badge.lobby.transport')}`);
  if (gs.nodes['btn.lobby.start_match']) throw new Error('guest sees start button');
  log(`badges verified: host="${val(hs, 'badge.lobby.transport')}", guest="${val(gs, 'badge.lobby.transport')}"`);

  if (arena) await selectSharedArena({host, guest, until, arena});
  // Ready up (exercise lobby config sync over P2P too) and start. Match Rules is collapsed by
  // default (U2), so both sides open it to reach and read the timer selects.
  await host.click('btn.lobby.toggle_rules');
  await guest.click('btn.lobby.toggle_rules');
  if (process.env.STORM_WALK === '1') {
    await host.act({Select: {id: 'select.lobby.sudden_death', option: 'Alchemical Storm'}});
    await until(guest, 'storm chosen', 10, s => val(s, 'select.lobby.sudden_death') === 'Alchemical Storm');
  }
  if (live) {
    // Live Trial (live-and-wego-spec.md §2): no turns. A host-owned reactive bot keeps the
    // match moving while both humans stand idle, so it ends naturally.
    await host.act({ Select: { id: 'select.lobby.play_style', option: 'Live Trial' } });
    await until(guest, 'synced play style', 10, (s) => val(s, 'select.lobby.play_style') === 'Live Trial');
    await host.click('btn.lobby.add_bot');
    await until(guest, 'bot seat', 10, (s) => !!s.nodes['btn.lobby.team.2']);
  } else {
    if (hiddenHost) for (const seat of [2, 3]) {
      await host.click('btn.lobby.add_bot');
      await until(guest, 'bot seat', 10, (s) => !!s.nodes[`btn.lobby.team.${seat}`]);
    }
    await host.act({ Select: { id: 'select.lobby.retreat_timer', option: '2s' } });
    await host.act({ Select: { id: 'select.lobby.sd_round', option: 'Round 6' } });
    await until(guest, 'synced lobby config', 10, (s) => val(s, 'select.lobby.sd_round') === 'Round 6');
  }
  await guest.click('btn.lobby.toggle_ready');
  await until(host, 'guest ready', 20, (s) => s.nodes['badge.lobby.ready.1']?.selected);
  await host.click('btn.lobby.toggle_ready');
  await until(host, 'start enabled', 20, (s) => s.nodes['btn.lobby.start_match']?.enabled);
  await host.shot('03-p2p-lobby-host');
  await guest.shot('04-p2p-lobby-guest');

  await host.click('btn.lobby.start_match');
  await until(host, 'host match', 20, (s) => s.active_screen === 'screen.match_hud');
  await until(guest, 'guest match', 20, (s) => s.active_screen === 'screen.match_hud');
  if (arena) {
    await checkSharedArena({host, guest, arena});
    log('both peers previewed and started on '+arena);
  }
  log('match started on both pages');
  if (hiddenHost) {
    const { walkHiddenHost } = await import('./hidden-host.mjs');
    await walkHiddenHost({ host, guest, send, checkDeadline, log });
    log(consoleErrors.length ? `page errors: ${consoleErrors.join(' | ')}` : 'hidden host PASS');
    return consoleErrors.length ? 1 : 0;
  }
  for (const p of [host, guest]) {
    await matchKeepsRunning({ send, evaluate, sid: p.sid, tick: async () => (await p.game('state')).tick,
      capture: () => p.shot(`05-p2p-feedback-${p.name}`) });
  }
  log('the feedback form says the match keeps running, on the host and the guest');
  // Frame rate per page over the match, to tell CPU starvation from the network path.
  const frames0 = await Promise.all([host, guest].map(async (p) => [(await p.ui('view')).frame, Date.now()]));

  // Play real-Sim match to natural end.
  let shotMid = false;
  let syncStart = null;
  // Live Trial: both idle humans drop in by clicking when knocked out.
  const picker = livePicker(log, send);
  // Each human knocks itself out once (seconds, not minutes of waiting for the bot), so both
  // the host and the guest pick over P2P.
  const selfKo = new Set();
  const over = new Set();
  let firstOverAt = null;
  while (over.size < 2) {
    checkDeadline('part 1 match loop');
    for (const p of [host, guest]) {
      if (over.has(p.name)) continue;
      const st = await play(p);
      if (process.env.STORM_WALK === '1' && st.storm_ticks != null && !p.weather) {
        p.weather = true;
        log(p.name + ' reached the storm at ' + st.tick);
        await p.shot('storm-' + p.name);
      }
      const s = await p.snap();
      if (s.open_modals.includes('modal.post_match')) {
        if (s.nodes['btn.post.rematch']?.enabled !== false) {
          throw new Error(`${p.name}: btn.post.rematch must be disabled on P2P post-match (${JSON.stringify(s.nodes['btn.post.rematch'])})`);
        }
        if (!s.nodes['btn.post.main_menu']?.enabled) {
          throw new Error(`${p.name}: btn.post.main_menu must stay enabled on P2P post-match`);
        }
        over.add(p.name);
        firstOverAt ??= Date.now();
        log(`${p.name}: post-match (${val(s, 'readout.post.winner') ?? '?'})`);
        await p.shot(`07-p2p-post-match-${p.name}`);
        continue;
      }
      if (s.active_screen !== 'screen.match_hud') {
        throw new Error(
          `${p.name}: lost its seat during the P2P match (${diag(s)}, transport=${st.transport ?? '?'})`,
        );
      }
      if (firstOverAt !== null && Date.now() - firstOverAt > peerGraceMs) {
        throw new Error(
          `P2P match finished for ${[...over].join(', ')} but ${p.name} did not reach post-match within ${(peerGraceMs / 1000).toFixed(0)}s (${diag(s)}, transport=${st.transport ?? '?'}, running=${st.running})`,
        );
      }
      if (live && !selfKo.has(p.name) && st.tick >= (p === guest ? 600 : 1500)) {
        selfKo.add(p.name);
        await knockOutSelf(p, send, log, 30_000, [p === guest ? host : guest]);
      }
      if (live) await picker.step(p, s, st);
      if (!shotMid && p === host && (live ? st.tick >= 600 : st.turn >= 2)) {
        const ht = val(s, 'hud.net.transport') ?? '';
        if (st.transport !== 'P2p') throw new Error('host left the P2P transport');
        // The HUD temporarily says Syncing while the host drains a live
        // backlog. Require the P2P badge to return before taking the shot.
        if (live && ht === 'Syncing...') {
          if (syncStart === null) {
            syncStart = Date.now();
            log('host is syncing at tick '+st.tick+', waiting for the transport badge');
          }
          if (Date.now() - syncStart > peerGraceMs) throw new Error('P2P host remained behind');
          continue;
        }
        if (!/P2P/.test(ht)) throw new Error(`host: HUD transport ${JSON.stringify(ht)}`);
        shotMid = true;
        if (syncStart !== null) log('P2P badge recovered at tick '+st.tick);
        await host.shot('05-p2p-match-host');
        await guest.shot('06-p2p-match-guest');
      }
    }
    await sleep(50);
  }

  if (syncStart !== null && !shotMid) throw new Error('Match ended before P2P badge recovered');
  const [hEnd, gEnd] = [await host.game('state'), await guest.game('state')];
  for (const [k, p] of [host, guest].entries()) {
    const [f0, t0f] = frames0[k];
    const fps = ((await p.ui('view')).frame - f0) / ((Date.now() - t0f) / 1000);
    log(`${p.name}: ${fps.toFixed(1)} frames/s over the match`);
  }
  const sum = (s) =>
    JSON.stringify({ outcome: s.outcome, hash: s.hash, hashes: s.hashes, live_hash: s.live_hash, live_hashes: s.live_hashes, lives: s.lives, input_ms: s.respawn?.input_delay_ms, stutters_10s: s.respawn?.stutters_10s, tick: s.tick, transport: s.transport });
  log(`host  ${sum(hEnd)}`);
  log(`guest ${sum(gEnd)}`);
  if (live) log(`picks: ${JSON.stringify(picker.picks)}; fallbacks after a click: ${picker.failures.length}`);
  const matchOk = live
    ? new Set(picker.picks.map((k) => k.page)).size === 2 &&
      picker.failures.length === 0 &&
      !!hEnd.outcome &&
      hEnd.live && gEnd.live &&
      JSON.stringify(hEnd.outcome) === JSON.stringify(gEnd.outcome) &&
      !!hEnd.live_hash &&
      hEnd.live_hash === gEnd.live_hash &&
      hEnd.live_hashes === gEnd.live_hashes &&
      hEnd.live_hashes > 0 &&
      hEnd.transport === 'P2p' &&
      gEnd.transport === 'P2p'
    : !!hEnd.outcome &&
    JSON.stringify(hEnd.outcome) === JSON.stringify(gEnd.outcome) &&
    !!hEnd.hash &&
    hEnd.hash === gEnd.hash &&
    hEnd.hashes === gEnd.hashes &&
    hEnd.hashes > 0 &&
    hEnd.transport === 'P2p' &&
    gEnd.transport === 'P2p';
  await host.dispose();
  await guest.dispose();
  if (!matchOk) throw new Error(`match mismatch: host=${sum(hEnd)} guest=${sum(gEnd)}`);
  log(`part 1 PASS: real-Sim P2P match finished with identical outcome and ${live ? 'live' : 'turn'} hash`);

  // ---------------------------------------------------------------------------
  // Part 2: URL #p2p= auto-fill + host tab close (pagehide) -> guest HostLeft + toast.
  log('part 2: fresh pair for #p2p= auto-fill and host-tab close (HostLeft)');
  const host2 = await openPage('host2');
  await host2.clickReal('station.hub.simulator');
  await host2.clickReal('btn.title.create_room');
  await host2.type('input.create.player_name', 'Morgana');
  await host2.click('btn.create.p2p_host');
  await until(host2, 'host2 modal.p2p_host', 15, (s) => s.open_modals.includes('modal.p2p_host'));
  await host2.click('btn.p2p.generate_invite');
  const h2s = await until(host2, 'host2 invite', 15, (s) => /#p2p=arp1-invite-/.test(val(s, 'readout.p2p.invite_link') ?? ''));
  const invite2 = val(h2s, 'readout.p2p.invite_link');

  // Open guest2 directly at the invite URL: must auto-fill modal.p2p_join without reset.
  const guest2 = await openPage('guest2', invite2, { reset: false });
  const g2s = await until(guest2, 'auto-filled modal.p2p_join', 15, (s) =>
    s.open_modals.includes('modal.p2p_join') && /^arp1-invite-/.test(val(s, 'input.p2p.invite_code') ?? ''),
  );
  log(`guest2: #p2p= auto-filled modal.p2p_join (${val(g2s, 'input.p2p.invite_code').length} chars)`);
  await guest2.click('btn.p2p.generate_answer');
  const g2AnsSnap = await until(guest2, 'guest2 answer', 15, (s) => /^arp1-answer-/.test(val(s, 'readout.p2p.answer_code') ?? ''));
  const answer2 = val(g2AnsSnap, 'readout.p2p.answer_code');

  await host2.type('input.p2p.answer_code', answer2);
  await host2.click('btn.p2p.accept_answer');
  await until(guest2, 'guest2 in P2P lobby', 20, (s) => s.active_screen === 'screen.lobby_room' && s.open_modals.length === 0);
  log('part 2: guest2 in P2P lobby; closing host2 tab (pagehide)');

  const tClose = Date.now();
  await host2.close();
  const leftSnap = await until(guest2, 'guest2 HostLeft toast on title', 10, (s) =>
    s.active_screen === 'screen.title' && !!s.nodes['toast.lobby.host_left'],
  );
  const dtClose = Date.now() - tClose;
  const toastText = leftSnap.nodes['toast.lobby.host_left']?.label ?? '';
  log(`part 2 PASS: guest2 received HostLeft in ${dtClose} ms -> screen.title + toast.lobby.host_left ("${toastText}")`);
  await guest2.shot('08-p2p-host-left-toast');
  const fastClose = dtClose < 4000;
  // Capture modal.import_code (with btn.import.paste) for visual review if shotDir is set.
  if (shotDir) {
    await guest2.clickReal('station.hub.crafting');
    await until(guest2, 'spellcraft', 10, (s) => s.active_screen === 'screen.spellcraft');
    await guest2.click('btn.craft.import');
    await until(guest2, 'modal.import_code', 10, (s) => s.open_modals.includes('modal.import_code') && !!s.nodes['btn.import.paste']);
    await guest2.shot('09-import-modal-paste');
  }
  await host2.dispose();
  await guest2.dispose();

  // Part 3: Clipboard denied -> graceful honest feedback with 0 console errors.
  const denied = await openPage('denied', pageUrl, { reset: true, clipboard: false });
  await send(
    'Browser.setPermission',
    {
      permission: { name: 'clipboard-read' },
      setting: 'denied',
      origin: new URL(pageUrl).origin,
      browserContextId: denied.browserContextId,
    },
    '',
  );
  await send(
    'Browser.setPermission',
    {
      permission: { name: 'clipboard-write' },
      setting: 'denied',
      origin: new URL(pageUrl).origin,
      browserContextId: denied.browserContextId,
    },
    '',
  );
  await denied.clickReal('station.hub.simulator');
  await denied.clickReal('btn.title.join_room');
  await until(denied, 'denied modal.lobby_join', 10, (s) => s.open_modals.includes('modal.lobby_join'));
  await denied.clickReal('btn.join.paste_code');
  const dErr = await until(denied, 'paste denied feedback', 5, (s) => /Paste failed/.test(s.nodes['err.join.invalid_format']?.error_text ?? ''));
  log(`part 3a PASS: denied clipboard paste gave honest error (${JSON.stringify(dErr.nodes['err.join.invalid_format']?.error_text)})`);
  await denied.shot('10-clipboard-denied-feedback');
  await denied.click('btn.join.cancel');
  await denied.clickReal('station.hub.crafting');
  await until(denied, 'denied spellcraft', 10, (s) => s.active_screen === 'screen.spellcraft');
  await denied.click('btn.craft.export');
  await until(denied, 'denied share_code', 10, (s) => s.open_modals.includes('modal.share_code'));
  await denied.clickReal('btn.share.copy');
  const dToast = await until(denied, 'copy denied feedback', 5, (s) => /Copy failed/.test(s.nodes['toast.share.copied']?.label ?? ''));
  log(`part 3b PASS: denied clipboard copy gave honest toast (${JSON.stringify(dToast.nodes['toast.share.copied']?.label)})`);
  await denied.dispose();

  const errors = consoleErrors.filter((e) => !/WebSocket|websocket/.test(e));
  console.log(
    `p2p-e2e: ${matchOk && fastClose && errors.length === 0 ? 'PASS' : 'FAIL'}: ` +
      `match identical (${peerResult(hEnd)}), ` +
      `HostLeft toast in ${dtClose} ms, console errors ${errors.length}`,
  );
  for (const e of errors.slice(0, 10)) console.log(`  ${e}`);
  return matchOk && fastClose && errors.length === 0 ? 0 : 1;
  }

  let timer;
  const watchdog = new Promise((_, reject) => {
    timer = setTimeout(() => {
      timedOut = true;
      reject(new Error(`p2p-e2e: overall timeout after ${overallSecs}s`));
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
