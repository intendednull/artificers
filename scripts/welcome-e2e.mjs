// Real first-visit input for a fresh game document. All callers own an isolated
// Chromium profile. No profile writes, bridge actions or invite values in diagnostics.
import { strict as assert } from 'node:assert';
import { assertLabHome } from './hub-e2e.mjs';

const MODAL = 'modal.welcome';
const NAME = 'input.welcome.name';
const ENTER = 'btn.welcome.enter';
const GUEST = 'btn.welcome.guest';
const SOLO = 'btn.welcome.solo';
const NOTICE = 'readout.welcome.notice';
const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));

// Install before game scripts. Count even failed attempts, without keeping
// URLs, payloads, invitation codes or socket objects.
export function countWelcomeContacts() {
  let attempts = 0;
  window.__welcomeContacts = () => attempts;
  window.WebSocket = new Proxy(window.WebSocket, {
    construct(target, args) {
      attempts++;
      return Reflect.construct(target, args);
    },
  });
  window.fetch = new Proxy(window.fetch, {
    apply(target, self, args) {
      const url = new URL(args[0]?.url ?? args[0], location.href);
      if (/^\/api\/(parties|rooms)(\/|$)/.test(url.pathname)) attempts++;
      return Reflect.apply(target, self, args);
    },
  });
}

function tab({ send, evaluate, sid, mobile = false, timeoutMs = 60000 }) {
  const cdp = (method, params = {}) => send(method, params, sid);
  const read = expression => evaluate(expression, sid);
  const ui = method => read(`window.__artificers_ui.${method}()`);
  async function wait(readState, matches, why, timeout = timeoutMs) {
    const start = Date.now();
    do {
      const value = await readState();
      if (matches(value)) return value;
      await sleep(25);
    } while (Date.now() - start < timeout);
    throw Error('Timed out waiting for ' + why);
  }
  async function ready() {
    await wait(() => read('!!window.__artificers_ui && !document.getElementById("artificers-loading") && !window.__welcomeOldDocument').catch(() => false),
      Boolean, 'a new game document', 180000);
    return synced();
  }
  async function synced(frames = 2) {
    const first = await ui('view');
    await wait(() => ui('view'), v => v.synced && v.frame >= first.frame + frames, 'layout');
    return ui('snapshot');
  }
  async function point({ x, y }) {
    if (mobile) {
      const p = { id: 1, x: Math.round(x), y: Math.round(y), radiusX: 1, radiusY: 1 };
      await cdp('Input.dispatchTouchEvent', { type: 'touchStart', touchPoints: [{...p, force: 1}] });
      await synced();
      await cdp('Input.dispatchTouchEvent', { type: 'touchEnd', touchPoints: [{...p, force: 0}] });
    } else {
      await cdp('Input.dispatchMouseEvent', { type: 'mouseMoved', x, y });
      await synced();
      for (const type of ['mousePressed', 'mouseReleased']) {
        await cdp('Input.dispatchMouseEvent', { type, x, y, button: 'left', buttons: type === 'mousePressed' ? 1 : 0, clickCount: 1 });
        if (type === 'mousePressed') await synced();
      }
    }
    return synced();
  }
  async function hit(id) {
    const n = (await synced()).nodes[id];
    assert(n?.enabled && n.bounds?.w > 0 && n.bounds.h > 0, 'Missing active ' + id);
    return point({ x: n.bounds.x + n.bounds.w / 2, y: n.bounds.y + n.bounds.h / 2 });
  }
  async function key(key, code, vk, text) {
    for (const type of ['keyDown', 'keyUp']) {
      await cdp('Input.dispatchKeyEvent', { type, key, code, windowsVirtualKeyCode: vk,
        ...(type === 'keyDown' && text ? {text} : {}) });
    }
  }
  async function replace(value) {
    if (mobile) {
      assert(await read(`(() => {
        const input = document.getElementById('artificers-kb-input');
        if (!input || input !== document.activeElement) return false;
        input.select();
        return true;
      })()`), 'Welcome did not focus the phone keyboard');
      await cdp('Input.insertText', { text: value });
    } else {
      assert.equal((await ui('view')).focus, NAME, 'Name field did not take keyboard focus');
      const old = (await ui('snapshot')).nodes[NAME].value ?? '';
      for (const _ of old) await key('Backspace', 'Backspace', 8);
      for (const ch of value) {
        const code = /[a-z]/i.test(ch) ? 'Key' + ch.toUpperCase()
          : /[0-9]/.test(ch) ? 'Digit' + ch : ch === ' ' ? 'Space' : '';
        await key(ch, code, code ? ch.toUpperCase().charCodeAt(0) : 0, ch);
      }
    }
    return synced();
  }
  async function submit(byEnter, held) {
    if (byEnter) {
      if (!held) {
        await key('Enter', 'Enter', 13);
        return synced();
      }
      const enter = { key: 'Enter', code: 'Enter', windowsVirtualKeyCode: 13 };
      await cdp('Input.dispatchKeyEvent', { type: 'keyDown', ...enter });
      try {
        await synced(4);
        await cdp('Input.dispatchKeyEvent', { type: 'keyDown', ...enter, autoRepeat: true });
        return await synced(4);
      } finally {
        await cdp('Input.dispatchKeyEvent', { type: 'keyUp', ...enter });
      }
    }
    if (mobile) {
      const done = await read(`(() => {
        const r = document.getElementById('artificers-kb-done').getBoundingClientRect();
        return { x: r.left + r.width/2, y: r.top + r.height/2 };
      })()`);
      await point(done);
    }
    return hit(ENTER);
  }
  async function reload(url) {
    await read('window.__welcomeOldDocument = true');
    if (url) await cdp('Page.navigate', { url });
    else await cdp('Page.reload', { ignoreCache: true });
    return ready();
  }
  return { cdp, read, ui, wait, ready, synced, hit, key, replace, submit, reload };
}

