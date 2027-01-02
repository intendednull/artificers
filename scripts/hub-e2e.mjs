// scripts/ui-walk.mjs --hub [--mobile] [--size WxH] [--shots DIR]
// The walk starts on the real guest's first page load. Use CDP for all actions.
// Bridge queries only read the rendered UI, coverage and live simulation.
import { strict as assert } from 'node:assert';
import { approachAnvil } from './walk-input.mjs';

// The walker serves the static distribution from an ephemeral origin. Count attempts,
// including failed requests, from before navigation through the return from Practice.
// Retain no request URLs, headers, bodies or WebSocket frames.
export function monitorHubNetwork(pageUrl) {
  const origin = new URL(pageUrl).origin;
  let documentSeen = false, sockets = 0, unexpected = 0;
  return {
    observe({ method, params }) {
      if (method === 'Network.webSocketCreated') sockets++;
      if (method !== 'Network.requestWillBeSent') return;
      const req = params.request;
      const url = new URL(req.url);
      if (url.protocol === 'data:' || url.protocol === 'blob:') return;
      if (req.url === pageUrl) documentSeen = true;
      const asset = /\.(?:html|js|wasm|css|svg|ico|png|webp|woff2?|ttf|m4a|ogg|opus)$/.test(url.pathname)
        || url.pathname === '/music/manifest.json' || url.pathname === '/sfx/manifest.json';
      if (url.origin !== origin || req.method !== 'GET' || !asset || url.pathname.startsWith('/api/')) unexpected++;
    },
    check() {
      assert(documentSeen, 'Network observation missed the initial page load');
      assert.equal(sockets, 0, 'Guest opened a WebSocket during local play');
      assert.equal(unexpected, 0, 'Guest requested a service or external resource during local play');
    },
  };
}

const HOME = 'screen.title';
const SIMULATOR = 'modal.hub_simulator';
const MENU = 'modal.hub_menu';
const PROFILE = 'badge.title.profile_preview';
const DUEL = 'btn.title.quick_duel';
const SIM_ACTIONS = [DUEL, 'btn.title.sandbox', 'btn.title.create_room', 'btn.title.join_room',
  'btn.title.replay_import', 'btn.party.open', 'btn.hub.menu'];
const STATIONS = [
  ['customize', 'btn.title.wardrobe', 'screen.pixel_wardrobe', 'btn.wardrobe.cancel'],
  ['crafting', 'btn.title.spellcraft', 'screen.spellcraft', 'btn.craft.cancel'],
  ['worlds', 'btn.title.world_canvas', 'screen.world_canvas', 'btn.canvas.exit'],
  ['simulator', 'btn.hub.simulator', HOME, 'btn.hub.back'],
];

// Keep diagnostics to QA IDs. Home nodes can carry invites and display names.
export function assertLabHome(s, inParty = false) {
  assert.equal(s.active_screen, HOME);
  assert.deepEqual(s.open_modals, []);
  assert(!s.nodes['dock.hub.quick'], 'Lab still shows the quick dock');
  const preview = s.nodes[PROFILE];
  assert(preview?.enabled === false && preview.value, 'Lab profile must be a read-only preview');
  const stations = STATIONS.map(([name]) => 'station.hub.' + name);
  stations.push('station.hub.practice');
  for (const id of stations) assert(s.nodes[id]?.enabled, 'Missing Lab station ' + id);
  for (const [id, n] of Object.entries(s.nodes)) {
    if (stations.includes(id)) continue;
    if (id === 'btn.feedback.open') continue;
    // The signs of a first visit.
    if (id === 'btn.hub.practice' || id === 'btn.hub.combos') continue;
    if (s.nodes['panel.party.follow'] && ['btn.party.follow_now', 'btn.party.follow_cancel'].includes(id)) continue;
    assert(!id.startsWith('btn.') && !id.startsWith('station.') && !['Button', 'Toggle'].includes(n.role),
      'Unexpected control on the Lab floor: ' + id);
  }
  for (const id of ['badge.party.code', 'list.party.members']) {
    assert(inParty ? s.nodes[id]?.value : !s.nodes[id], 'Wrong Lab party readout: ' + id);
  }
}

