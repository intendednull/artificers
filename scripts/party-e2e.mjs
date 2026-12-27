// Real-relay party check (`scripts/ui-walk.mjs --party [--shots DIR]`).
//
// Proves every Party-2 functional & security requirement end to end in headless Chromium against
// the real Fly-compatible relay (`scripts/relay-local.sh` on :18080):
//  1. Seat 1 creates a party (`POST /api/parties` + `/ws/party?party=...`), verifies
//     `sessionStorage['artificers.party.v1']` credentials persisted (and NEVER logged to console).
//  2. Seat 1 copies invite link (`#p=<13-char-code>`, no secret leaked in share link!).
//  3. Seat 2 navigates to `?party_idle_ms=1500&secret=<stray-hex>#p=<13-char-code>` -> verifies
//     `history.replaceState` IMMEDIATELY strips `#p=` & any stray `secret` from `window.location`
//     before screenshots (defensive scrub, never accepting secrets from links), and Seat 2
//     joins Seat 1's party via `#p=<code>` only after accepting the invitation.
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
//     Seat 2 receives Kicked notice and its `sessionStorage['artificers.party.v1']` is wiped!
//  8. Zero tokens or secrets anywhere in console logs, URL bar, or `window.__artificers_party`!
//  9. Joining a third player's unrelated room never shares it with the party.
// 10. A visible idle player disconnects and reclaims their membership with local input.

import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { acceptWelcome, assertNoWelcome, browserClick, countWelcomeContacts } from './welcome-e2e.mjs';
import { assertLabHome } from './hub-e2e.mjs';

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function diag(s) {
  const notices = Object.keys(s.nodes ?? {}).filter(k => /^(err|toast)\./.test(k));
  return `screen=${s.active_screen} overlays=${s.open_modals.join(',')} notices=${notices.join(',')}`;
}

// Run inside each isolated browser context. Keep credential comparisons in the
// tab and return only booleans. Suppress invite and credential values even in
// verbose CDP output. Keep no transcript of original console arguments.
export function installAudit() {
  let leaked = false;
  const credential = /(?:^|[^\da-f])[\da-f]{32}(?![\da-f])/i;
  const codes = /\b(?:[0-9A-HJKMNP-TV-Z]{6}|[0-9A-HJKMNP-TV-Z]{13})\b/g;
  for (const method of ['log', 'info', 'warn', 'error', 'debug']) {
    const original = console[method];
    console[method] = function (...args) {
      const safe = args.map(arg => {
        let text;
        try { text = typeof arg === 'string' ? arg : JSON.stringify(arg); } catch { return '[object]'; }
        if (credential.test(text)) {
          leaked = true;
          return '[redacted]';
        }
        return text?.replace(codes, '[code]');
      });
      return original.apply(console, safe);
    };
  }
  const read = () => JSON.parse(sessionStorage.getItem('artificers.party.v1'));
  let initialToken;
  window.__partyAudit = () => {
    const record = read();
    const { nodes } = window.__artificers_ui.snapshot();
    const valid = record && record.origin === location.origin &&
      /^[0-9a-f]{32}$/.test(record.token) && /^[0-9a-f]{32}$/.test(record.secret) &&
      record.code === (nodes['badge.party.code']?.value ?? nodes['readout.party.code']?.value);
    if (valid && !initialToken) initialToken = record.token;
    const telemetry = JSON.stringify(window.__artificers_party ?? {});
    return {
      contacts: window.__welcomeContacts(),
      valid: !!valid,
      sameToken: !!record && initialToken === record.token,
      empty: record === null,
      clean: !leaked && !credential.test(telemetry) && !credential.test(location.href),
    };
  };
}

// Cover the on-screen invite and lobby codes before taking any optional screenshot.
export function coverCodes() {
  const ui = window.__artificers_ui.snapshot();
  // The active modal omits the underlying screen's bounds. A translucent
  // backdrop can still show its invite, so never capture a modal.
  if (ui.open_modals.length && !(ui.active_screen === 'screen.match_hud' && ui.open_modals.join() === 'modal.post_match')) return false;
  for (const id of ['badge.party.code', 'readout.party.code', 'badge.lobby.room_code', 'panel.party.follow']) {
    if (!ui.nodes[id]) continue;
    // Only the running match prompt has no room code. Keep the Watch button in view.
    if (id === 'panel.party.follow' && ui.nodes['btn.party.watch']?.bounds &&
        ui.nodes[id].value === 'Mara is in a match · You join the next one') continue;
    const b = ui.nodes[id].bounds;
    if (!b) return false;
    const mask = document.createElement('div');
    mask.className = 'party-qa-mask';
    Object.assign(mask.style, {
      position: 'fixed', pointerEvents: 'none', background: '#14181f', zIndex: '2147483647',
      left: b.x - 2 + 'px', top: b.y - 2 + 'px', width: b.w + 4 + 'px', height: b.h + 4 + 'px',
    });
    document.body.append(mask);
  }
  return true;
}