/** Real pointer input for walks driving more than one isolated game tab. */
export function browserClick(options) {
  return tab(options).hit;
}

/** Use the guest option unless a test explicitly exercises a chosen name. */
export async function acceptWelcome(options) {
  const { name, byEnter, invalid, beforeChoice, checkpoint, evidence, party, decline } = options;
  const p = tab(options);
  await p.ready();
  const initial = await p.wait(() => p.ui('snapshot'),
    s => s.open_modals.at(-1) === MODAL && s.nodes[ENTER]?.bounds && (!party || s.nodes[SOLO]?.bounds),
    'the first visit prompt');
  assert.deepEqual(initial.open_modals, [MODAL], 'An invite opened before choosing a name');
  const notice = initial.nodes[NOTICE];
  assert(notice?.bounds && notice.value, 'Missing player visibility disclosure');
  if (party) {
    for (const word of [/name/i, /spellbook/i, /outfit/i, /record/i]) {
      assert(word.test(notice.value), 'Incomplete party disclosure');
    }
    assert(initial.nodes[SOLO]?.enabled, 'An invitation must have a solo option');
    // Exercise the actual boot delay before checking whether the party connected.
    await p.synced(7);
  } else {
    assert(/name/i.test(notice.value) && /replay/i.test(notice.value), 'Incomplete profile disclosure');
  }
  if (party === 'returning') {
    assert(initial.nodes[ENTER].enabled && !initial.nodes[NAME] && !initial.nodes[GUEST],
      'A returning player should see a join decision without a name question');
  } else {
    assert.equal(initial.nodes[NAME]?.value ?? '', '', 'The initial name must be blank');
    assert(initial.nodes[NAME]?.enabled && initial.nodes[NAME].bounds, 'Missing name input');
    assert.equal(initial.nodes[ENTER]?.enabled, false, 'Empty names must not be submitted');
    assert(initial.nodes[GUEST]?.enabled, 'The guest option must be usable immediately');
    assert.match(initial.nodes[GUEST].value ?? '', /^Artificer-\d{4}$/);
    if (!party) assert.equal(initial.nodes[GUEST].label, 'Keep guest name');
  }
  await checkpoint?.(initial);
  const eligible = new Set();
  async function observe(snap) {
    if (!evidence) return;
    const coverage = await p.ui('coverage');
    for (const id of [MODAL, ...Object.keys(snap.nodes).filter(id => id.includes('.welcome.'))]) {
      if (!coverage.unseen.includes(id)) evidence.visible.add(id);
      if (snap.nodes[id]?.enabled && coverage.unactivated.includes(id)) eligible.add(id);
    }
  }
  await observe(initial);
  let current = initial;
  if (decline && party === 'fresh') {
    await beforeChoice?.(initial);
    if (decline === 'escape') await p.key('Escape', 'Escape', 27);
    else await p.hit(SOLO);
    current = await p.synced(7);
    assert.deepEqual(current.open_modals, [MODAL], 'Declining a party skipped name selection');
    assert(!current.nodes[SOLO] && current.nodes[GUEST]?.label === 'Keep guest name');
    assert.equal(current.nodes[GUEST].value, initial.nodes[GUEST].value, 'Decline changed the guest');
    await checkpoint?.(current);
    await observe(current);
  }
  if (name !== undefined) {
    await p.hit(NAME);
    if (invalid) {
      const one = await p.replace('Z');
      assert(one.nodes[ENTER]?.enabled, 'A one-character name should enable entry');
      await observe(one);
      for (const bad of ['   ', '\u200b']) {
        const s = await p.replace(bad);
        assert.equal(s.nodes[ENTER]?.enabled, false, 'Blank or invisible name enabled entry');
        assert.deepEqual(s.open_modals, [MODAL], 'Invalid input dismissed the welcome prompt');
        await observe(s);
      }
      const long = await p.replace('SeventeenLettersX');
      assert(!long.nodes[ENTER]?.enabled || [...long.nodes[NAME].value].length <= 16,
        'A name over the character limit can be submitted');
    }
    current = await p.replace(name);
    assert.equal(current.nodes[NAME]?.value, name, 'The typed name did not reach the model');
    assert(current.nodes[ENTER]?.enabled, 'A valid name did not enable entry');
    assert(!current.nodes[NAME].tooltip && !(await p.ui('view')).tooltip?.startsWith(NAME),
      'A redundant name tooltip covers the question');
    await observe(current);
  }
  await beforeChoice?.(current);
  if (decline && party === 'returning') await p.hit(SOLO);
  else if (party === 'returning') await p.hit(ENTER);
  else if (name === undefined) await p.hit(GUEST);
  else await p.submit(byEnter, options.held);
  const result = await p.wait(() => p.ui('snapshot'),
    s => !s.open_modals.includes(MODAL), 'the chosen name to be accepted');
  if (evidence) {
    const after = await p.ui('coverage');
    for (const id of eligible) {
      if (!after.unactivated.includes(id) && !after.unseen.includes(id)) evidence.activated.add(id);
    }
  }
  return result;
}