export async function runHubWalk({
  ui, evaluate, synced, click, mouse, center, keyEvent, press, touchDispatch, nextFinger, sleep,
  mobile, W, H, checkpoint, network, safeArea, enterFallback,
}) {
  const view = () => ui('view');
  const game = () => evaluate('window.__artificers_game?.state()');
  const ready = v => v.synced && v.hub?.active && v.hub.lab_loaded && v.hub.player_pos;
  let fallback = false;
  async function until(read, test, why, timeout = 15000) {
    const start = Date.now();
    for (;;) {
      const state = await read();
      if (test(state)) return state;
      if (Date.now() - start > timeout) {
        const { hub } = await view();
        throw Error(`Waiting for ${why}: position=${hub?.player_pos}, nearest=${hub?.nearest_station}`);
      }
      await sleep(24);
    }
  }
  let lastHit;
  async function screen(id, modal) {
    await synced();
    const s = await ui('snapshot');
    assert.equal(s.active_screen, id, 'Wrong screen after ' + lastHit);
    assert.deepEqual(s.open_modals, modal ? [modal] : [], 'Unexpected overlay');
    if (id === HOME && !modal) {
      assertLabHome(s);
      for (const [name] of STATIONS) bounds(s, 'station.hub.' + name);
    }
    if (modal === SIMULATOR) {
      assert(s.nodes['readout.sim.loadout']?.value, 'Missing Practice book');
      for (const action of [...SIM_ACTIONS, 'btn.hub.back']) bounds(s, action);
    } else if (id === HOME) {
      for (const action of SIM_ACTIONS) assert(!s.nodes[action], action + ' bypassed the Simulator');
    }
    if (modal === MENU) {
      for (const action of ['btn.hub.back', 'btn.hub.reset_lab', 'btn.title.settings', 'btn.global.mute',
        PROFILE, ...STATIONS.map(([, shortcut]) => shortcut)]) bounds(s, action);
    }
    await checkpoint(s);
    return s;
  }
  async function home() {
    if (!fallback) await until(view, ready, 'live Lab');
    return screen(HOME);
  }
  function bounds(s, id) {
    const n = s.nodes[id];
    assert(n?.enabled && n.bounds, `Missing enabled control ${id}`);
    return n.bounds;
  }
  async function hit(id, dx = 0, dy = 0) {
    lastHit = id;
    const p = center(bounds(await ui('snapshot'), id));
    const point = { x: p.x + dx, y: p.y + dy };
    if (!mobile) return click(point);
    // On a busy phone waiting for a layout round-trip while the finger
    // is down can turn a tap into a 500 ms tooltip hold. Dispatch the
    // release on the next frame, then wait for the resulting layout.
    const finger = { id: nextFinger(), ...point };
    await touchDispatch('touchStart', [finger]);
    await evaluate('new Promise(done => requestAnimationFrame(() => done(true)))');
    await touchDispatch('touchEnd', [finger]);
    await synced();
  }
  async function closeStation([name, , target, close]) {
    const s = await screen(target, name === 'simulator' ? SIMULATOR : undefined);
    if (mobile && (name === 'customize' || name === 'worlds')) {
      assert(s.nodes['panel.mobile.editor_gate'], `${name} skipped the phone editor gate`);
    }
    await hit(mobile && name === 'customize' ? 'btn.wardrobe.save_back' : close);
    await home();
  }
  async function options() {
    await hit('station.hub.simulator');
    await screen(HOME, SIMULATOR);
    await hit('btn.hub.menu');
    return screen(HOME, MENU);
  }
  async function checkProfile() {
    const preview = (await home()).nodes[PROFILE];
    const menu = await options();
    assert(menu.nodes[PROFILE].enabled && menu.nodes[PROFILE].label === 'Profile', 'Missing Profile in Lab options');
    await hit(PROFILE);
    const settings = await screen(HOME, 'modal.settings');
    assert(settings.nodes['tab.settings.profile']?.selected, 'Profile did not open its own tab');
    const savedName = settings.nodes['input.profile.display_name']?.value;
    assert(savedName && (preview.selected || savedName === preview.label), 'Options changed the player name');
    await hit('btn.settings.close');
    await home();
  }
  async function quickDuel() {
    await hit('station.hub.simulator');
    await screen(HOME, SIMULATOR);
    await hit(DUEL);
    const lobby = await until(() => ui('snapshot'), s => s.active_screen === 'screen.lobby_room'
      && s.nodes['btn.lobby.toggle_ready']?.enabled, 'Quick Duel lobby');
    assert.deepEqual(lobby.open_modals, [], 'Quick Duel left a panel open');
  }
  async function hold(code, test, why) {
    await keyEvent('keyDown', code);
    try {
      await until(view, v => ready(v) && test(v.hub), why);
    } finally {
      await keyEvent('keyUp', code);
    }
    return (await synced()).hub;
  }
  async function drag(from, to, during) {
    const id = nextFinger();
    let result;
    await touchDispatch('touchStart', [{ id, ...from }]);
    try {
      await synced();
      await touchDispatch('touchMove', [{ id, ...to }]);
      await synced();
      if (during) result = await during();
    } finally {
      await touchDispatch('touchEnd', [{ id, ...to }]);
    }
    await synced();
    return result;
  }

  // A click within a single render frame can miss a charge being dropped
  // by the Lab on a later frame. Require a real held mouse cast and verify
  // both the release timing and the actor that actually cast the spell.
  async function chargeAndRelease(where, before) {
    const point = { x: W * 0.61, y: H * 0.36 };
    await mouse('mouseMoved', point, { buttons: 0 });
    await synced();
    await mouse('mousePressed', point);
    try {
      const start = (await synced()).frame;
      await until(view, v => v.frame >= start + 5, where + ' held for five frames');
      await until(game, g => g?.tick >= before.tick + 15, where + ' held through simulation ticks');
      assert.equal((await game()).cast_seq, before.cast_seq, where + ' cast before release');
    } finally {
      await mouse('mouseReleased', point);
    }
    const after = await until(game, g => g?.cast_seq > before.cast_seq, where + ' release cast');
    const shot = after.recent_casts.at(-1);
    assert.equal(shot.kind, 'cast');
    assert.equal(shot.artificer, before.active_wizard);
    assert(shot.power > 1, where + ' charge did not build');
    console.log('hub: held desktop cast in ' + where + ' at power ' + shot.power);
  }

  const boot = await until(view, v => ready(v) && !v.hub.dummy_alive, 'quiet Lab on boot');
  assert.equal(boot.manual_clock, false, 'The guest clock must run unattended');
  assert.equal(boot.layout, mobile ? 'compact_touch' : 'desktop');
  if (mobile) assert.deepEqual(boot.safe_area, safeArea, 'Unexpected phone safe area');
  assert.equal(boot.hub.nearest_station, 'simulator');
  assert.equal(boot.hub.moved_from_spawn, false);
  assert.equal(boot.hub.casts, 0);
  const [spawnX, spawnY] = boot.hub.player_pos;
  const first = await home();
  async function checkPrompt(name) {
    const v = await until(view, v => ready(v) && v.station_prompt?.[0] === name, 'label above ' + name);
    const prompt = v.station_prompt[1];
    const station = (await ui('snapshot')).nodes['station.hub.' + name];
    assert.equal(station.value, mobile ? 'Tap' : 'E');
    assert(prompt.w > 80 && prompt.h > 20 && prompt.y + prompt.h <= station.bounds.y + 1,
      'Nearby station label must be visible above the object ' + JSON.stringify(prompt));
    assert(prompt.x >= safeArea.left - 1 && prompt.x + prompt.w <= W - safeArea.right + 1 &&
      prompt.y >= safeArea.top - 1, 'Station label outside safe area');
  }
  await checkPrompt('simulator');
  assert(first.nodes[PROFILE].value.includes('Artificer-'), 'Expected a fresh guest');
  network.check();

  // Enter opens the room choices. Escape from the floor opens Options.
  // Each panel replaces its parent, so dismissing it goes straight home.
  await press('Enter');
  await screen(HOME, SIMULATOR);
  assert(!(await view()).station_prompt, 'Station label leaked through an open panel');
  await press('Escape');
  await home();
  await press('Escape');
  const menu = await screen(HOME, MENU);
  const muted = menu.nodes['btn.global.mute'].selected;
  await hit('btn.global.mute');
  assert.equal((await screen(HOME, MENU)).nodes['btn.global.mute'].selected, !muted);
  await hit('btn.global.mute');
  assert.equal((await screen(HOME, MENU)).nodes['btn.global.mute'].selected, muted);
  await hit('btn.title.settings');
  await screen(HOME, 'modal.settings');
  await hit('btn.settings.close');
  await checkProfile();

  // Exercise both paths at the measured visible bounds. On phones also hit
  // opposite corners just inside the minimum square to catch clipped receivers.
  for (const station of STATIONS) {
    const [name, shortcut] = station;
    const id = 'station.hub.' + name;
    const b = bounds(first, id);
    assert(b.w >= 56 && b.h >= 56, `${id} is only ${b.w}×${b.h} CSS pixels`);
    for (const d of mobile ? [0, -26, 26] : [0]) {
      await hit(id, d, d);
      await closeStation(station);
    }
    await options();
    await hit(shortcut);
    await closeStation(station);
  }
  assert.equal((await view()).hub.casts, 0, 'Opening a station cast into the Lab');
  console.log('hub: four stations, Simulator, options, mute and profile');

  // Drag in open sky above the instruments, away from buttons. The floating
  // joystick captures the left 40% of usable width below the top HUD clearance.
  if (mobile) {
    const x = safeArea.left + (W - safeArea.left - safeArea.right) * 0.16;
    const y = safeArea.top + (H - safeArea.top - safeArea.bottom) * 0.4;
    await drag({ x, y }, { x: x - 40, y }, async () => {
      const left = await until(view, v => ready(v) && v.hub.moved_from_spawn && v.hub.player_pos[0] < spawnX - 8,
        'left joystick movement');
      assert.equal(left.hub.facing_left, true, 'Joystick movement left the Artificer facing right');
    });
    assert(!(await view()).joystick, 'Joystick stayed held after touchEnd');
  } else {
    // Number keys must be harmless. W still hovers without opening World Canvas.
    await press('Digit7');
    await press('Digit1');
    await keyEvent('keyDown', 'KeyA');
    try {
      await keyEvent('keyDown', 'KeyW');
      const jumping = await until(view, v => ready(v) && v.hub.player_pos[0] < spawnX &&
        v.hub.player_pos[1] < spawnY - 2, 'leftward take-off');
      assert.equal(jumping.hub.facing_left, true, 'Sprite waited until the apex to face left');
    } finally {
      await keyEvent('keyUp', 'KeyW');
      await keyEvent('keyUp', 'KeyA');
    }
    await until(view, v => ready(v) && v.hub.player_pos[1] >= spawnY - 1, 'landing');
    const atAnvil = await approachAnvil((await synced()).hub, hold);
    assert(atAnvil.moved_from_spawn && atAnvil.player_pos[0] < spawnX - 8, 'A did not move left');
    assert.equal(atAnvil.nearest_station, 'crafting');
    await checkPrompt('crafting');
    await press('KeyE');
    await closeStation(STATIONS.find(([id]) => id === 'crafting'));
    const x = (await view()).hub.player_pos[0];
    const right = await hold('KeyD', h => h.player_pos[0] > x + 12, 'walking right on D');
    assert.equal(right.facing_left, false, 'Sprite did not turn back to the right');
  }

  const moved = await view();
  assert(moved.hub.moved_from_spawn, 'Movement was not recorded');
  assert.equal(moved.hub.casts, 0, 'Moving or using E leaked a cast');
  const aim = { x: W * 0.73, y: H * 0.33 };
  if (mobile) await drag(aim, { x: aim.x - 64, y: aim.y + 24 });
  else await click(aim);
  await press('KeyQ');
  const quiet = await until(view, v => ready(v) && v.frame >= moved.frame + 6, 'Lab after cast attempt');
  assert.equal(quiet.hub.casts, 0, 'Workshop cast reached the world');
  await press('Escape');
  await screen(HOME, MENU);
  await hit('btn.hub.back');
  await home();
  await options();
  await hit('btn.hub.reset_lab');
  await until(view, v => ready(v) && v.hub.resets > quiet.hub.resets && !v.hub.dummy_alive
    && v.hub.nearest_station === 'simulator' && !v.hub.moved_from_spawn
    && v.hub.player_pos[0] === spawnX, 'Reset Lab to restore the guest');
  await home();
  console.log('hub: workshop movement, suppressed casts and reset');

  const across = async (dir, reached) => {
    if (mobile) {
      const x = safeArea.left + (W - safeArea.left - safeArea.right) * 0.22;
      const y = safeArea.top + (H - safeArea.top - safeArea.bottom) * 0.50;
      return drag({ x, y }, { x: x + dir * 49, y }, reached);
    }
    const key = dir > 0 ? 'KeyD' : 'KeyA';
    await keyEvent('keyDown', key);
    try { return await reached(); } finally { await keyEvent('keyUp', key); }
  };
  await across(1, () => until(game, g => g?.running && g.sandbox && g.player_alive, 'walk east to the Sluice', 30000));
  await until(view, v => v.hub.sluice_drawn && !v.hub.active, 'dry artwork with live materials');
  await screen('screen.match_hud');
  const water = await game();
  assert.equal(water.cast_seq, 0, 'entering Practice caused a cast');
  assert(water.sluice_water > 2000 && water.sluice_sand > 1600, 'Expected real cells in both basins');
  // Back out of the left edge: inside the door you left by (#f3f2ed49), not at the usual start.
  const back = await across(-1, () => until(view, v => ready(v) && v.hub.player_pos, 'walk west to the Lab', 20000));
  const [landedX, landedY] = back.hub.player_pos;
  assert(landedX > 400 && landedX < 490, 'Came out of Practice at x ' + landedX + ', not by the Lab door');
  assert(landedY >= 230, 'Came out of Practice in the air');
  await synced(20);
  await home();
  console.log('hub: east and west crossings, real water and sand, no cast leakage');

  await hit('station.hub.simulator');
  await screen(HOME, SIMULATOR);
  await hit('btn.title.sandbox');
  await until(() => ui('snapshot'), s => s.active_screen === 'screen.match_hud'
    && s.nodes['hud.phase']?.value === 'sandbox', 'Practice HUD');
  const match = await until(game, g => g?.running && g.sandbox && g.no_cooldowns && g.player_alive, 'real Practice');
  await until(game, g => g?.running && g.sandbox && g.tick > match.tick, 'Practice simulation ticks');
  const practice = await screen('screen.match_hud');
  assert(practice.nodes['toggle.sandbox.no_cooldowns']?.selected, 'Practice cooldowns started enabled');
  const walk = 'toggle.sandbox.walk_dummies';
  assert(practice.nodes[walk]?.enabled && !practice.nodes[walk].selected, 'Walking must start off');
  await hit(walk);
  await until(() => ui('snapshot'), s => s.nodes[walk]?.selected, 'walking dummy');
  await checkpoint(await screen('screen.match_hud'), 'practice', 1, 'walking');
  await hit(walk);
  await until(() => ui('snapshot'), s => s.nodes[walk]?.selected === false, 'stopped dummy');
  assert(!(await view()).hub.active, 'Lab input still active during Practice');
  const soundtrack = () => evaluate("JSON.parse(window.__artificers_audio.snapshot()).musicSlot");
  await until(soundtrack, slot => slot === 'exploration', 'Practice music');
  if (!mobile) await chargeAndRelease('Practice', await game());
  await hit('btn.hud.pause');
  await screen('screen.match_hud', 'modal.pause');
  await hit('btn.pause.forfeit');
  await home();
  await until(game, g => g?.running === false, 'Practice to stop');
  await until(soundtrack, slot => slot === 'menu', 'Lab music');
  await quickDuel();
  if (mobile) {
    await hit('btn.lobby.leave');
    await home();
  } else {
    await hit('btn.lobby.toggle_ready');
    await until(() => ui('snapshot'), s => s.nodes['btn.lobby.start_match']?.enabled, 'local ready');
    await hit('btn.lobby.start_match');
    const turn = await until(game, g => g?.driver === 'human' && g.phase === 'Action' && g.player_alive,
      'human action in Quick Duel', 60000);
    await screen('screen.match_hud');
    await chargeAndRelease('Quick Duel', turn);
    await hit('btn.hud.pause');
    await hit('btn.pause.forfeit');
    await hit('btn.forfeit.confirm');
    await until(() => ui('snapshot'), s => s.nodes['btn.post.main_menu']?.enabled, 'duel summary');
    await hit('btn.post.main_menu');
    await home();
  }
  await enterFallback();
  fallback = true;
  await until(view, v => v.synced && v.hub?.active && !v.hub.lab_loaded, 'UI fallback', 30000);
  await home();
  for (const station of STATIONS) {
    await hit('station.hub.' + station[0]);
    await closeStation(station);
  }
  await checkProfile();
  await press('Escape');
  await screen(HOME, MENU);
  await hit('btn.title.spellcraft');
  await screen('screen.spellcraft');
  await hit('btn.craft.cancel');
  await home();
  await quickDuel();
  await hit('btn.lobby.leave');
  await home();
  console.log('hub: stations, options, profile and Simulator-only Quick Duel work without Lab drawing');
  network.check();
}
