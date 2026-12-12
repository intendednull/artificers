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
//     `window.__brimstroke_game`. Both must agree on outcome, final turn hash, and hash count.
//
// Part 2 — URL `#p2p=` auto-fill + Host tab close (`pagehide` -> `P2pHost::shutdown()`):
//   - A fresh host creates a P2P room and generates an invite link `{origin}/#p2p=...`.
//   - A fresh guest opens that invite link directly: verifies `modal.p2p_join` opens with
//     `input.p2p.invite_code` pre-filled, generates an answer, and joins the lobby.
//   - CDP `Page.close` closes the host tab (firing `pagehide`).
//   - Verifies the guest transitions to `screen.title` with `toast.lobby.host_left` quickly.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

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

export async function runP2pE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H }) {
  const overallSecs = Number(process.env.P2P_E2E_TIMEOUT_S ?? process.env.E2E_TIMEOUT_S ?? 300);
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
  async function openPage(name, url = pageUrl, { reset = true } = {}) {
    checkDeadline(`openPage(${name})`);
    const { browserContextId } = await send('Target.createBrowserContext', {}, '');
    contexts.add(browserContextId);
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
      ui: (m, a) => evaluate(`window.__brimstroke_ui.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
      game: (m, a) => evaluate(`window.__brimstroke_game.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
      act: (a) => p.ui('act', a),
      click: (id) => p.act({ Click: id }),
      type: (id, text) => p.act({ Type: { id, text } }),
      snap: () => p.ui('snapshot'),
      view: () => p.ui('view'),
      close: () => send('Page.close', {}, sessionId),
      dispose: async () => {
        contexts.delete(browserContextId);
        await send('Target.disposeBrowserContext', { browserContextId }, '').catch(() => {});
      },
      shot: async (tag) => {
        if (!shotDir) return;
        // Let the view paint the current snapshot for 2 frames before capturing.
        const f0 = (await p.view()).frame;
        const w0 = Date.now();
        while (Date.now() - w0 < 5000) {
          const v = await p.view();
          if (v.synced && v.frame >= f0 + 2) break;
          await sleep(16);
        }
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
    if (reset) await p.ui('cmd', { reset: { real: true } });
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
      const enemy = (obs.wizards ?? []).find((w) => w.rel && typeof w.rel === 'object');
      const bearing = enemy?.rel?.bearing_deg ?? 0;
      const hps = (obs.wizards ?? []).map((w) => `${w.id}:${w.hp}`).join(' ');
      // Sweep low-arc lobs over the platform toward the opponent with wand 1 (or first ready).
      const ready = (obs.wands ?? []).filter((w) => w.ready);
      const wand = ready[0]?.slot ?? 1;
      const right = Math.cos((bearing * Math.PI) / 180) >= 0;
      const lift = [10, 14, 18][Math.floor(st.turn / 2) % 3];
      const aim = (bearing + (right ? lift : -lift) + 360) % 360;
      const power = 0.85;
      log(`${p.name}: turn ${st.turn} (round ${st.round}, ${hps}) casting wand ${wand} @ ${aim.toFixed(1)}°`);
      const r = await p.game('act', { steps: [{ cast: { wand, aim_deg: aim, power, retreat: 'stay' } }] });
      if (r.error) log(`${p.name}: plan refused on turn ${st.turn}: ${r.error}`);
    }
    return st;
  }

  // ---------------------------------------------------------------------------
  // Part 1: Full P2P handshake through modals + real-Sim match to natural end.
  const host = await openPage('host');
  const guest = await openPage('guest');
  log('part 1: both pages up (serverless, no relay)');

  // Guest opens modal.p2p_join: check privacy copy and invalid invite rejection.
  await guest.click('btn.title.join_room');
  await guest.click('btn.join.p2p_join');
  let gs = await until(guest, 'modal.p2p_join', 10, (s) => s.open_modals.includes('modal.p2p_join'));
  if (val(gs, 'modal.p2p_join') !== PRIVACY) {
    throw new Error(`guest: modal.p2p_join privacy copy mismatch: ${JSON.stringify(val(gs, 'modal.p2p_join'))}`);
  }
  await guest.type('input.p2p.invite_code', 'definitely not a valid invite');
  await guest.click('btn.p2p.generate_answer');
  await until(guest, 'err.p2p.invalid_invite', 10, (s) => !!s.nodes['err.p2p.invalid_invite']);
  log('guest: malformed invite rejected with err.p2p.invalid_invite');

  // Host creates a P2P room: check privacy copy, generate invite, copy, check invalid answer.
  await host.click('btn.title.create_room');
  await host.type('input.create.player_name', 'Morgana');
  await host.click('btn.create.p2p_host');
  let hs = await until(host, 'modal.p2p_host', 15, (s) => s.active_screen === 'screen.lobby_room' && s.open_modals.includes('modal.p2p_host'));
  if (val(hs, 'modal.p2p_host') !== PRIVACY) {
    throw new Error(`host: modal.p2p_host privacy copy mismatch: ${JSON.stringify(val(hs, 'modal.p2p_host'))}`);
  }
  await host.click('btn.p2p.generate_invite');
  hs = await until(host, 'invite link', 15, (s) => /#p2p=bsp1-invite-/.test(val(s, 'readout.p2p.invite_link') ?? ''));
  await host.click('btn.p2p.copy_invite');
  await until(host, 'toast.p2p.invite_copied', 5, (s) => !!s.nodes['toast.p2p.invite_copied']);
  const inviteLink = (await host.view()).clipboard;
  if (!inviteLink || !inviteLink.includes('#p2p=bsp1-invite-')) {
    throw new Error(`host: bad copied invite link ${JSON.stringify(inviteLink)}`);
  }
  log(`host: invite link copied (${inviteLink.length} chars)`);
  await host.shot('01-p2p-host-modal');

  await host.type('input.p2p.answer_code', 'bsp1-answer-garbage');
  await host.click('btn.p2p.accept_answer');
  await until(host, 'err.p2p.invalid_answer', 10, (s) => !!s.nodes['err.p2p.invalid_answer']);
  log('host: malformed answer rejected with err.p2p.invalid_answer');

  // Guest pastes the invite link and generates an answer.
  await guest.type('input.p2p.invite_code', inviteLink);
  await guest.click('btn.p2p.generate_answer');
  gs = await until(guest, 'answer code', 15, (s) => /^bsp1-answer-/.test(val(s, 'readout.p2p.answer_code') ?? ''));
  if (val(gs, 'badge.p2p.handshake_state') !== 'Waiting for Host...') {
    throw new Error(`guest: unexpected handshake badge ${JSON.stringify(val(gs, 'badge.p2p.handshake_state'))}`);
  }
  await guest.click('btn.p2p.copy_answer');
  await until(guest, 'toast.p2p.answer_copied', 5, (s) => !!s.nodes['toast.p2p.answer_copied']);
  const answerCode = (await guest.view()).clipboard;
  if (!answerCode || !answerCode.startsWith('bsp1-answer-')) {
    throw new Error(`guest: bad copied answer code ${JSON.stringify(answerCode)}`);
  }
  log(`guest: answer code copied (${answerCode.length} chars)`);
  await guest.shot('02-p2p-join-modal');

  // Host pastes the answer and accepts; both enter the P2P lobby.
  const tHandshake = Date.now();
  await host.type('input.p2p.answer_code', answerCode);
  await host.click('btn.p2p.accept_answer');
  gs = await until(guest, 'guest in P2P lobby', 20, (s) => s.active_screen === 'screen.lobby_room' && s.open_modals.length === 0);
  await host.click('btn.p2p.close');
  hs = await until(host, 'host lobby with 2 seats', 20, (s) => s.open_modals.length === 0 && !!s.nodes['btn.lobby.team.1']);
  log(`connected over WebRTC in ${Date.now() - tHandshake} ms`);

  // Verify P2P badges and host visibility hint.
  if (val(hs, 'badge.lobby.room_code') !== 'P2P HOST') throw new Error(`host: room code ${val(hs, 'badge.lobby.room_code')}`);
  if (val(gs, 'badge.lobby.room_code') !== 'P2P GUEST') throw new Error(`guest: room code ${val(gs, 'badge.lobby.room_code')}`);
  if (!/P2P Fallback/.test(val(hs, 'badge.lobby.transport') ?? '')) throw new Error(`host: badge ${val(hs, 'badge.lobby.transport')}`);
  if (!/Keep this tab visible/.test(val(hs, 'screen.lobby_room') ?? '')) throw new Error(`host: visibility hint ${val(hs, 'screen.lobby_room')}`);
  if (!/P2P Fallback/.test(val(gs, 'badge.lobby.transport') ?? '')) throw new Error(`guest: badge ${val(gs, 'badge.lobby.transport')}`);
  if (gs.nodes['btn.lobby.start_match']) throw new Error('guest sees start button');
  log(`badges verified: host="${val(hs, 'badge.lobby.transport')}", guest="${val(gs, 'badge.lobby.transport')}"`);

  // Ready up (exercise lobby config sync over P2P too) and start.
  await host.act({ Select: { id: 'select.lobby.retreat_timer', option: '2s' } });
  await host.act({ Select: { id: 'select.lobby.sd_round', option: 'Round 6' } });
  await until(guest, 'synced lobby config', 10, (s) => val(s, 'select.lobby.sd_round') === 'Round 6');
  await guest.click('btn.lobby.toggle_ready');
  await until(host, 'guest ready', 20, (s) => s.nodes['badge.lobby.ready.1']?.selected);
  await host.click('btn.lobby.toggle_ready');
  await until(host, 'start enabled', 20, (s) => s.nodes['btn.lobby.start_match']?.enabled);
  await host.shot('03-p2p-lobby-host');
  await guest.shot('04-p2p-lobby-guest');

  await host.click('btn.lobby.start_match');
  await until(host, 'host match', 20, (s) => s.active_screen === 'screen.match_hud');
  await until(guest, 'guest match', 20, (s) => s.active_screen === 'screen.match_hud');
  log('match started on both pages');

  // Play real-Sim match to natural end.
  let shotMid = false;
  const over = new Set();
  let firstOverAt = null;
  while (over.size < 2) {
    checkDeadline('part 1 match loop');
    for (const p of [host, guest]) {
      if (over.has(p.name)) continue;
      const st = await play(p);
      const s = await p.snap();
      if (s.open_modals.includes('modal.post_match')) {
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
      if (!shotMid && p === host && st.turn >= 2) {
        shotMid = true;
        const ht = val(s, 'hud.net.transport') ?? '';
        if (!/P2P/.test(ht)) throw new Error(`host: HUD transport ${JSON.stringify(ht)}`);
        await host.shot('05-p2p-match-host');
        await guest.shot('06-p2p-match-guest');
      }
    }
    await sleep(50);
  }

  const [hEnd, gEnd] = [await host.game('state'), await guest.game('state')];
  const sum = (s) => JSON.stringify({ outcome: s.outcome, hash: s.hash, hashes: s.hashes, tick: s.tick, transport: s.transport });
  log(`host  ${sum(hEnd)}`);
  log(`guest ${sum(gEnd)}`);
  const matchOk =
    !!hEnd.outcome &&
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
  log('part 1 PASS: real-Sim P2P match finished with identical outcome and turn hash');

  // ---------------------------------------------------------------------------
  // Part 2: URL #p2p= auto-fill + host tab close (pagehide) -> guest HostLeft + toast.
  log('part 2: fresh pair for #p2p= auto-fill and host-tab close (HostLeft)');
  const host2 = await openPage('host2');
  await host2.click('btn.title.create_room');
  await host2.type('input.create.player_name', 'Morgana');
  await host2.click('btn.create.p2p_host');
  await until(host2, 'host2 modal.p2p_host', 15, (s) => s.open_modals.includes('modal.p2p_host'));
  await host2.click('btn.p2p.generate_invite');
  const h2s = await until(host2, 'host2 invite', 15, (s) => /#p2p=bsp1-invite-/.test(val(s, 'readout.p2p.invite_link') ?? ''));
  const invite2 = val(h2s, 'readout.p2p.invite_link');

  // Open guest2 directly at the invite URL: must auto-fill modal.p2p_join without reset.
  const guest2 = await openPage('guest2', invite2, { reset: false });
  const g2s = await until(guest2, 'auto-filled modal.p2p_join', 15, (s) =>
    s.open_modals.includes('modal.p2p_join') && /^bsp1-invite-/.test(val(s, 'input.p2p.invite_code') ?? ''),
  );
  log(`guest2: #p2p= auto-filled modal.p2p_join (${val(g2s, 'input.p2p.invite_code').length} chars)`);
  await guest2.click('btn.p2p.generate_answer');
  const g2AnsSnap = await until(guest2, 'guest2 answer', 15, (s) => /^bsp1-answer-/.test(val(s, 'readout.p2p.answer_code') ?? ''));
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
  await host2.dispose();
  await guest2.dispose();

  const errors = consoleErrors.filter((e) => !/WebSocket|websocket/.test(e));
  console.log(
    `p2p-e2e: ${matchOk && fastClose && errors.length === 0 ? 'PASS' : 'FAIL'}: ` +
      `match identical (${hEnd.hashes} turns, hash ${hEnd.hash}), ` +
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