export async function assertNoWelcome(options) {
  const p = tab(options);
  const first = await p.ready();
  const s = await p.synced(5);
  assert(!first.open_modals.includes(MODAL) && !s.open_modals.includes(MODAL),
    'An existing profile or reconnecting seat was prompted again');
  return s;
}

async function profileName(p, temporary = false) {
  const badge = 'badge.title.profile_preview';
  const home = await p.synced();
  assertLabHome(home);
  await p.hit('station.hub.simulator');
  const menu = await p.hit('btn.hub.menu');
  assert.deepEqual(menu.open_modals, ['modal.hub_menu']);
  assert(menu.nodes[badge]?.enabled && menu.nodes[badge].label === 'Profile',
    'Options lost the profile action');
  const profile = await p.hit(badge);
  assert.deepEqual(profile.open_modals, ['modal.settings']);
  assert(profile.nodes['tab.settings.profile']?.selected, 'Options did not open Profile');
  const saved = await p.wait(() => p.ui('snapshot'), s => {
    const label = s.nodes['readout.profile.summary']?.label ?? '';
    return temporary ? /Session only/i.test(label) : /Saved in this browser/.test(label);
  }, temporary ? 'temporary storage warning' : 'a completed local save');
  const name = saved.nodes['input.profile.display_name']?.value;
  assert(name && (home.nodes[badge].selected || name === home.nodes[badge].label), 'Lab and Profile show different names');
  assertLabHome(await p.hit('btn.settings.close'));
  return name;
}

// A reload resets the Rust walker's counters. Merge only first-visit IDs whose
// visibility and activation the real per-document Rust coverage reports proved.
export function mergeWelcomeCoverage(report, evidence) {
  if (!evidence) return report;
  const unseen = report.unseen.filter(id => !evidence.visible.has(id));
  const unactivated = report.unactivated.filter(id => !evidence.activated.has(id));
  const newActions = report.unseen.filter(id => evidence.activated.has(id)).length;
  const visible = report.visible + report.unseen.length - unseen.length;
  const actionable = report.actionable + newActions;
  const activated = report.activated + newActions + report.unactivated.length - unactivated.length;
  const pct = (n, total) => total ? Math.floor(n * 100 / total) : 100;
  const summary = `visible ${visible}/${report.registry} registered ids (${pct(visible,report.registry)}%), ` +
    `activated ${activated}/${actionable} actionable (${pct(activated,actionable)}%), ${report.exempt} exempt`;
  return { ...report, visible, actionable, activated, unseen, unactivated, summary };
}

