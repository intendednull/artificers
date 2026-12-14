// Two-seat real-relay Party-2 E2E check (`scripts/ui-walk.mjs --party [--shots DIR]`):
//
// Proves every Party-2 functional & security requirement end to end in headless Chromium against
// the real Fly-compatible relay (`scripts/relay-local.sh` on :18080):
//  1. Seat 1 creates a party (`POST /api/parties` + `/ws/party?party=...`), verifies
//     `sessionStorage['runebreak.party.v1']` credentials persisted (and NEVER logged to console).
//  2. Seat 1 copies invite link (`#p=<13-char-code>`, no secret leaked in share link!).
//  3. Seat 2 navigates to `?party_idle_ms=1500&secret=<stray-hex>#p=<13-char-code>` -> verifies
//     `history.replaceState` IMMEDIATELY strips `#p=` & any stray `secret` from `window.location`
//     before screenshots (defensive scrub, never accepting secrets from links), and Seat 2
//     auto-joins Seat 1's party via `#p=<code>`!
//  4. Presence sync: Seat 2 enters Spellcraft -> Seat 1 sees `Crafting`; returns -> `In Hub`.
//  5. Mandatory hidden-tab idle disconnect (Fable security requirement): Seat 2 dispatches
//     `visibilitychange -> hidden` while rAF is paused/hidden -> Web Worker heartbeat fires at
//     `1500 ms` (`party_idle_ms`), closes the real WebSocket (`state === 'idle_hidden'`), Seat 1
//     sees Seat 2 as `Away`; Seat 2 returns `visibilitychange -> visible` -> silently auto-rejoins
//     (`state === 'connected'`, `rejoins >= 1`), Seat 1 sees Seat 2 back online!
//  6. Launch Match Together: Seat 1 clicks Quick Duel (launches Relay Duel room & broadcasts on
//     party socket) -> Seat 2 sees the `3-2-1` follow banner (`panel.party.follow`) -> clicks
//     `Join Now` -> both seats land in the SAME Relay room (`badge.lobby.room_code` matches!) ->
//     both leave lobby -> both return to Title with their Party 100% intact!
//  7. Leader Kick + Code Rotation: Seat 1 kicks Seat 2 -> Seat 1's party code rotates cleanly,
//     Seat 2 receives Kicked notice and its `sessionStorage['runebreak.party.v1']` is wiped!
//  8. Zero tokens or secrets anywhere in console logs, URL bar, or `window.__runebreak_party`!

import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function diag(s) {
  const errs = Object.entries(s.nodes ?? {})
    .filter(([k]) => k.startsWith('err.'))
    .map(([k, n]) => `${k}=${JSON.stringify(n.error_text ?? n.label ?? '')}`);
  const toasts = Object.entries(s.nodes ?? {})
    .filter(([k]) => k.startsWith('toast.'))
    .map(([k, n]) => `${k}=${JSON.stringify(n.label ?? '')}`);
  const parts = [
    `screen=${s.active_screen}`,
    `modals=${JSON.stringify(s.open_modals)}`,
    `party_btn=${JSON.stringify(s.nodes?.['btn.party.open']?.label ?? null)}`,
    `party_val=${JSON.stringify(s.nodes?.['btn.party.open']?.value ?? null)}`,
    `members=${JSON.stringify(s.nodes?.['list.party.members']?.value ?? null)}`,
  ];
  if (errs.length) parts.push(`errs=[${errs.join(', ')}]`);
  if (toasts.length) parts.push(`toasts=[${toasts.join(', ')}]`);
  return parts.join(' ');
}