export async function runPartyE2e({ send, evaluate, pageUrl, shotDir, consoleErrors, W, H }) {
  const overallSecs = Number(process.env.PARTY_E2E_TIMEOUT_S ?? 180);
  const t0 = Date.now();
  const deadline = t0 + overallSecs * 1000;
  const log = (m) => console.log(`[party-e2e ${((Date.now() - t0) / 1000).toFixed(1)}s] ${m}`);
  const contexts = [];

  function checkDeadline(phase) {
    if (Date.now() >= deadline) {
      throw new Error(`party-e2e: overall timeout after ${overallSecs}s (during ${phase})`);
    }
  }

  async function assertBeforeChoice(p) {
    const audit = await p.audit();
    if (audit.contacts || !audit.empty || !audit.clean || await p.eval('!!window.__artificers_party?.in_party')) {
      throw Error('Party contact or membership before the player accepted the invitation');
    }
  }

  async function openPage(name, navUrl, { reset = false, party, displayName } = {}) {
    checkDeadline(`openPage(${name})`);
    const { browserContextId } = await send('Target.createBrowserContext', {}, '');
    contexts.push(browserContextId);
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
    await send('Runtime.enable', {}, sessionId);
    await send('Page.enable', {}, sessionId);
    await send('Emulation.setDeviceMetricsOverride', { width: W, height: H, deviceScaleFactor: 1, mobile: false }, sessionId);
    await send('Page.addScriptToEvaluateOnNewDocument', { source: `(${countWelcomeContacts})();(${installAudit})()` }, sessionId);
    await send('Page.navigate', { url: navUrl }, sessionId);

    const p = {
      name,
      sid: sessionId,
      eval: (e) => evaluate(e, sessionId),
      ui: (m, a) => evaluate(`window.__artificers_ui.${m}(${a === undefined ? '' : JSON.stringify(a)})`, sessionId),
      act: (a) => p.ui('act', a),
      click: (id) => p.act({ Click: id }),
      clickReal: browserClick({ send, evaluate, sid: sessionId }),
      type: (id, text) => p.act({ Type: { id, text } }),
      snap: () => p.ui('snapshot'),
      audit: () => p.eval('window.__partyAudit()'),
      shot: async (tag) => {
        if (!shotDir) return;
        await sleep(180);
        try {
          if (!await p.eval(`(${coverCodes})()`)) return;
          const { data } = await send('Page.captureScreenshot', { format: 'png' }, sessionId);
          await mkdir(shotDir, { recursive: true });
          await writeFile(join(shotDir, `${tag}.png`), Buffer.from(data, 'base64'));
        } finally {
          await p.eval("document.querySelectorAll('.party-qa-mask').forEach(m => m.remove())");
        }
      },
    };
    const w0 = Date.now();
    while (!(await p.eval('!!window.__artificers_ui && !document.getElementById("artificers-loading")').catch(() => false))) {
      checkDeadline(`loading ${name}`);
      if (Date.now() - w0 > 120_000) throw new Error(`${name}: bridge never appeared`);
      await sleep(200);
    }
    await acceptWelcome({
      send, evaluate, sid:sessionId, party, name:displayName,
      beforeChoice: () => assertBeforeChoice(p),
    });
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
      await sleep(100);
    }
  }

  async function openParty(p) {
    const home = await p.snap();
    assertLabHome(home, !!home.nodes['badge.party.code']);
    const simulator = await p.clickReal('station.hub.simulator');
    if (simulator.open_modals.join() !== 'modal.hub_simulator') throw Error('Expected the Simulator');
    const panel = await p.clickReal('btn.party.open');
    if (panel.open_modals.join() !== 'modal.party') throw Error('Party did not replace the Simulator');
  }

  // The walk gives each seat a distinct name so we can verify who returned.
  function roster(s, count) {
    const people = s.nodes['list.party.members']?.value?.split(' · ') ?? [];
    return people.length === count && people.every(row => row.endsWith('[In Hub]'))
      && people.some(row => row.includes('Morgana (You)'))
      && people.some(row => row.includes('Sable ['))
      && (count === 2 || people.some(row => row.includes('Visitor [')));
  }

  async function visitPrivateRoom(visitor, leader, peer) {
    await visitor.clickReal('station.hub.simulator');
    await visitor.clickReal('btn.title.create_room');
    await visitor.click('btn.create.confirm');
    const lobby = await until(visitor, 'private lobby', 15, s => s.active_screen === 'screen.lobby_room');
    const outside = lobby.nodes['badge.lobby.room_code']?.value;
    if (!/^[0-9A-Z]{6}$/.test(outside ?? '')) throw new Error('Private lobby did not open');
    await leader.clickReal('station.hub.simulator');
    await leader.clickReal('btn.title.join_room');
    await leader.type('input.join.room_code', outside);
    await leader.click('btn.join.confirm');
    await until(leader, 'visiting the outside room', 15, s => s.nodes['badge.lobby.room_code']?.value === outside);
    // SetPresence follows the room-join effects on the same party socket.
    // Wait for that positive signal before asserting the absence of an invite.
    await until(peer, 'leader visiting the lobby privately', 10, s => {
      if (s.nodes['panel.party.follow'] || s.active_screen !== 'screen.title'
          || JSON.stringify(s).includes(outside)) {
        throw new Error('Joining by code exposed the outside lobby to another party member');
      }
      return s.nodes['list.party.members']?.value?.includes('[In Lobby]');
    });
    await leader.click('btn.lobby.leave');
    await visitor.click('btn.lobby.leave');
    await until(visitor, 'private lobby exit', 10, s => s.active_screen === 'screen.title');
    await until(leader, 'leader leaves the outside lobby', 10, s => s.active_screen === 'screen.title');
    await until(peer, 'leader back in Lab', 10, s => s.nodes['list.party.members']?.value?.includes('Morgana [In Hub]'));
    log('outside lobby stayed private');
  }

  async function visibleIdle(visitor, leader, partyCode) {
    const localInput = async () => {
      // A real browser key event, with no bound game action.
      for (const type of ['keyDown', 'keyUp']) {
        await send('Input.dispatchKeyEvent', { type, key: 'Shift', code: 'ShiftLeft', windowsVirtualKeyCode: 16 }, visitor.sid);
      }
    };
    await send('Page.bringToFront', {}, visitor.sid);
    await openParty(visitor);
    await visitor.type('input.party.name', 'Visitor');
    await visitor.type('input.party.code', partyCode);
    await visitor.click('btn.party.join');
    await until(visitor, 'visitor membership', 15, s => s.nodes['readout.party.code']?.value === partyCode);
    await visitor.click('btn.party.close');
    await until(leader, 'third member online', 10, s => roster(s, 3));
    if (!(await visitor.audit()).valid) throw new Error('Missing visitor membership record');
    const start = Date.now();
    await localInput();
    const initial = await visitor.eval('window.__artificers_party');
    if (initial.visibility !== 'visible' || initial.visible_idle_ms !== 4000 || initial.hidden_idle_ms !== 300000) {
      throw new Error('Visible test timer setup failed or affected the hidden timer');
    }
    // The party continues receiving membership traffic and the page renders.
    // Neither should renew the idle timer. A scripted DOM event is not local input.
    await openParty(leader);
    await leader.click('toggle.party.open');
    await until(leader, 'temporarily closed invites', 5, s => s.nodes['toggle.party.open']?.selected === false);
    await leader.click('toggle.party.open');
    await until(leader, 'reopened invites', 5, s => s.nodes['toggle.party.open']?.selected === true);
    await leader.click('btn.party.close');
    await until(visitor, 'visible AFK disconnect', 14, async () => {
      const t = await visitor.eval(`(() => {
        window.dispatchEvent(new Event('input'));
        return window.__artificers_party;
      })()`);
      return t.visibility === 'visible' && t.afk && t.state === 'idle_hidden'
        && t.idle_disconnects > initial.idle_disconnects;
    });
    if (Date.now() - start < initial.visible_idle_ms) throw new Error('Party suspended before the visible idle deadline');
    await until(leader, 'visitor away', 15, s => s.nodes['list.party.members']?.value?.includes('Visitor [Away]'));
    const asleep = await visitor.eval('window.__artificers_party');
    if (asleep.state !== 'idle_hidden' || !(await visitor.audit()).sameToken) {
      throw new Error('Background activity resumed the party or lost membership');
    }
    await localInput();
    await until(visitor, 'local input resumes visitor', 15, async () => {
      const t = await visitor.eval('window.__artificers_party');
      return !t.afk && t.state === 'connected' && t.rejoins > initial.rejoins;
    });
    if (!(await visitor.audit()).sameToken) throw new Error('Visitor returned as a different member');
    await until(leader, 'all three online again', 10, s => roster(s, 3));
    await openParty(visitor);
    await visitor.click('btn.party.leave');
    await visitor.click('btn.party.close');
    await until(leader, 'two party members after explicit leave', 10, s => roster(s, 2));
    log('visible inactivity suspended the visitor until local input resumed the same membership');
  }

  async function namedInvite(visitor, leader, partyCode) {
    // This tab already chose a name and explicitly left the previous party.
    // Load a different path each time so Chromium creates a fresh document.
    const nav = async (path, code = partyCode) => {
      const url = new URL(pageUrl);
      url.pathname = path;
      url.hash = 'p=' + code;
      await visitor.eval('window.__welcomeOldDocument = true');
      await send('Page.navigate', { url:url.href }, visitor.sid);
    };
    const page = { send, evaluate, sid:visitor.sid };
    await nav('/');
    await acceptWelcome({...page, party:'returning', beforeChoice: () => assertBeforeChoice(visitor)});
    await until(visitor, 'named invitation accepted', 15, s => s.nodes['badge.party.code']?.value === partyCode);
    await until(leader, 'saved name arrived', 10, s => s.nodes['list.party.members']?.value?.includes('Visitor [In Hub]'));
    // An existing membership cannot authorize a different invitation. Decline
    // it, then check that the original trusted invitation still resumes silently.
    const other = partyCode === 'ABCDEFGHJKMNP' ? 'ABCDEFGHJKMNQ' : 'ABCDEFGHJKMNP';
    await nav('/index.html', other);
    const offline = async () => {
      if ((await visitor.audit()).contacts) throw Error('Switching party contacted a relay before consent');
    };
    await acceptWelcome({...page, party:'returning', decline:true, beforeChoice:offline});
    await offline();
    await nav('/');
    await assertNoWelcome(page);
    await until(visitor, 'existing party resumed silently', 15, s => s.nodes['badge.party.code']?.value === partyCode);
    if (!(await visitor.audit()).valid) throw Error('Silent party resume lost the membership');
    await openParty(visitor);
    await visitor.click('btn.party.leave');
    await visitor.click('btn.party.close');
    await until(leader, 'two members after returning invite test', 10, s => roster(s, 2));
  }

  try {
    // 1. Seat 1 opens, opens Party Panel, creates a party.
    const seat1 = await openPage('seat1', pageUrl, { reset:true });
    log('seat1 ready');

    await openParty(seat1);
    await seat1.type('input.party.name', 'Morgana');

    await seat1.click('btn.party.create');
    const s1Party = await until(seat1, 'seat1 party created', 15, (s) => !!s.nodes['readout.party.code']);
    const partyCode = s1Party.nodes['readout.party.code'].value;
    if (!/^[0-9A-Z]{13}$/.test(partyCode ?? '')) {
      throw new Error('Unexpected party code format');
    }
    log('seat1 created party');

    // Copy invite link and verify toast + clipboard format.
    await seat1.click('btn.party.copy_link');
    await until(seat1, 'copy toast', 5, (s) => !!s.nodes['toast.party.copied']);

    if (!(await seat1.audit()).valid) throw new Error('Invalid local membership record on seat1');
    log('seat1 membership stored for this origin');

    // Close modal on Seat 1 so the persistent Party Banner is visible on Title.
    await seat1.click('btn.party.close');
    await until(seat1, 'seat1 banner visible', 5, (s) => s.open_modals.length === 0 && s.nodes['badge.party.code']?.value === partyCode);

    // 2. Seat 2 navigates via `#p=<code>` (hub-spec §4.3) with a stray `?secret=` to verify
    // defensive URL scrubbing strips `secret` and `#p=` without consuming `secret`!
    const straySecret = 'deadbeefdeadbeefdeadbeefdeadbeef';
    const inviteUrl = `${pageUrl}${pageUrl.includes("?") ? "&" : "?"}party_idle_ms=1500&secret=${straySecret}#p=${partyCode}`;
    const seat2 = await openPage('seat2', inviteUrl, { party:'fresh', displayName:'Sable' });
    log('seat2 loaded via #p=<code> invite link (with stray ?secret= for defensive scrub check)');

    // Verify URL-bar scrubbing via history.replaceState (both `#p=` and stray `secret`)!
    const cleanUrl = await seat2.eval(`(() => {
      const params = new URLSearchParams(location.search);
      return !location.hash && !params.has('secret') && !params.has('party') && !params.has('p')
        && params.get('party_idle_ms') === '1500';
    })()`);
    if (!cleanUrl) throw new Error('Invite URL was not scrubbed or unrelated parameters were lost');
    log('seat2 invite scrubbed and test timeout preserved');

    // The accepted invitation must be reflected on both read-only Lab rosters.
    const joined = await until(seat2, 'seat2 joined party', 15, (s) => s.nodes['badge.party.code']?.value === partyCode);
    assertLabHome(joined, true);
    if (!(await seat2.audit()).valid) throw new Error('Invalid local membership record on seat2');
    const timeouts = await seat2.eval('window.__artificers_party');
    if (timeouts.hidden_idle_ms !== 1500 || timeouts.visible_idle_ms !== 300000) {
      throw new Error('Hidden override changed the visible idle deadline');
    }
    assertLabHome(await until(seat1, 'seat1 sees the chosen name', 15, s => roster(s, 2)), true);
    log('both seats see each other in the live 2-seat party!');
    await seat1.shot('03-party-banner-2seat');

    // 3. Presence badge sync: Seat 2 enters Spellcraft -> Seat 1 sees `[Crafting]`!
    await seat2.clickReal('station.hub.crafting');
    await until(seat2, 'seat2 in spellcraft', 5, (s) => s.active_screen === 'screen.spellcraft');
    await until(seat1, 'seat1 sees Crafting presence', 10, (s) => (s.nodes['list.party.members']?.value ?? '').includes('[Crafting]'));
    log('presence sync verified: Seat 2 -> Crafting visible on Seat 1');

    // Verify the panel offers the leader's controls for the second member.
    await openParty(seat1);
    await until(seat1, 'seat1 2-seat panel', 5, (s) => s.open_modals.includes('modal.party') && !!s.nodes['btn.party.kick.1']);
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
      const tel = await seat2.eval('window.__artificers_party');
      if (tel && tel.state === 'idle_hidden' && tel.idle_disconnects >= 1) break;
      if (Date.now() - w0Hidden > 10_000) {
        throw new Error(`seat2 did not suspend after the hidden deadline`);
      }
      await sleep(100);
    }
    // Verify Web Worker stopped itself cleanly once idle_hidden and Seat 1 sees Seat 2 as `[Away]`!
    const telHidden = await seat2.eval('window.__artificers_party');
    if (telHidden.worker_active) {
      throw new Error(`seat2 hidden worker still active after idle_hidden`);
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
      const tel = await seat2.eval('window.__artificers_party');
      if (tel && tel.state === 'connected' && tel.rejoins >= 1) break;
      if (Date.now() - w0Vis > 15_000) {
        throw new Error(`seat2 did not silently auto-rejoin on visible`);
      }
      await sleep(100);
    }
    await until(seat1, 'seat1 sees seat2 online again', 10, (s) => !(s.nodes['list.party.members']?.value ?? '').includes('[Away]'));
    log('silent auto-rejoin on tab return verified (Seat 2 reconnected; Seat 1 sees In Hub)');

    const url = new URL(pageUrl);
    url.searchParams.set('party_visible_idle_ms', '4000');
    const visitor = await openPage('visitor', url.href, { displayName:'Visitor' });
    await visitPrivateRoom(visitor, seat1, seat2);
    // Keep seat2's 300s visible-idle timer fresh on slow software-rendered hosts where the
    // visitor privacy and idle checks can take several minutes before the launch/follow stage.
    let nudge = 0;
    const keepVisible = async (p) => {
      nudge = (nudge + 1) % 2;
      const x = nudge ? 24 : 12;
      const y = nudge ? 18 : 12;
      await send('Input.dispatchMouseEvent', { type:'mouseMoved', x, y, buttons:0 }, p.sid);
    };
    await keepVisible(seat2);
    await visibleIdle(visitor, seat1, partyCode);
    await keepVisible(seat2);
    await namedInvite(visitor, seat1, partyCode);

    // 5. Launch Match Together (Quick Duel in a 2-seat party launches Relay room & broadcasts SetRoom)!
    const choices = await seat1.clickReal('station.hub.simulator');
    if (choices.open_modals.join() !== 'modal.hub_simulator') throw Error('Quick Duel requires the Simulator');
    await seat1.clickReal('btn.title.quick_duel');
    const s1Lobby = await until(seat1, 'seat1 relay lobby', 15, (s) => s.active_screen === 'screen.lobby_room');
    const roomCode = s1Lobby.nodes['badge.lobby.room_code']?.value;
    if (!/^[0-9A-Z]{6}$/.test(roomCode ?? '')) {
      throw new Error(`Unexpected Quick Duel relay room code format`);
    }
    log(`seat1 launched party Quick Duel`);

    // Seat 2 must receive the 3-2-1 Follow Banner for `roomCode`!
    const following = await until(seat2, 'seat2 3-2-1 follow banner', 10, (s) => (s.nodes['panel.party.follow']?.value ?? '').includes(roomCode));
    assertLabHome(following, true);
    await seat2.shot('05-party-follow-banner');

    // Seat 2 clicks Join Now -> lands in the EXACT SAME Relay lobby!
    await seat2.click('btn.party.follow_now');
    await until(seat2, 'seat2 joined party room', 15, (s) => s.active_screen === 'screen.lobby_room' && s.nodes['badge.lobby.room_code']?.value === roomCode);
    await until(seat1, 'seat1 sees seat2 in lobby', 15, (s) => !!s.nodes['btn.lobby.team.1']);
    await seat1.shot('06-party-lobby-together');
    log(`both seats joined the same relay room via Party Follow`);

    // Both leave lobby -> return to Title with Party 100% intact!
    await seat2.click('btn.lobby.leave');
    await seat1.click('btn.lobby.leave');
    await until(seat1, 'seat1 title party intact', 10, (s) => s.active_screen === 'screen.title' && s.nodes['badge.party.code']?.value === partyCode);
    await until(seat2, 'seat2 title party intact', 10, (s) => s.active_screen === 'screen.title' && s.nodes['badge.party.code']?.value === partyCode);
    log('both seats returned to Title with party intact');

    // 6. Leader kick, rotation and local credential wipe.
    await openParty(seat1);
    await until(seat1, 'seat1 kick button', 5, (s) => !!s.nodes['btn.party.kick.1']);
    await seat1.click('btn.party.kick.1');
    await until(seat1, 'seat1 code rotated', 10, (s) => {
      const c = s.nodes['readout.party.code']?.value;
      return c && c !== partyCode;
    });

    // Seat 2 must be disconnected and its sessionStorage credentials wiped cleanly!
    await until(seat2, 'seat2 kicked back to solo', 10, (s) => !s.nodes['badge.party.code']);
    if (!(await seat2.audit()).empty) throw new Error('Removed member retained party credentials');
    log('kick and invite rotation verified');

    for (const p of [seat1, seat2, visitor]) {
      if (!(await p.audit()).clean) throw new Error('Party credential exposure on ' + p.name);
    }
    if (consoleErrors.length > 0) throw new Error('Console errors during party walk: ' + consoleErrors.length);
    log('pass: party privacy, inactivity, presence, launch, follow and removal');
    return 0;
  } catch (err) {
    const message = String(err?.message ?? 'failed')
      .replace(/https?:\/\/[^\s]+/g, '[url]')
      .replace(/\b(?:[0-9a-fA-F]{32}|[0-9A-HJKMNP-TV-Z]{6}|[0-9A-HJKMNP-TV-Z]{13})\b/g, '[redacted]');
    console.error('party-e2e FAILED: ' + message);
    return 1;
  } finally {
    for (const browserContextId of contexts) {
      await send('Target.disposeBrowserContext', { browserContextId }, '').catch(() => {});
    }
  }
}
