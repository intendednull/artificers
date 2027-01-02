// Run with scripts/ui-walk.mjs --shared-lab [--long] [--shots DIR].
// Add --mobile --size 800x360 --safe-area 0,44,16,44 to invite a touch guest.
// SHARED_LAB_IDLE_MS=90000 leaves the watching friend idle, to see the idle rule end their visit.
// Three isolated guest profiles and a local relay. The bridges only report
// state. CDP dispatches the same pointer and keyboard events as a player.
import { mkdir, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { acceptWelcome, countWelcomeContacts } from './welcome-e2e.mjs';
import { installAudit, coverCodes } from './party-e2e.mjs';
import { matchKeepsRunning } from './feedback-e2e.mjs';
import { assertLabHome } from './hub-e2e.mjs';
import { describeTrace, installTrace } from './page-trace.mjs';
import { tapTouch } from './walk-input.mjs';
import { missingPartyControls } from './watching-e2e.mjs';

const HOME = 'screen.title';
const HUD = 'screen.match_hud';
const POST = 'modal.post_match';
const wait = ms => new Promise(resolve => setTimeout(resolve, ms));

// Only explicitly authored messages and allowlisted diagnostics reach the log.
// In particular, neither CDP exception descriptions nor UI text are safe here.
class WalkFailure extends Error {}
export function walkFailureReason(error) {
  if (error instanceof WalkFailure) return error.message;
  const name = /^(?:Type|Reference|Syntax|Range|URI)?Error$/.test(error?.name) ? error.name : 'Error';
  const line = String(error?.message ?? '').split(/[\r\n]/, 1)[0];
  const at = error?.stack?.match(/\/(\w[\w-]*\.mjs:\d+:\d+)\)?$/m)?.[1];
  // Page exceptions and arbitrary CDP text can contain the invite. Report the
  // operation or exception type, and the call site in the walk, in those cases.
  const safe = line.match(/^(?:Cannot access '[a-zA-Z_$][\w$]*' before initialization|[\w$.]+ is (?:not defined|not a function)|Cannot read properties of (?:undefined|null)(?: \(reading '\w+'\))?|CDP \w+\.\w+ timed out)$/)
    ?? line.match(/^(?:page: \w*Error|\w+\.\w+: (?:Target closed|Session closed|Invalid parameters|Execution context was destroyed|Cannot find context with specified id))/);
  return name + (safe ? ': ' + safe[0] : '') + (at ? ' at ' + at : '');
}

function requireState(ok, why) {
  if (!ok) throw new WalkFailure(why);
}

// Records why a page left its party or shared room: which side closed a socket and with what code,
// a hidden or idle tab, and long freezes. Paths only, never a query, code or message.
function recordConnections() {
  const seen = window.__connections = [];
  const note = (what) => { seen.push([Math.round(performance.now()), what]); if (seen.length > 200) seen.shift(); };
  window.WebSocket = new Proxy(window.WebSocket, {
    construct(target, args) {
      const ws = Reflect.construct(target, args);
      const kind = new URL(args[0], location.href).pathname.includes('part') ? 'party' : 'room';
      if (kind === 'room') (window.__roomSockets ??= []).push(ws);
      let last = performance.now(), ours = false;
      const close = ws.close.bind(ws);
      ws.close = (...a) => { if (!ours) note(kind + ' socket closed by the page'); ours = true; return close(...a); };
      ws.addEventListener('open', () => note(kind + ' socket open'));
      ws.addEventListener('message', () => { last = performance.now(); });
      ws.addEventListener('close', e => note(`${kind} socket ended, code ${e.code}, ${ours ? 'by the page' : 'by the other side'}, ${Math.round(performance.now() - last)} ms after its last message`));
      return ws;
    },
  });
  document.addEventListener('visibilitychange', () => { drawn = 0; note('tab ' + document.visibilityState); });
  // A freeze is a gap between drawn frames. Timers are no measure of it: the browser holds them back
  // for two seconds while keys arrive, and the game draws on. A hidden tab draws nothing.
  let before = '', drawn = 0;
  const frame = () => {
    const now = performance.now();
    if (drawn && now - drawn > 1500) note(`froze for ${Math.round(now - drawn)} ms`);
    drawn = now;
    requestAnimationFrame(frame);
  };
  requestAnimationFrame(frame);
  setInterval(() => {
    const p = window.__artificers_party ?? {}, room = window.__artificers_ui?.view()?.hub?.shared;
    const state = `party ${p.state}, idle ${!!p.afk}, idle disconnects ${p.idle_disconnects ?? 0}, room ${room ? `${room.kind} ${room.status}` : 'none'}`;
    if (state !== before) note(state);
    before = state;
  }, 200);
}