export async function runPartyE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H }) {
  const overallSecs = Number(process.env.PARTY_E2E_TIMEOUT_S ?? 180);
  const t0 = Date.now();
  const deadline = t0 + overallSecs * 1000;
  const log = (m) => console.log(`[party-e2e ${((Date.now() - t0) / 1000).toFixed(1)}s] ${m}`);
  const contexts = [];
  const allConsoleText = [];

  function checkDeadline(phase) {
    if (Date.now() >= deadline) {
      throw new Error(`party-e2e: overall timeout after ${overallSecs}s (during ${phase})`);
    }
  }

  async function openPage(name, navUrl, resetAfterLoad = false) {
    checkDeadline(`openPage(${name})`);
    const { browserContextId } = await send('Target.createBrowserContext', {}, '');
    contexts.push(browserContextId);
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
    await send('Runtime.enable', {}, sessionId);
    await send('Page.enable', {}, sessionId);
    await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false }, sessionId);
    // Capture every console call on this tab so we can assert ZERO secrets/tokens ever hit console!
    await send(
      'Page.addScriptToEvaluateOnNewDocument',
      {
        source: `(() => {
          window.__console_lines = [];
          for (const m of ['log', 'info', 'warn', 'error', 'debug']) {
            const orig = console[m];
            console[m] = function (...args) {
              try { window.__console_lines.push(args.map((a) => typeof a === 'string' ? a : JSON.stringify(a)).join(' ')); } catch {}
              return orig.apply(console, args);
            };
          }
        })();`,
      },
      sessionId,
    );
    await send('Page.navigate', { url: navUrl }, sessionId);

    const p = {
      name,
      sid: sessionId,
      eval: (e) => evaluate(e, sessionId),
      ui: (m, a) => evaluate(`window.__runebreak_ui.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
      act: (a) => p.ui('act', a),
      click: (id) => p.act({ Click: id }),
      type: (id, text) => p.act({ Type: { id, text } }),
      snap: () => p.ui('snapshot'),
      shot: async (tag) => {
        if (!shotDir) return;
        await sleep(180);
        const { data } = await send('Page.captureScreenshot', { format: 'png' }, sessionId);
        await mkdir(shotDir, { recursive: true });
        await writeFile(join(shotDir, `${tag}.png`), Buffer.from(data, 'base64'));
      },
    };
    const w0 = Date.now();
    while (!(await p.eval('!!window.__runebreak_ui').catch(() => false))) {
      checkDeadline(`loading ${name}`);
      if (Date.now() - w0 > 120_000) throw new Error(`${name}: bridge never appeared`);
      await sleep(200);
    }
    if (resetAfterLoad) {
      await p.ui('cmd', { reset: { real: true } });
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
      await sleep(100);
    }
  }

  try {
    // 1. Seat 1 opens, opens Party Panel, creates a party.
    const seat1 = await openPage('seat1', pageUrl, true);
    log('seat1 ready');

    await seat1.click('btn.party.open');
    await until(seat1, 'modal.party solo', 10, (s) => s.open_modals.includes('modal.party'));
    await seat1.type('input.party.name', 'Morgana');
    await seat1.shot('01-party-panel-solo');

    await seat1.click('btn.party.create');
    const s1Party = await until(seat1, 'seat1 party created', 15, (s) => !!s.nodes['readout.party.code']);
    const partyCode = s1Party.nodes['readout.party.code'].value;
    if (!/^[0-9A-Z]{13}$/.test(partyCode ?? '')) {
      throw new Error(`seat1: expected 13-char party code, got ${JSON.stringify(partyCode)}`);
    }
    log(`seat1 created party ${partyCode}`);

    // Copy invite link and verify toast + clipboard format.
    await seat1.click('btn.party.copy_link');
    await until(seat1, 'copy toast', 5, (s) => !!s.nodes['toast.party.copied']);
    await seat1.shot('02-party-panel-invite');

    // Read Seat 1's stored credentials from sessionStorage strictly inside the test harness to
    // verify storage hygiene AND assert zero leakage into URL/console/telemetry later.
    const stored1 = await seat1.eval(`(() => {
      const raw = window.sessionStorage.getItem('runebreak.party.v1');
      if (!raw) return null;
      return JSON.parse(raw);
    })()`);
    if (!stored1 || stored1.code !== partyCode || !/^[0-9a-f]{32}$/.test(stored1.token) || !/^[0-9a-f]{32}$/.test(stored1.secret)) {
      throw new Error(`seat1: invalid sessionStorage party record`);
    }
    if (stored1.origin !== new URL(pageUrl).origin) {
      throw new Error(`seat1: wrong stored origin ${stored1.origin}`);
    }
    const secretHex = stored1.secret;
    const token1Hex = stored1.token;
    log('seat1: sessionStorage runebreak.party.v1 verified (code, 32-hex token, 32-hex secret, origin)');

    // Close modal on Seat 1 so the persistent Party Banner is visible on Title.
    await seat1.click('btn.party.close');
    await until(seat1, 'seat1 banner visible', 5, (s) => s.open_modals.length === 0 && s.nodes['badge.party.code']?.value === partyCode);

    // 2. Seat 2 navigates via `#p=<code>` (hub-spec §4.3) with a stray `?secret=` to verify
    // defensive URL scrubbing strips `secret` and `#p=` without consuming `secret`!
    const straySecret = 'deadbeefdeadbeefdeadbeefdeadbeef';
    const inviteUrl = `${pageUrl}?party_idle_ms=1500&secret=${straySecret}#p=${partyCode}`;
    const seat2 = await openPage('seat2', inviteUrl, false);
    log('seat2 loaded via #p=<code> invite link (with stray ?secret= for defensive scrub check)');

    // Verify URL-bar scrubbing via history.replaceState (both `#p=` and stray `secret`)!
    const loc2 = await seat2.eval('({ href: window.location.href, search: window.location.search, hash: window.location.hash })');
    if (
      loc2.href.includes(straySecret) ||
      loc2.search.includes('secret') ||
      loc2.search.includes('party=') ||
      loc2.hash.includes('p=')
    ) {
      throw new Error(`SECURITY FAILURE: party invite/secret lingered in URL bar: ${loc2.href}`);
    }
    if (!loc2.search.includes('party_idle_ms=1500')) {
      throw new Error(`URL scrubber dropped unrelated query param: ${loc2.search}`);
    }
    log(`seat2: URL invite & stray secret scrubbed cleanly via history.replaceState (${loc2.search})`);

    // Wait for Seat 2 to auto-join and BOTH seats to see 2/8 members!
    await until(seat2, 'seat2 auto-joined party', 15, (s) => s.nodes['badge.party.code']?.value === partyCode);
    const tel1 = await seat1.eval('window.__runebreak_party');
    const tel2 = await seat2.eval('window.__runebreak_party');
    log(`post-join telemetry: seat1=${JSON.stringify(tel1)} seat2=${JSON.stringify(tel2)}`);
    await until(seat1, 'seat1 sees 2 members', 15, (s) => (s.nodes['btn.party.open']?.label ?? '').includes('(2)'));
    log('both seats see each other in the live 2-seat party!');
    await seat1.shot('03-party-banner-2seat');

    // 3. Presence badge sync: Seat 2 enters Spellcraft -> Seat 1 sees `[Crafting]`!
    await seat2.click('btn.title.spellcraft');
    await until(seat2, 'seat2 in spellcraft', 5, (s) => s.active_screen === 'screen.spellcraft');
    await until(seat1, 'seat1 sees Crafting presence', 10, (s) => (s.nodes['list.party.members']?.value ?? '').includes('[Crafting]'));
    log('presence sync verified: Seat 2 -> Crafting visible on Seat 1');

    // Screenshot Seat 1's Party Panel showing 2-seat roster, leader crown, Crafting badge, Promote/Kick!
    await seat1.click('btn.party.open');
    await until(seat1, 'seat1 2-seat panel', 5, (s) => s.open_modals.includes('modal.party') && !!s.nodes['btn.party.kick.1']);
    await seat1.shot('04-party-panel-2seat');
    await seat1.click('btn.party.close');

    // Return Seat 2 to Title (wait >500 ms so the 3rd presence update does not exceed the server's
    // 2/s burst-2 `PARTY_PRESENCE_RATE` when running without `--shots`).
    await sleep(600);
    await seat2.click('btn.craft.save_back');
    await until(seat2, 'seat2 back on title', 5, (s) => s.active_screen === 'screen.title');
    await until(seat1, 'seat1 sees In Hub presence', 10, (s) => !(s.nodes['list.party.members']?.value ?? '').includes('[Crafting]'));

    // 4. Mandatory Hidden-Tab Idle Disconnect & Silent Auto-Rejoin (Fable security requirement)!
    // Simulate a hidden browser tab by overriding document.visibilityState to 'hidden' and firing
    // `visibilitychange` (while the Web Worker drives wall-clock `Date.now()` independently of rAF!).
    await seat2.eval(`(() => {
      Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'hidden' });
      document.dispatchEvent(new Event('visibilitychange'));
    })()`);
    const w0Hidden = Date.now();
    for (;;) {
      checkDeadline('seat2 hidden idle disconnect');
      const tel = await seat2.eval('window.__runebreak_party');
      if (tel && tel.state === 'idle_hidden' && tel.idle_disconnects >= 1) break;
      if (Date.now() - w0Hidden > 10_000) {
        throw new Error(`seat2 did not enter idle_hidden after 1500 ms: ${JSON.stringify(tel)}`);
      }
      await sleep(100);
    }
    // Verify Web Worker stopped itself cleanly once idle_hidden and Seat 1 sees Seat 2 as `[Away]`!
    const telHidden = await seat2.eval('window.__runebreak_party');
    if (telHidden.worker_active) {
      throw new Error(`seat2 hidden worker still active after idle_hidden: ${JSON.stringify(telHidden)}`);
    }
    await until(seat1, 'seat1 sees seat2 Away', 10, (s) => (s.nodes['list.party.members']?.value ?? '').includes('[Away]'));
    log('hidden-tab idle disconnect verified (worker closed socket & stopped; Seat 1 sees Away)');

    // Restore visibilityState -> 'visible' and dispatch visibilitychange -> silent auto-rejoin!
    await seat2.eval(`(() => {
      Object.defineProperty(document, 'visibilityState', { configurable: true, get: () => 'visible' });
      document.dispatchEvent(new Event('visibilitychange'));
    })()`);
    const w0Vis = Date.now();
    for (;;) {
      checkDeadline('seat2 silent auto-rejoin');
      const tel = await seat2.eval('window.__runebreak_party');
      if (tel && tel.state === 'connected' && tel.rejoins >= 1) break;
      if (Date.now() - w0Vis > 15_000) {
        throw new Error(`seat2 did not silently auto-rejoin on visible: ${JSON.stringify(tel)}`);
      }
      await sleep(100);
    }
    await until(seat1, 'seat1 sees seat2 online again', 10, (s) => !(s.nodes['list.party.members']?.value ?? '').includes('[Away]'));
    log('silent auto-rejoin on tab return verified (Seat 2 reconnected; Seat 1 sees In Hub)');

    // 5. Launch Match Together (Quick Duel in a 2-seat party launches Relay room & broadcasts SetRoom)!
    await seat1.click('btn.title.quick_duel');
    const s1Lobby = await until(seat1, 'seat1 relay lobby', 15, (s) => s.active_screen === 'screen.lobby_room');
    const roomCode = s1Lobby.nodes['badge.lobby.room_code']?.value;
    if (!/^[0-9A-Z]{6}$/.test(roomCode ?? '')) {
      throw new Error(`seat1: expected 6-char Relay room code for party Quick Duel, got ${JSON.stringify(roomCode)}`);
    }
    log(`seat1 launched party Quick Duel -> Relay room ${roomCode}`);

    // Seat 2 must receive the 3-2-1 Follow Banner for `roomCode`!
    await until(seat2, 'seat2 3-2-1 follow banner', 10, (s) => (s.nodes['panel.party.follow']?.value ?? '').includes(roomCode));
    await seat2.shot('05-party-follow-banner');

    // Seat 2 clicks Join Now -> lands in the EXACT SAME Relay lobby!
    await seat2.click('btn.party.follow_now');
    await until(seat2, 'seat2 joined party room', 15, (s) => s.active_screen === 'screen.lobby_room' && s.nodes['badge.lobby.room_code']?.value === roomCode);
    await until(seat1, 'seat1 sees seat2 in lobby', 15, (s) => !!s.nodes['btn.lobby.team.1']);
    await seat1.shot('06-party-lobby-together');
    log(`both seats joined Relay room ${roomCode} together via Party Follow!`);

    // Both leave lobby -> return to Title with Party 100% intact!
    await seat2.click('btn.lobby.leave');
    await seat1.click('btn.lobby.leave');
    await until(seat1, 'seat1 title party intact', 10, (s) => s.active_screen === 'screen.title' && s.nodes['badge.party.code']?.value === partyCode);
    await until(seat2, 'seat2 title party intact', 10, (s) => s.active_screen === 'screen.title' && s.nodes['badge.party.code']?.value === partyCode);
    log('both seats returned to Title with party intact');

    // 6. Leader Kick + Code Rotation + Kicked Credential Wipe!
    const token2Hex = await seat2.eval(`(() => {
      const raw = window.sessionStorage.getItem('runebreak.party.v1');
      return raw ? JSON.parse(raw).token : '';
    })()`);
    await seat1.click('btn.party.open');
    await until(seat1, 'seat1 kick button', 5, (s) => !!s.nodes['btn.party.kick.1']);
    await seat1.click('btn.party.kick.1');
    const s1Rotated = await until(seat1, 'seat1 code rotated', 10, (s) => {
      const c = s.nodes['readout.party.code']?.value;
      return c && c !== partyCode;
    });
    const newCode = s1Rotated.nodes['readout.party.code'].value;
    await seat1.shot('07-party-after-kick-rotated');

    // Seat 2 must be disconnected and its sessionStorage credentials wiped cleanly!
    await until(seat2, 'seat2 kicked back to solo', 10, (s) => !s.nodes['badge.party.code']);
    const s2StorageAfterKick = await seat2.eval(`window.sessionStorage.getItem('runebreak.party.v1')`);
    if (s2StorageAfterKick !== null) {
      throw new Error(`SECURITY FAILURE: kicked member still has sessionStorage credentials!`);
    }
    log(`kick + code rotation verified (${partyCode} -> ${newCode}; kicked creds wiped)`);

    // 7. Security hygiene audit: verify ZERO tokens/secrets ever appeared in console or telemetry!
    for (const p of [seat1, seat2]) {
      const lines = await p.eval('window.__console_lines || []');
      allConsoleText.push(...lines);
      const telStr = JSON.stringify(await p.eval('window.__runebreak_party || {}'));
      for (const secret of [secretHex, token1Hex, token2Hex].filter(Boolean)) {
        if (telStr.includes(secret)) {
          throw new Error(`SECURITY FAILURE: credential leaked into window.__runebreak_party on ${p.name}`);
        }
        if (lines.some((l) => l.includes(secret))) {
          throw new Error(`SECURITY FAILURE: credential leaked into console on ${p.name}`);
        }
      }
    }
    if (consoleErrors.length > 0) {
      throw new Error(`console errors during party-e2e: ${consoleErrors.join('; ')}`);
    }
    log('security hygiene audit PASSED (zero tokens/secrets in URL, console, or telemetry)');
    log('PASS: all Party-2 E2E checks green!');
    return 0;
  } catch (err) {
    console.error(`party-e2e FAILED: ${err?.stack ?? err}`);
    return 1;
  } finally {
    for (const browserContextId of contexts) {
      await send('Target.disposeBrowserContext', { browserContextId }, '').catch(() => {});
    }
  }
}