export async function runWelcomeWalk({send, evaluate, mobile, W, H, pageUrl, safeArea, checkpoint, checkLayout, mainTarget}) {
  const evidence = {visible: new Set(), activated: new Set()};
  const main = {send, evaluate, mobile};
  const home = tab(main);
  const name = 'VesperInkCourier'; // 16 characters
  const arrived = await acceptWelcome({...main, name, byEnter:true, held:true, invalid:true, evidence, checkpoint});
  assertLabHome(arrived);
  assert.equal(await profileName(home), name);
  await home.reload();
  await assertNoWelcome(main);
  assert.equal(await profileName(home), name, 'Named profile did not survive reload');

  const {browserContextId} = await send('Target.createBrowserContext', {}, '');
  try {
    const {targetId} = await send('Target.createTarget', {url:'about:blank', browserContextId}, '');
    const {sessionId:sid} = await send('Target.attachToTarget', {targetId, flatten:true}, '');
    const isolated = {send, evaluate, mobile, sid, checkpoint:checkLayout};
    const other = tab(isolated);
    await other.cdp('Runtime.enable');
    await other.cdp('Page.enable');
    await other.cdp('Emulation.setDeviceMetricsOverride', {width:W,height:H,deviceScaleFactor:1,mobile});
    if (mobile) {
      await other.cdp('Emulation.setTouchEmulationEnabled', {enabled:true,maxTouchPoints:5});
      if (safeArea) await other.cdp('Emulation.setSafeAreaInsetsOverride', {insets:safeArea});
    }
    // A fresh room invite must wait behind the name prompt, then keep the
    // generated name when opening Join Room. Never submit a live room join.
    const invite = new URL(pageUrl);
    invite.searchParams.set('room', 'XYZ789');
    await other.cdp('Page.navigate', {url:invite.href});
    let offered;
    await acceptWelcome({...isolated, evidence, beforeChoice: s => { offered = s.nodes[GUEST].value; }});
    const join = await other.wait(() => other.ui('snapshot'),
      s => s.open_modals.at(-1) === 'modal.lobby_join' && s.nodes['btn.join.cancel']?.bounds,
      'the deferred room invite');
    assert.equal(join.nodes['input.join.room_code']?.value, 'XYZ789');
    const guest = join.nodes['input.join.player_name']?.value;
    assert.equal(guest, offered, 'The room did not receive the generated name the player chose');
    await other.hit('btn.join.cancel');
    assert.equal(await profileName(other), guest);
    await other.reload(pageUrl);
    await assertNoWelcome(isolated);
    assert.equal(await profileName(other), guest, 'Keep guest name did not persist');

    // A stored name is not consent to join a new party. Use a synthetic link on
    // the private static origin and check attempts even if a socket fails to open.
    await other.cdp('Page.addScriptToEvaluateOnNewDocument', {source: `(${countWelcomeContacts})()`});
    const party = new URL(pageUrl);
    party.pathname = '/';
    party.hash = 'p=ABCDEFGHJKMNP';
    await other.reload(party.href);
    const alone = async () => assert(await other.read(
      'window.__welcomeContacts() === 0 && !window.__artificers_party?.in_party && !sessionStorage.getItem("artificers.party.v1")'),
      'An invitation connected without consent');
    await acceptWelcome({...isolated, party:'returning', decline:true, evidence, beforeChoice:alone});
    await other.synced(7);
    await alone();
    assert.equal(await profileName(other), guest, 'Declining the invitation changed the profile');

    // The saved profile cannot be read in this document. Use the visible
    // confirmation button to exercise the pointer path too.
    await other.cdp('Page.addScriptToEvaluateOnNewDocument', {
      source: 'Object.defineProperty(window,"indexedDB",{get(){throw Error("Storage disabled for test")}})',
    });
    party.pathname = '/index.html';
    await other.reload(party.href);
    await acceptWelcome({...isolated, name:'Temp', party:'fresh', decline:'escape', beforeChoice:alone, evidence});
    assert.equal(await profileName(other, true), 'Temp');
    await alone();

    // A held name confirmation must leave an incoming invite at the
    // prefilled form. Only a fresh second press can submit that form.
    await other.reload(invite.href);
    await acceptWelcome({...isolated, name:'Rowan', byEnter:true, held:true});
    const waiting = await other.synced(5);
    assert.deepEqual(waiting.open_modals, ['modal.lobby_join']);
    assert.equal(waiting.nodes['input.join.player_name']?.value, 'Rowan');
    assert.equal(waiting.nodes['input.join.room_code']?.value, 'XYZ789');
    await alone();
  } finally {
    await send('Target.disposeBrowserContext', {browserContextId}, '');
    await send('Target.activateTarget', {targetId:mainTarget}, '');
  }
  for (const id of [NAME, ENTER, GUEST, SOLO]) {
    assert(evidence.activated.has(id), 'Rust coverage did not record first-visit activation of ' + id);
  }
  return evidence;
}