export async function runSharedLab({
  send, evaluate, pageUrl, shotDir, consoleErrors, W, H, long, meet = false, watching = false, live = false, mobile, safeArea, inspectLayout, lostPicture,
}) {
  const contexts = [];
  const pages = [];
  const start = Date.now();
  const deadline = start + (watching ? 900 : long ? 720 : 540) * 1000;
  const log = text => console.log(`[shared-lab ${((Date.now() - start) / 1000).toFixed(1)}s] ${text}`);
  let stage = 'boot';
  const phase = name => { stage = name; log(name); };
  let layouts = 0;

  // Use the normal walker checks against each tab's own CSS viewport. Limit
  // diagnostics to QA ids so error labels and party values stay in the page.
  function inspect(p, s) {
    if (!mobile) return;
    requireState(s.layout === (p.touch ? 'compact_touch' : 'desktop'), p.name + ' wrong layout');
    const issues = new Map();
    inspectLayout(s, p.width, p.height, safeArea, issues);
    const error = Object.keys(s.nodes).find(id => id.startsWith('err.'));
    const problem = error ?? issues.keys().next().value;
    const rect = problem?.startsWith('out:') && s.nodes[problem.slice(4)]?.bounds;
    requireState(!problem, p.name + ' ' + s.active_screen + ' layout or UI error: ' + problem
      + (rect ? ' ' + JSON.stringify(rect) + ' at ' + p.width + 'x' + p.height : ''));
    layouts++;
  }

  async function until(why, check, ms = 60000) {
    const limit = Math.min(deadline, Date.now() + ms);
    while (Date.now() < limit) {
      const result = await check();
      if (result) return result;
      // The game drops a party member after five minutes without input. A friend who only
      // watches still moves the mouse now and then.
      for (const p of pages) if (!p.touch && !p.idle && Date.now() - p.lastInput > 45000) await mouse(p, 'mouseMoved', 4, p.height / 2);
      await wait(75);
    }
    throw new WalkFailure('Timed out waiting for ' + why);
  }

  // No URLs, names, node values, codes, hashes or raw error messages in failures.
  async function diagnostics(page) {
    const state = await page.shared();
    const { active_screen, open_modals } = await page.snap();
    const id = name => /^(?:screen|modal)\.[a-z_]+$/.test(name) ? name : 'unknown';
    const info = { screen: id(active_screen), modals: open_modals.map(id) };
    const party = await page.eval('window.__artificers_party?.state');
    if (/^[a-z_]+$/.test(party)) info.party = party;
    if (state) {
      if (['lab', 'practice'].includes(state.kind)) info.kind = state.kind;
      if (['joining', 'seated', 'watching', 'stepped_out', 'failed'].includes(state.status)) {
        info.status = state.status;
      }
      for (const key of ['seat', 'peers', 'epoch', 'tick', 'casts', 'dummy_count', 'snapshot_joins']) {
        info[key] = Number.isSafeInteger(state[key]) ? state[key] : null;
      }
    }
    return info;
  }

  async function shot(page, tag) {
    if (!shotDir) return;
    try {
      const safe = await page.eval(`(() => {
        const ui = window.__artificers_ui;
        const s = ui.snapshot();
        if (!ui.view().synced || s.open_modals.length) return false;
        if (s.active_screen === 'screen.title' && window.__artificers_party?.in_party
            && !s.nodes['badge.party.code']?.bounds) return false;
        return (${coverCodes})();
      })()`);
      if (!safe) return;
      const { data } = await page.send('Page.captureScreenshot', { format: 'png' });
      await mkdir(shotDir, { recursive: true });
      await writeFile(join(shotDir, 'shared-' + tag + '-' + page.name + '.png'), Buffer.from(data, 'base64'));
    } finally {
      await page.eval("document.querySelectorAll('.party-qa-mask').forEach(m => m.remove())");
    }
  }

  async function open(name, invite, { temporary = false, touch = false, idleMs = 0, sameBrowser } = {}) {
    let browserContextId = sameBrowser?.context;
    if (!browserContextId) {
      ({ browserContextId } = await send('Target.createBrowserContext', {}, ''));
      contexts.push(browserContextId);
    }
    // A second tab of one profile gets its own window, or the first one would be hidden.
    const { targetId } = await send('Target.createTarget', { url: 'about:blank', browserContextId, ...(sameBrowser && { newWindow: true }) }, '');
    const { sessionId } = await send('Target.attachToTarget', { targetId, flatten: true }, '');
    const p = {
      name, touch, sid: sessionId, context: browserContextId, nextFinger: 2, lastInput: Date.now(), idle: idleMs > 0,
      width: mobile && !touch ? 1280 : W,
      height: mobile && !touch ? 720 : H,
      send: (method, args = {}) => {
        if (method.startsWith('Input.')) p.lastInput = Date.now();
        return send(method, args, sessionId);
      },
      eval: source => evaluate(source, sessionId),
      snap: () => p.eval('window.__artificers_ui.snapshot()'),
      frame: () => p.eval('window.__artificers_ui.view().frame'),
      shared: () => p.eval('window.__artificers_ui.view().hub.shared'),
      game: () => p.eval('window.__artificers_game.state()'),
    };
    await p.send('Runtime.enable');
    await p.send('Page.enable');
    const url = new URL(pageUrl);
    await p.send('Emulation.setDeviceMetricsOverride', {
      width: p.width, height: p.height, deviceScaleFactor: 1, mobile: touch,
    });
    if (touch) {
      url.searchParams.set('layout', 'compact_touch');
      await p.send('Emulation.setTouchEmulationEnabled', { enabled: true, maxTouchPoints: 5 });
      await p.send('Emulation.setSafeAreaInsetsOverride', { insets: safeArea });
    }
    if (idleMs) url.searchParams.set('party_visible_idle_ms', idleMs);
    if (invite) url.hash = 'p=' + invite;
    await p.send('Page.addScriptToEvaluateOnNewDocument', { source: `(${countWelcomeContacts})();(${recordConnections})();(${installTrace})()` });
    await p.send('Page.addScriptToEvaluateOnNewDocument', { source: `(${installAudit})()` });
    if (temporary) {
      // Trigger the guest profile's Session only badge, while leaving the
      // independent party and match storage available to the browser.
      await p.send('Page.addScriptToEvaluateOnNewDocument', {
        source: 'Object.defineProperty(window,"indexedDB",{get(){throw Error("Test profile unavailable")}})',
      });
    }
    await p.send('Page.navigate', { url: url.href });
    await until(name + ' first frame', () => p.eval(`
      !!window.__artificers_ui?.view()?.synced && !!window.__artificers_game?.state
    `).catch(() => false), 180000);
    pages.push(p);
    requireState(await p.eval('!location.hash && !window.__artificers_ui.view().manual_clock'),
      name + ' did not enter the live guest shell with a clean URL');
    const touchName = name === 'player' || sameBrowser ? 'Sunstone' : 'Moonstone';
    await acceptWelcome({ send, evaluate, sid: sessionId, mobile: touch,
      party: sameBrowser ? 'returning' : invite ? 'fresh' : undefined,
      name: sameBrowser ? undefined : touch || (watching && name === 'linked') ? touchName : temporary ? 'Skyglass' : undefined,
      checkpoint: s => inspect(p, s),
      beforeChoice: async () => requireState(await p.eval('window.__welcomeContacts() === 0'),
        name + ' initiated a connection before accepting the invitation'),
    });
    if (invite) {
      await until(name + ' membership', async () =>
        (await p.snap()).nodes['badge.party.code']?.value === invite && (await p.eval('window.__partyAudit()')).valid);
    }
    assertLabHome(await p.snap(), !!invite);
    if (touch) {
      const env = await p.eval(`({
        width: innerWidth, height: innerHeight, touches: navigator.maxTouchPoints,
        insets: window.__artificers_ui.view().safe_area
      })`);
      requireState(env.width === W && env.height === H && env.touches > 0 &&
        Object.keys(safeArea).every(k => safeArea[k] === env.insets?.[k]), 'Phone viewport or insets were not applied');
      await frames(p);
      const s = await p.snap();
      inspect(p, s);
      requireState(s.nodes['badge.party.code']?.value === invite && s.nodes['list.party.members']?.value?.includes(touchName + ' (You)'),
        'Touch guest did not join under the chosen name');
    }
    return p;
  }

  async function frames(page, count = 2) {
    const next = (await page.frame()) + count;
    await until(page.name + ' rendered input', () => page.eval(`(() => {
      const v = window.__artificers_ui.view();
      return v.synced && v.frame >= ${next};
    })()`));
  }

  const mouse = (p, type, x, y) => p.send('Input.dispatchMouseEvent', {
    type, x, y, button: type === 'mouseMoved' ? 'none' : 'left',
    buttons: type === 'mousePressed' ? 1 : 0, clickCount: type === 'mouseMoved' ? 0 : 1,
  });

  // A tap goes down and up at once: waiting for frames in between turned it into a long press on a slow page.
  // A drag keeps one finger from touchdown through release, including the held frame before a slingshot
  // drag. Never fall back to a mouse click.
  async function gesture(p, from, to) {
    const id = p.nextFinger++;
    const touch = (type, point) => p.send('Input.dispatchTouchEvent', {
      type,
      touchPoints: [{
        id, x: Math.round(point.x), y: Math.round(point.y), radiusX: 1, radiusY: 1,
        force: type === 'touchEnd' ? 0 : 1,
      }],
    });
    if (!to) return tapTouch(from, (type, [point]) => touch(type, point), () => frames(p));
    await touch('touchStart', from);
    try {
      await frames(p);
      await touch('touchMove', to);
      await frames(p);
    } finally {
      await touch('touchEnd', to);
    }
    await frames(p);
  }

  async function hit(p, id, skipIf, afterTap) {
    // Follow prompts may expire and automatic Ready can arrive while the cursor moves.
    const target = async () => {
      const s = await p.snap();
      if (skipIf?.(s)) return 'skip';
      const n = s.nodes[id];
      if (!(n?.enabled && n.bounds?.w > 0 && n.bounds.h > 0)) return false;
      if (id.includes('.party.')) {
        const missing = missingPartyControls(s);
        requireState(!missing.length, p.name + ' party controls missing ' + missing.join(', '));
      }
      inspect(p, s);
      return n.bounds;
    };
    if (p.touch) {
      const b = await until(p.name + ' ' + id, target);
      if (b === 'skip') return;
      await gesture(p, { x: b.x + b.w / 2, y: b.y + b.h / 2 });
      if (afterTap) await afterTap();
      inspect(p, await p.snap());
      return;
    }
    const maxRetries = 3;
    for (let tries = 0; ; tries++) {
      const b = await until(p.name + ' ' + id, target);
      if (b === 'skip') return;
      const x = b.x + b.w / 2, y = b.y + b.h / 2;
      await mouse(p, 'mouseMoved', x, y);
      await frames(p);
      const check = await until(p.name + ' stable ' + id, target);
      if (check === 'skip') return;
      if (check && x >= check.x && x < check.x + check.w && y >= check.y && y < check.y + check.h) {
        await mouse(p, 'mousePressed', x, y);
        try {
          await frames(p);
        } finally {
          await mouse(p, 'mouseReleased', x, y);
        }
        await frames(p);
        return;
      }
      const dx = Math.round((check.x + check.w / 2) - x);
      const dy = Math.round((check.y + check.h / 2) - y);
      log(`${p.name} ${id} moved before press (${tries + 1}/${maxRetries}): ` +
        `(${Math.round(b.x)},${Math.round(b.y)} ${Math.round(b.w)}x${Math.round(b.h)}) -> ` +
        `(${Math.round(check.x)},${Math.round(check.y)} ${Math.round(check.w)}x${Math.round(check.h)}, dx=${dx}, dy=${dy})`);
      requireState(tries < maxRetries, p.name + ' control moved before press: ' + id);
    }
  }

  async function type(p, id, value) {
    await hit(p, id);
    requireState(await p.eval('window.__artificers_ui.view().focus') === id, 'Text field did not take focus');
    const key = async (code, key, vk, text) => {
      const event = { code, key, windowsVirtualKeyCode: vk };
      await p.send('Input.dispatchKeyEvent', { ...event, type: 'keyDown', text });
      await p.send('Input.dispatchKeyEvent', { ...event, type: 'keyUp' });
    };
    for (const _ of (await p.snap()).nodes[id].value ?? '') await key('Backspace', 'Backspace', 8);
    for (const ch of value) await key((/\d/.test(ch) ? 'Digit' : 'Key') + ch.toUpperCase(), ch, ch.toUpperCase().charCodeAt(0), ch);
    await key('Tab', 'Tab', 9);
    await frames(p);
    requireState((await p.snap()).nodes[id]?.value === value, 'Typing into a field failed');
  }
  const renameBook = (p, value) => type(p, 'input.craft.book_name', value);

  async function seated(group, kind, previous) {
    return until(`${group.length} seats in ${kind}`, async () => {
      const states = await Promise.all(group.map(p => p.shared()));
      if (!states.every(s => s?.kind === kind && s.status === 'seated' &&
          Number.isInteger(s.seat) && s.seat >= 0 && s.peers === group.length)) return false;
      if (new Set(states.map(s => s.seat)).size !== group.length) return false;
      const epoch = states[0].epoch;
      requireState(Number.isInteger(epoch) && states.every(s => s.epoch === epoch && Number.isInteger(s.tick)),
        kind + ' epoch or clock disagreement');
      if (previous) {
        requireState(epoch === previous.epoch, kind + ' epoch changed unexpectedly');
        if (states.some(s => s.tick <= previous.tick)) return false;
      }
      return states;
    }, 90000);
  }

  // Require a NEW shared checkpoint. A hash from before the click or from
  // another epoch would not prove the mutation reached other players.
  async function checkpoint(group, kind, initial) {
    const epoch = initial[0].epoch;
    const after = Math.max(...initial.map(s => s.tick));
    const tick = await until(kind + ' common hash', async () => {
      const states = await Promise.all(group.map(p => p.shared()));
      requireState(states.every((s, i) => s?.kind === kind && s.epoch === epoch
        && s.status === initial[i].status && s.seat === initial[i].seat && s.peers === initial[i].peers),
        kind + ' changed during the hash check');
      for (const sample of states[0].hashes) {
        if (!Number.isSafeInteger(sample.tick) || sample.tick <= after) continue;
        const common = states.map(s => s.hashes.find(h => h.tick === sample.tick));
        if (common.some(h => !h)) continue;
        requireState(typeof sample.hash === 'string' && /^(0x)?[a-f\d]+$/i.test(sample.hash)
          && common.every(h => h.hash === sample.hash), kind + ' hash mismatch at tick ' + sample.tick);
        return sample.tick;
      }
    }, 90000);
    log(`${kind}: ${group.length} clients agree at tick ${tick}`);
    return { epoch, tick };
  }

  async function agree(group, kind, previous) {
    return checkpoint(group, kind, await seated(group, kind, previous));
  }

  async function chargedShot(p) {
    if (p.touch) {
      const s = await p.snap();
      inspect(p, s);
      const w = p.width - safeArea.left - safeArea.right;
      const h = p.height - safeArea.top - safeArea.bottom;
      // Clear of the left joystick, party banner, station labels and HUD.
      const x = safeArea.left + w * (s.active_screen === HOME ? 0.72 : 0.58);
      const y = safeArea.top + h * (s.active_screen === HOME ? 0.4 : 0.44);
      await gesture(p, { x, y }, { x: x - 64, y: y + 24 });
      return;
    }
    const [x, y] = [p.width * 0.63, p.height * 0.34];
    await mouse(p, 'mouseMoved', x, y);
    await frames(p);
    await mouse(p, 'mousePressed', x, y);
    try {
      await frames(p, 5);
    } finally {
      await mouse(p, 'mouseReleased', x, y);
    }
  }

  async function openParty(p) {
    await hit(p, 'station.hub.simulator');
    await hit(p, 'btn.party.open');
    const tapped = Date.now();
    await until(p.name + ' Party panel after one press', async () =>
      (await p.snap()).open_modals.join() === 'modal.party', 5000);
    await frames(p);
    const missing = missingPartyControls(await p.snap());
    requireState(!missing.length, p.name + ' party panel missing ' + missing.join(', '));
    log(p.name + ' Party panel open ' + (Date.now() - tapped) + ' ms after the press');
  }

  async function enterPractice(p) {
    await hit(p, 'station.hub.simulator');
    await hit(p, 'btn.title.sandbox');
    await until('Practice controls', async () => {
      const s = await p.snap();
      return s.active_screen === HUD && s.nodes['btn.sandbox.craft']?.enabled;
    });
  }

  async function joinPracticeFromParty(p) {
    await until('friend already in Practice', async () =>
      (await p.snap()).nodes['list.party.members']?.value?.includes('[Practice]'));
    await openParty(p);
    await hit(p, 'btn.party.join_practice');
    await until('joined Practice with the party window closed', async () => {
      const s = await p.snap();
      return s.active_screen === HUD && !s.open_modals.length && s.nodes['btn.sandbox.craft']?.enabled;
    });
  }

  async function leavePractice(p) {
    await hit(p, 'btn.hud.pause');
    await hit(p, 'btn.pause.forfeit');
    await until('return to Lab', async () => (await p.snap()).active_screen === HOME);
  }

  // Walk out of Practice's left edge (#f3f2ed49). The shared room must seat the player inside
  // the Lab door, not at the usual start where the friend who stayed is standing.
  async function walkOutOfPractice(p) {
    const key = (type, k) => p.send('Input.dispatchKeyEvent', {
      type, code: 'Key' + k, key: k.toLowerCase(), windowsVirtualKeyCode: k.charCodeAt(0),
      ...(type === 'keyDown' && { text: k.toLowerCase() }),
    });
    const home = async () => (await p.snap()).active_screen === HOME;
    await key('keyDown', 'A');
    try {
      // Hover over the sluice gate and out of the sand basin, landing in between to refill.
      const limit = Date.now() + 60000;
      while (!await home()) {
        requireState(Date.now() < limit, 'Never got out of Practice by its left edge');
        await key('keyDown', 'W');
        await wait(1200);
        await key('keyUp', 'W');
        await wait(1500);
      }
    } finally {
      await key('keyUp', 'W');
      await key('keyUp', 'A');
    }
    const x = await until('a seat in the shared Lab', () => p.eval(`(() => {
      const { shared, player_pos } = window.__artificers_ui.view().hub;
      return shared?.kind === 'lab' && shared.status === 'seated' && player_pos?.[0];
    })()`));
    requireState(x > 380 && x < 490, 'The shared Lab placed the player at x ' + x + ', not by the door');
    log('walked out of Practice to the shared Lab door, x ' + x);
    await shot(p, 'lab-door');
  }

  async function connected(group) {
    await until('party membership on all pages', async () => {
      const online = await Promise.all(group.map(p => p.eval(`(() => {
        const party = window.__artificers_party;
        return party?.in_party && party.state === 'connected' && party.member_count === ${group.length}
          && window.__partyAudit().sameToken;
      })()`)));
      return online.every(Boolean);
    });
  }

  async function labWitness(p, before) {
    const snap = await until('one member in the Lab and two in Practice', async () => {
      const [s, lab] = await Promise.all([p.snap(), p.shared()]);
      const roster = s.nodes['list.party.members']?.value ?? '';
      return s.active_screen === HOME && !s.open_modals.length && s.nodes['badge.party.code']?.bounds
        && roster.includes('(You) [Lab]') && roster.match(/\[Practice\]/g)?.length === 2
        && lab?.kind === 'lab' && lab.status === 'seated' && lab.seat === before.seat
        && lab.epoch === before.epoch && lab.peers === 1 && lab.tick > before.tick && s;
    });
    inspect(p, snap);
    await shot(p, 'lab-while-others-practice');
  }

  // A quick Shift-drag in shared Practice: painted here, seen there, and no spell goes off.
  async function paintInPractice(painter, peer, baseline) {
    const group = [painter, peer];
    const look = () => Promise.all(group.map(async (p) => ({
      ...await p.eval(`(({paint_ops, paint_mat_cells}) => ({paint_ops, paint_mat_cells}))(window.__artificers_game.state())`),
      casts: (await p.shared()).casts,
    })));
    const before = await look();
    const key = (type) => painter.send('Input.dispatchKeyEvent', {
      type, key: 'Shift', code: 'ShiftLeft', windowsVirtualKeyCode: 16, modifiers: type === 'keyUp' ? 0 : 8,
    });
    const pointer = (type, across, buttons) => painter.send('Input.dispatchMouseEvent', {
      type, x: painter.width * across, y: painter.height * 0.34, modifiers: 8,
      button: buttons || type === 'mouseReleased' ? 'left' : 'none', buttons, clickCount: type === 'mouseMoved' ? 0 : 1,
    });
    await key('rawKeyDown');
    try {
      await pointer('mouseMoved', 0.4, 0);
      await frames(painter);
      await pointer('mousePressed', 0.4, 1);
      await frames(painter);
      for (const across of [0.5, 0.6]) {
        await pointer('mouseMoved', across, 1);
        await frames(painter);
      }
      await pointer('mouseReleased', 0.6, 0);
      await frames(painter);
    } finally {
      await key('keyUp');
    }
    const after = await until('painted cells on both pages', async () => {
      const now = await look();
      return now[0].paint_ops > before[0].paint_ops
        && now.every((s, i) => s.paint_mat_cells >= before[i].paint_mat_cells + 50) && now;
    });
    requireState(after.every((s, i) => s.casts === before[i].casts), 'Painting fired a spell');
    log(`painted line: ${after.map((s, i) => s.paint_mat_cells - before[i].paint_mat_cells).join(' and ')} more cells on the two pages`);
    return agree(group, 'practice', baseline);
  }

  async function editInPractice(editor, peer, baseline) {
    const group = [editor, peer];
    const stepOut = async () => {
      await hit(editor, 'btn.sandbox.craft');
      return until('editor stepping out of Practice', async () => {
        const [a, b] = await Promise.all([editor.shared(), peer.shared()]);
        if (a?.kind !== 'practice' || a.status !== 'stepped_out' || a.seat !== null || a.peers !== 1 ||
            b?.kind !== 'practice' || b.status !== 'seated' || b.peers !== 1) return false;
        requireState(a.epoch === baseline.epoch && b.epoch === baseline.epoch, 'Opening the editor reset Practice');
        return [a, b];
      });
    };
    const alone = await stepOut();
    await hit(editor, 'btn.craft.add_book');
    await renameBook(editor, 'starfall');
    await shot(peer, 'crafting-spot');
    await hit(peer, 'btn.hud.spell.0');
    await chargedShot(peer);
    await until('peer cast received with the editor open', async () => {
      const [a, b] = await Promise.all([editor.shared(), peer.shared()]);
      return a?.status === 'stepped_out' && a.casts > alone[0].casts && b?.casts > alone[1].casts;
    });
    const walk = 'toggle.sandbox.walk_dummies';
    // The switch alone proves little: the dummies have to walk, on both pages, and to stop again.
    const places = () => Promise.all(group.map(async p => (await p.shared())?.dummy_x ?? []));
    await hit(peer, walk);
    await until('peer started the Practice walkers', async () => (await peer.snap()).nodes[walk]?.selected);
    await hit(peer, 'btn.sandbox.spawn_dummy');
    const changed = await until('dummy visible to the stepped-out editor', async () => {
      const [a, b] = await Promise.all([editor.shared(), peer.shared()]);
      return a?.status === 'stepped_out' && b?.status === 'seated' && b.tick > alone[1].tick &&
        a.epoch === baseline.epoch && b.epoch === baseline.epoch && a.peers === 1 && b.peers === 1 &&
        b.dummy_count > alone[1].dummy_count && a.dummy_count === b.dummy_count && [a, b];
    });
    const before = await places();
    requireState(before.every(xs => xs.length), 'No dummy in Practice');
    const walked = await until('dummies walking on both pages', async () => {
      const now = await places();
      const far = now.map((xs, i) => Math.max(...xs.map((x, k) => Math.abs(x - (before[i][k] ?? x)))));
      return far.every(d => d >= 10) && far;
    });
    log(`dummies walked ${walked.join(' and ')} px on the two pages`);
    const active = await checkpoint(group, 'practice', changed);
    const draft = await editor.snap();
    requireState(draft.active_screen === 'screen.spellcraft' && draft.nodes['input.craft.book_name']?.value === 'starfall',
      'Peer input interrupted the draft');
    await hit(editor, 'btn.craft.save_back');
    const saved = await agree(group, 'practice', active);
    await until('walker setting on return from editing', async () => (await editor.snap()).nodes[walk]?.selected);
    await hit(editor, walk);
    await until('peer saw the walker stop', async () => (await peer.snap()).nodes[walk]?.selected === false);
    await until('dummies standing still on both pages', async () => {
      const [ticks, was] = [await Promise.all(group.map(p => p.shared())), await places()];
      await until('half a second of Practice', async () => (await Promise.all(group.map(p => p.shared())))
        .every((s, i) => s?.tick >= ticks[i].tick + 30));
      return JSON.stringify(await places()) === JSON.stringify(was);
    });
    await stepOut();
    requireState((await editor.snap()).nodes['input.craft.book_name']?.value === 'starfall',
      'Saved book did not reopen in Practice');
    await renameBook(editor, 'draft');
    await hit(editor, 'btn.craft.cancel');
    await hit(editor, 'btn.discard.confirm');
    const returned = await seated(group, 'practice', saved);
    requireState(returned.every(s => s.dummy_count === changed[1].dummy_count),
      'A book edit replaced another player’s Practice world');
    return checkpoint(group, 'practice', returned);
  }

  async function playMatch([host, first, second]) {
    const members = [host, first, second];
    const inLobby = s => s.active_screen === 'screen.lobby_room';
    await hit(host, 'station.hub.simulator');
    await hit(host, 'btn.title.quick_duel');
    // Both pages may already have followed the three-second countdown.
    await Promise.all([first, second].map(p => hit(p, 'btn.party.follow_now', inLobby)));
    const lobbies = await until('three relay players', async () => {
      const states = await Promise.all(members.map(p => p.snap()));
      return states.every(s => inLobby(s) && s.nodes['list.lobby.players']?.value?.startsWith('3/')
        && s.nodes['badge.lobby.transport']?.value?.includes('Relay')) && states;
    });
    const codes = lobbies.map(s => s.nodes['badge.lobby.room_code']?.value);
    requireState(codes[0] && codes.every(c => c === codes[0]), 'Party members split across match lobbies');
    await Promise.all(members.map(p => hit(p, 'btn.lobby.toggle_ready',
      s => s.nodes['btn.lobby.toggle_ready']?.selected)));
    await Promise.all(members.map(p => p.eval('window.__trace.watch()')));
    await hit(host, 'btn.lobby.start_match');
    const playing = await until('three distinct active match seats', async () => {
      const states = await Promise.all(members.map(p => p.game()));
      if (!states.every(g => g.running && g.sandbox === false && g.your_seats?.length === 1)) return false;
      return new Set(states.map(g => g.your_seats[0])).size === 3 && states;
    });
    const turn = await until('first human turn', async () => {
      const states = await Promise.all(members.map(p => p.game()));
      const active = states.findIndex(g => g.driver === 'human' && g.phase === 'Action' && g.player_alive);
      return active >= 0 && members[active];
    });
    // `cast_seq` skips ticks a page replays to catch up, so only the caster's own count is sure.
    // The turn's hash shows that the cast reached everyone and did the same thing there.
    const states = () => Promise.all(members.map(p => p.game()));
    const seat = members.indexOf(turn);
    const show = all => all.map((g, i) => `${members[i].name} casts ${playing[i].cast_seq}->${g.cast_seq} turn ${g.turn} tick ${g.tick} hashes ${g.hashes}`).join('; ');
    await chargedShot(turn);
    await until('the cast on the page that made it', async () =>
      (await turn.game()).cast_seq > playing[seat].cast_seq, 15000).catch(async e => { log(show(await states())); throw e; });
    const after = await until('all three clients agreeing on the turn with the cast', async () => {
      const all = await states();
      return all.every(g => g.hashes > 0 && g.hashes === all[0].hashes) && all;
    }).catch(async e => { log(show(await states())); throw e; });
    requireState(after[0].hash && after.every(g => g.hash === after[0].hash), 'The three clients disagree after the match cast');
    log(show(after));
    for (const p of members) for (const line of describeTrace(await p.eval('window.__trace'))) log(`  ${p.name} ${line}`);
    log('three-seat match cast confirmed');
    // In a three-way match the first conceding player gets an early result
    // while the other two still play. Keep that page on its result until all finish.
    for (const p of [second, first]) {
      const finished = s => s.open_modals.includes(POST);
      for (const id of ['btn.hud.pause', 'btn.pause.forfeit', 'btn.forfeit.confirm']) {
        await hit(p, id, finished);
      }
      await until(p.name + ' result', async () => finished(await p.snap()));
    }
    await until('everyone at post-match', async () =>
      (await Promise.all(members.map(p => p.snap()))).every(s => s.open_modals.includes(POST)));
    await Promise.all(members.map(p => hit(p, 'btn.post.main_menu')));
    await connected(members);
    const homes = await until('party intact after the match', async () => {
      const snapshots = await Promise.all(members.map(p => p.snap()));
      return snapshots.every(s => s.active_screen === HOME && !s.open_modals.length
        && s.nodes['list.party.members']?.value?.match(/\[Lab\]/g)?.length === members.length)
        && snapshots;
    });
    for (const s of homes) assertLabHome(s, true);
  }

  // Everyone in view must have everyone's body in the same room within a few seconds.
  const MEET_MS = Number(process.env.MEET_MS ?? 10000);
  const meetings = [];
  async function meeting(group, why, since = Date.now()) {
    const states = await seated(group, 'lab');
    const ms = Date.now() - since;
    meetings.push([why, ms]);
    log(`${why}: ${group.length} see each other after ${(ms / 1000).toFixed(1)}s`);
    await checkpoint(group, 'lab', states);
    for (const p of group) await labels(p, group.length - 1, []);
  }
  // Builds from before the labels have no report of them; the live game may be one.
  const hasLabels = p => p.eval('Array.isArray(window.__artificers_ui.view().hub_friends)');
  // `bodies` friends with a name over the head, and one ghost for each status in `ghosts`.
  async function labels(p, bodies, ghosts, busy = []) {
    if (!await hasLabels(p)) return;
    const list = await until(`${p.name} labels: ${bodies} friends here, ghosts [${ghosts}], busy [${busy}]`, async () => {
      const all = await p.eval('window.__artificers_ui.view().hub_friends');
      const notes = ghost => all.filter(f => f.ghost === ghost && f.note).map(f => f.note).sort().join();
      return all.filter(f => !f.ghost).length === bodies && all.filter(f => f.ghost).length === ghosts.length
        && notes(true) === [...ghosts].sort().join() && notes(false) === [...busy].sort().join() && all;
    }, 50000);
    for (const [i, a] of list.entries()) {
      requireState(a.w > 8 && a.h > 8 && a.x >= 0 && a.x + a.w <= p.width && a.y >= 0 && a.y + a.h <= p.height,
        p.name + ' has a label outside the screen');
      requireState(!list.slice(i + 1).some(b => a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h),
        p.name + ' has labels over each other');
    }
  }
  // Another tab in the same window hides the page, as when somebody switches tabs.
  async function whileHidden(p, run) {
    const { targetInfo } = await send('Target.getTargetInfo', {}, p.sid);
    const { browserContextId, targetId } = targetInfo;
    const cover = await send('Target.createTarget', { url: 'about:blank', browserContextId }, '');
    await send('Target.activateTarget', { targetId: cover.targetId }, '');
    await until(p.name + ' hidden', () => p.eval('document.visibilityState === "hidden"'));
    try {
      await run();
    } finally {
      await send('Target.closeTarget', { targetId: cover.targetId }, '');
      await send('Target.activateTarget', { targetId }, '');
    }
    await until(p.name + ' in view again', () => p.eval('document.visibilityState === "visible"'));
  }
  async function reload(group) {
    await Promise.all(group.map(p => p.eval('window.__oldPage = true')));
    await Promise.all(group.map(p => p.send('Page.reload', {})));
    await Promise.all(group.map(p => until(p.name + ' after its reload', () => p.eval(`
      !window.__oldPage && !!window.__artificers_ui?.view()?.synced && !document.getElementById('artificers-loading')
        && !!document.querySelector('canvas')
    `).catch(() => false), 180000)));
    const at = Date.now();
    for (const p of group) requireState(!(await p.snap()).open_modals.includes('modal.welcome'),
      p.name + ' was asked for a name again after a reload');
    return at;
  }
  async function meetFriends() {
    phase('create a party');
    const host = await open('host');
    await openParty(host);
    await hit(host, 'btn.party.create');
    const invite = await until('party creation', async () => (await host.snap()).nodes['readout.party.code']?.value);
    requireState(/^[0-9A-Z]{13}$/.test(invite), 'Invalid party invitation');
    await hit(host, 'btn.party.close');

    if (lostPicture) {
      const { watchingTab } = await import('./lost-picture-walk.mjs');
      phase('one browser joins with two tabs');
      const player = await open('player', invite, { touch: mobile });
      const tab = await open('tab', invite, { touch: mobile, sameBrowser: player });
      const raw = async (p, tag, data) => {
        if (!shotDir) return;
        await mkdir(shotDir, { recursive: true });
        await writeFile(join(shotDir, `shared-${tag}-${p.name}.png`), Buffer.from(data, 'base64'));
      };
      await watchingTab({ host, player, tab, send, until, hit, phase, shot: Object.assign((p, tag) => shot(p, tag), { raw }),
        frames, chargedShot, live, mouse, log, gaveUp: lostPicture === 'gave-up', oneTab: lostPicture === 'one-tab', back: lostPicture.startsWith('way-back') && lostPicture, races: lostPicture === 'tab-races', pageUrl });
      return 0;
    }

    phase('a friend joins by link');
    const linked = await open('linked', invite, { touch: mobile });
    await meeting([host, linked], 'by link');

    // Keep the watcher on the phone and give the returning player a real
    // touch layout too. The earlier meeting already exercised joining by code.
    if (live && watching && mobile) {
      const player = await open('player', invite, { touch: true });
      await meeting([host, linked, player], 'second touch guest');
      return watchMatch([host, linked, player]);
    }

    phase('a friend joins by code');
    const coded = await open('coded');
    await openParty(coded);
    await type(coded, 'input.party.code', invite);
    await hit(coded, 'btn.party.join');
    const typed = Date.now();
    const all = [host, linked, coded];
    // The party window closes by itself once the code is accepted.
    await meeting(all, 'by code', typed);
    await shot(host, 'meet-code');

    if (!meet && watching) return watchMatch(all);
    if (await hasLabels(host)) {
      phase('a friend at the Anvil has a status');
      await hit(linked, 'station.hub.crafting');
      await labels(host, 2, [], ['Anvil']);
      await shot(host, 'meet-crafting');
      await hit(linked, 'btn.craft.cancel');
      await labels(host, 2, []);

      phase('a friend in Practice is a named ghost');
      await enterPractice(linked);
      await labels(host, 1, ['Practice']);
      await shot(host, 'meet-practice');
      await leavePractice(linked);
      await meeting(all, 'back from Practice');

      phase('a friend with a hidden tab stays as a ghost');
      await whileHidden(linked, async () => {
        const since = Date.now();
        await labels(host, 1, ['Away']);
        await labels(coded, 1, ['Away']);
        await shot(host, 'meet-hidden');
        // The room takes a hidden player's place after 30 s. Stay away for longer than that.
        await wait(Math.max(0, 35000 - (Date.now() - since)));
        await labels(host, 1, ['Away']);
        log(`hidden for ${((Date.now() - since) / 1000).toFixed(0)}s, still a named ghost to both friends`);
      });
      await meeting(all, 'back from a hidden tab');
    }

    if (!mobile) {
      phase('back from a finished match');
      await playMatch(all);
      await meeting(all, 'after a match');
    }

    for (const [why, group] of [['a guest reloads', [linked]], ['the host reloads', [host]],
      ['two reload at once', [linked, coded]], ['all reload at once', all]]) {
      phase(why);
      await meeting(all, why, await reload(group));
    }
    await shot(coded, 'meet-reload');
    if (mobile) await shot(linked, 'meet-phone');
    const slow = meetings.filter(([, ms]) => ms > MEET_MS);
    requireState(!slow.length, 'Friends took too long to appear: ' + slow.map(([why, ms]) => `${why} ${ms} ms`).join(', '));
    requireState(!consoleErrors.length, 'Browser console errors: ' + consoleErrors.length);
    if (watching) return watchMatch(all);
    log('pass');
    return 0;
  }

  async function watchMatch([host, spectator, guest]) {
    const { runWatching } = await import('./watching-e2e.mjs');
    await runWatching({ host, spectator, guest, until, hit, phase, shot, inspect, requireState,
      chargedShot, reload, frames, openParty, mobile, safeArea, gesture, live, mouse });
    requireState(!consoleErrors.length, 'Errors while watching');
    log('pass');
    return 0;
  }

  try {
    if (meet || watching) return await meetFriends();
    phase('create party on the local relay');
    const host = await open('host');
    requireState(await host.shared() === null, 'Fresh solo guest already has a shared session');
    await openParty(host);
    await hit(host, 'btn.party.create');
    const invite = await until('party creation', async () => (await host.snap()).nodes['readout.party.code']?.value);
    requireState(/^[0-9A-Z]{13}$/.test(invite), 'Invalid party invitation');
    await hit(host, 'btn.party.close');

    phase('join with a temporary profile');
    const first = await open('first', invite, { temporary: true, idleMs: Number(process.env.SHARED_LAB_IDLE_MS ?? 0) });
    const duo = [host, first];
    const pair = await agree(duo, 'lab');
    requireState((await first.snap()).nodes['badge.title.profile_preview']?.label === 'Session only',
      'Temporary guest did not use the session-only profile');
    await hit(first, 'station.hub.simulator');
    await hit(first, 'btn.hub.menu');
    await hit(first, 'badge.title.profile_preview');
    requireState((await first.snap()).nodes['tab.settings.profile']?.selected, 'Options did not open Profile');
    const nickname = (await first.snap()).nodes['input.profile.display_name']?.value;
    const roster = (await host.snap()).nodes['list.party.members']?.value;
    requireState(nickname && roster?.includes(nickname + ' [') && !/Session only|Reload to update/.test(roster),
      'Party roster exposed a storage warning instead of the guest name');
    await hit(first, 'btn.settings.close');

    if (long) {
      phase('wait for the snapshot join boundary');
      await until('both Lab clocks past 1,800 ticks', async () =>
        (await Promise.all(duo.map(p => p.shared()))).every(s => s?.epoch === pair.epoch && s.tick > 1800), 180000);
    }
    phase('three seated guests and a blocked cast in the workshop');
    const second = await open(mobile ? 'phone' : 'second', invite, { touch: mobile });
    const all = [host, first, second];
    const initial = await seated(all, 'lab', pair);
    if (mobile) {
      await connected(all);
      const joined = await host.snap();
      requireState(joined.nodes['list.party.members']?.value?.includes('Moonstone [Lab]'),
        'Host did not see the phone guest in the Lab');
      inspect(host, joined);
    }
    if (long) requireState(initial[2].snapshot_joins > 0, 'Third player did not install a donor snapshot');
    await chargedShot(second);
    const lab = await agree(all, 'lab', pair);
    const afterAttempt = await seated(all, 'lab', lab);
    requireState(afterAttempt.every((s, i) => s.casts === initial[i].casts && s.dummy_count === 0),
      'A shot or target appeared in the shared workshop');
    await shot(first, 'lab');
    if (mobile) await shot(second, 'lab');

    phase('two enter Practice while one stays in the Lab');
    await enterPractice(host);
    await seated([first, second], 'lab', lab);
    const [soloPractice] = await seated([host], 'practice');
    await joinPracticeFromParty(second);
    const [staying] = await seated([first], 'lab', lab);
    const practice = await agree([host, second], 'practice', soloPractice);
    await labWitness(first, staying);
    if (mobile) await connected(all);
    await shot(second, 'practice');
    await matchKeepsRunning({
      send, evaluate: (source) => host.eval(source), sid: host.sid,
      tick: async () => (await host.shared()).tick, capture: () => shot(host, 'practice-feedback'),
    }).catch(() => { throw new WalkFailure('The feedback form did not say that shared Practice keeps running'); });
    log('the feedback form says shared Practice keeps running');
    phase('paint a line that the peer sees');
    const painted = await paintInPractice(host, second, practice);
    phase('edit a book while a peer adds a dummy');
    const edited = await editInPractice(host, second, painted);
    if (mobile) {
      const [stillHere] = await seated([first], 'lab', staying);
      requireState(stillHere.seat === staying.seat && stillHere.casts === staying.casts,
        'Practice changed the independent Lab session');
      await connected(all);
      await shot(second, 'practice-after-edit');
    }

    phase('return from Practice independently');
    await (second.touch ? leavePractice : walkOutOfPractice)(second);
    const [continuing] = await seated([host], 'practice', edited);
    let waiting = await agree([first, second], 'lab', staying);
    if (mobile) {
      phase('phone rejoins Practice and plays on after the host exits');
      await enterPractice(second);
      const [watching] = await seated([first], 'lab', waiting);
      const rejoined = await agree([host, second], 'practice', continuing);
      await leavePractice(host);
      const [alone] = await seated([second], 'practice', rejoined);
      waiting = await agree(duo, 'lab', watching);
      await chargedShot(second);
      await until('phone cast after a Practice host exit', async () => {
        const s = await second.shared();
        return s?.kind === 'practice' && s.status === 'seated' && s.peers === 1
          && s.epoch === alone.epoch && s.tick > alone.tick && s.casts > alone.casts;
      });
      await connected(all);
      await leavePractice(second);
    } else {
      await leavePractice(host);
    }
    await agree(all, 'lab', waiting);
    await hit(host, 'station.hub.simulator');
    requireState((await host.snap()).nodes['readout.sim.loadout']?.value === 'starfall',
      'Discarding the draft changed the equipped book');
    await hit(host, 'btn.hub.back');

    if (mobile) {
      phase('phone leaves voluntarily while the other two stay');
      await connected(all);
      await openParty(second);
      await hit(second, 'btn.party.leave');
      await hit(second, 'btn.party.close');
      await connected(duo);
      for (const p of duo) {
        const s = await p.snap();
        inspect(p, s);
        requireState(s.nodes['badge.party.code']?.value === invite &&
          !s.nodes['list.party.members']?.value?.includes('Moonstone'),
          'Ordinary leave changed the invitation or kept the departing member');
      }
    } else {
      phase('launch a relay match and return to the Lab');
      await playMatch(all);
      await agree(all, 'lab');

      phase('remove one guest and verify invite rotation');
      await openParty(host);
      await hit(host, 'btn.party.kick.2');
      await until('rotated invite', async () => {
        const code = (await host.snap()).nodes['readout.party.code']?.value;
        return code && code !== invite && (await first.snap()).nodes['badge.party.code']?.value === code;
      });
      await hit(host, 'btn.party.close');
    }
    await until('departing player back in a local Lab', () => second.eval(`(() => {
      const ui = window.__artificers_ui;
      const lab = ui.view().hub;
      return lab.active && lab.lab_loaded && lab.shared === null && !ui.snapshot().nodes['badge.party.code']
        && window.__partyAudit().empty;
    })()`));
    // The same no-cast rule applies after a party disconnect.
    const afterLeave = await seated(duo, 'lab');
    const localCasts = await second.eval('window.__artificers_ui.view().hub.casts');
    await chargedShot(second);
    requireState((await second.eval('window.__artificers_ui.view().hub.casts')) === localCasts,
      'Departure re-enabled casts in the local workshop');
    const isolated = await checkpoint(duo, 'lab', afterLeave);
    const peers = await seated(duo, 'lab', isolated);
    requireState(await second.shared() === null && peers.every((s, i) => s.casts === afterLeave[i].casts),
      'Departing guest remained connected to the shared Lab');
    for (const page of all) {
      const audit = await page.eval('window.__partyAudit()');
      requireState(audit.clean && (page === second ? audit.empty : audit.valid), 'Party privacy check failed');
    }
    requireState(!consoleErrors.length, 'Browser console errors: ' + consoleErrors.length);
    if (mobile) log(`${layouts} layout checks, no overlaps or UI errors`);
    for (const page of all) {
      const froze = (await page.eval('window.__connections')).filter(([, what]) => what.startsWith('froze'));
      log(`${page.name} freezes over 1.5 s: ` + (froze.map(([ms, what]) => `${what.slice(10)} at ${(ms / 1000).toFixed(0)}s`).join(', ') || 'none'));
    }
    log('pass');
    return 0;
  } catch (e) {
    log('FAIL during ' + stage + ': ' + walkFailureReason(e));
    for (const p of pages) {
      const info = await diagnostics(p).catch(() => ({ unavailable: true }));
      log(p.name + ' ' + JSON.stringify(info));
      for (const [ms, what] of (await p.eval('window.__connections').catch(() => [])).slice(-14)) log(`  ${p.name} at ${(ms / 1000).toFixed(1)}s: ${what}`);
      await shot(p, 'failure').catch(() => {});
    }
    return 1;
  } finally {
    for (const browserContextId of contexts) {
      await send('Target.disposeBrowserContext', { browserContextId }, '').catch(() => {});
    }
  }
}
