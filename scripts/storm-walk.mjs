// Throwaway verification walk for v0.47.0 with Alchemical Storm switched off:
// 1. Hosted relay room at 640x360 and 1280x720: Sudden Death list & help text.
// 2. Turn match (Round 6) + Live Trial on The Powder Mill through rising lava, result, and replay.
// 3. Menu audit: no visible "storm" text outside pre-existing item/spell/title names.
import assert from 'node:assert/strict';
import {mkdir, writeFile} from 'node:fs/promises';
import {join} from 'node:path';

const EXPECTED_SD = ['Rising Lava Tide', 'Ceiling Collapse', 'Runic Meltdown', 'Off'];
const ALLOWED_STORM = /\b(Storm Core|Eye of the Storm|Storm Dart|Storm Pillar|Storm-Bound)\b/gi;

export async function walkStorm({ui, send, evaluate, runStep, synced, shotDir, mobile, sleep, W, H}) {
  const tag = mobile ? `phone-${W}x${H}` : `desktop-${W}x${H}`;
  const pics = [];
  const allowedHits = new Set();
  const game = () => evaluate('window.__artificers_game.state()');
  const click = id => ({do: 'click', id});
  const select = (id, option) => ({do: 'select', id, option});
  const ready = {wait: {settled: true}};

  const shot = async name => {
    await synced();
    await synced();
    const file = `${name}.png`;
    if (shotDir) {
      const {data} = await send('Page.captureScreenshot', {format: 'png'});
      await mkdir(shotDir, {recursive: true});
      await writeFile(join(shotDir, file), Buffer.from(data, 'base64'));
    }
    pics.push(file);
    console.log('shot', file);
  };

  const checkText = (where, id, field, text) => {
    if (!text) return;
    const str = String(text);
    for (const m of str.matchAll(ALLOWED_STORM)) allowedHits.add(`${where}:${id}:${m[0]}`);
    const cleaned = str.replace(ALLOWED_STORM, '');
    if (/storm/i.test(cleaned)) {
      throw new Error(`Forbidden "storm" text in ${where} (${id}.${field}): ${JSON.stringify(str)}`);
    }
  };

  const auditMenu = async where => {
    await synced();
    const snap = await ui('snapshot');
    for (const [id, n] of Object.entries(snap.nodes)) {
      checkText(where, id, 'label', n.label);
      checkText(where, id, 'value', n.value);
      checkText(where, id, 'error_text', n.error_text);
      if (n.tooltip) {
        checkText(where, id, 'tooltip.title', n.tooltip.title);
        checkText(where, id, 'tooltip.summary', n.tooltip.summary);
        for (const chip of n.tooltip.chips ?? []) checkText(where, id, 'tooltip.chip', chip);
      }
      if (n.role === 'Select') {
        const opts = await ui('options', id).catch(() => []);
        for (const o of opts) checkText(where, id, 'option', o.label);
      }
    }
    console.log(`audit ${where}: ${Object.keys(snap.nodes).length} nodes clean`);
    return snap;
  };

  const waitUntil = async (pred, why, steps = 120, dt = 150) => {
    for (let i = 0; i < steps; i++) {
      const s = await ui('snapshot');
      if (pred(s)) return s;
      await ui('cmd', {advance: dt});
      await synced();
      await sleep(20);
    }
    throw new Error(`Timed out waiting for: ${why}`);
  };

  const showHelpAndShot = async (id, name) => {
    if (mobile) {
      await runStep({do: 'hold', id, down: true});
    } else {
      await runStep({do: 'hover', id});
    }
    try {
      const start = (await ui('view')).frame;
      let view = await synced();
      while (!view.tooltip?.startsWith(`${id}:`) && view.frame - start < 120) {
        await sleep(mobile ? 25 : 15);
        view = await synced();
      }
      assert(view.tooltip?.startsWith(`${id}:`), `Tooltip for ${id} never opened (got ${view.tooltip})`);
      await shot(name);
    } finally {
      if (mobile) {
        await runStep({do: 'hold', id, down: false});
        await sleep(50);
        await send('Input.dispatchTouchEvent', {type: 'touchStart', touchPoints: [{x: 2, y: 2, id: 999}]});
        await synced();
        await send('Input.dispatchTouchEvent', {type: 'touchEnd', touchPoints: []});
        await synced();
      } else {
        await send('Input.dispatchMouseEvent', {type: 'mouseMoved', x: 2, y: 2});
        await synced();
      }
      for (let i = 0; i < 15 && (await ui('view')).tooltip; i++) {
        await sleep(20);
        await synced();
      }
    }
  };

  // --- Menu audit across all main menus/modals ---
  await auditMenu(`${tag}/title`);
  await runStep(click('station.hub.simulator'));
  await auditMenu(`${tag}/hub_simulator`);
  await runStep(click('btn.hub.menu'));
  await auditMenu(`${tag}/hub_menu`);
  await runStep(click('btn.title.settings'));
  for (const tab of ['tab.settings.audio', 'tab.settings.video', 'tab.settings.a11y', 'tab.settings.controls', 'tab.settings.profile']) {
    const snap = await ui('snapshot');
    if (snap.nodes[tab]?.enabled) {
      await runStep(click(tab));
      await auditMenu(`${tag}/${tab}`);
    }
  }
  await runStep(click('btn.settings.close'));

  await runStep(click('station.hub.crafting'));
  await auditMenu(`${tag}/spellcraft`);
  await runStep(click('btn.craft.save_back'));

  await runStep(click('station.hub.worlds'));
  await auditMenu(`${tag}/world_canvas`);
  const wcSnap = await ui('snapshot');
  if (wcSnap.nodes['btn.canvas.exit']?.enabled) await runStep(click('btn.canvas.exit'));
  else await runStep({do: 'key', key: 'Escape'});

  await runStep(click('station.hub.customize'));
  await auditMenu(`${tag}/wardrobe`);
  const wdSnap = await ui('snapshot');
  if (wdSnap.nodes['btn.wardrobe.save_back']?.enabled) await runStep(click('btn.wardrobe.save_back'));
  else await runStep({do: 'key', key: 'Escape'});

  await runStep(click('station.hub.simulator'));
  await runStep(click('btn.title.join_room'));
  await auditMenu(`${tag}/lobby_join`);
  await runStep(click('btn.join.cancel'));

  // --- 1. Hosted relay room: Sudden Death list & help text ---
  await runStep(click('station.hub.simulator'));
  await runStep(click('btn.title.create_room'));
  await auditMenu(`${tag}/lobby_create`);
  await runStep(click('btn.create.confirm'));
  const lobbySnap = await waitUntil(
    s => s.active_screen === 'screen.lobby_room'
      && (s.nodes['badge.lobby.transport']?.value ?? '').includes('Fly Relay')
      && s.nodes['select.lobby.map']?.value && s.nodes['select.lobby.map'].value !== '—',
    'hosted relay room ready',
  );
  console.log(`hosted room ready at ${W}x${H}: transport=${lobbySnap.nodes['badge.lobby.transport']?.value}`);
  await auditMenu(`${tag}/hosted_lobby_collapsed`);

  await runStep(click('btn.lobby.toggle_rules'));
  await auditMenu(`${tag}/hosted_lobby_rules_open`);

  const sdOpts = (await ui('options', 'select.lobby.sudden_death')).map(o => o.label);
  assert.deepEqual(
    sdOpts,
    EXPECTED_SD,
    `Expected Sudden Death options ${JSON.stringify(EXPECTED_SD)}, got ${JSON.stringify(sdOpts)}`,
  );
  console.log(`sudden death options at ${W}x${H}: ${sdOpts.join(', ')}`);

  // Picture of help text (Rising Lava Tide)
  await showHelpAndShot('select.lobby.sudden_death', `${tag}-01-sd-help-lava`);

  // Picture of the open Sudden Death list
  await runStep(click('select.lobby.sudden_death'));
  assert.equal((await ui('view')).open_select, 'select.lobby.sudden_death', 'Sudden Death dropdown did not open');
  await auditMenu(`${tag}/hosted_lobby_sd_open`);
  await shot(`${tag}-02-sd-list`);

  // Select Ceiling Collapse & picture its Coming-Soon help text (must not mention Alchemical Storm)
  await runStep(select('select.lobby.sudden_death', 'Ceiling Collapse'));
  await waitUntil(
    s => s.nodes['select.lobby.sudden_death']?.value === 'Ceiling Collapse',
    'Ceiling Collapse selected',
  );
  const csSnap = await auditMenu(`${tag}/hosted_lobby_coming_soon`);
  const csTip = csSnap.nodes['select.lobby.sudden_death']?.tooltip?.summary ?? '';
  assert(csTip.includes('Choose Rising Lava Tide.'), `Unexpected Coming Soon tooltip: ${csTip}`);
  await showHelpAndShot('select.lobby.sudden_death', `${tag}-03-sd-help-coming-soon`);

  // Restore Rising Lava Tide and leave the hosted room cleanly
  await runStep(select('select.lobby.sudden_death', 'Rising Lava Tide'));
  await waitUntil(s => s.nodes['select.lobby.sudden_death']?.value === 'Rising Lava Tide', 'Rising Lava Tide restored');
  await runStep(click('btn.lobby.leave'));
  await waitUntil(s => s.active_screen === 'screen.title', 'back to title after hosted room');

  // --- 2. Matches on The Powder Mill (desktop job) ---
  if (process.env.STORM_OFF_MATCHES === '1') {
    // 2a. Turn match on The Powder Mill with Sudden Death at Round 6
    await runStep(click('station.hub.simulator'));
    await runStep(click('btn.title.quick_duel'));
    await runStep(ready);
    await waitUntil(s => s.active_screen === 'screen.lobby_room', 'local turn lobby');
    await runStep(click('btn.lobby.kick.1'));
    await runStep(ready);
    await runStep(click('btn.lobby.add_bot')); // Local hot-seat player so both seats pass cleanly to Round 6
    await runStep(ready);
    await runStep(select('select.lobby.map', 'The Powder Mill'));
    await runStep(ready);
    await runStep(click('btn.lobby.toggle_rules'));
    await runStep({expect: {node: 'select.lobby.sudden_death', value: 'Rising Lava Tide'}});
    await runStep(select('select.lobby.sd_round', 'Round 6'));
    await runStep(ready);
    await runStep(click('btn.lobby.toggle_rules'));
    await runStep(click('btn.lobby.toggle_ready'));
    await runStep(click('btn.lobby.start_match'));
    await runStep(ready);
    await waitUntil(s => s.active_screen === 'screen.match_hud' && s.open_modals.length === 0, 'turn match started');

    let passed = -1;
    let sawLava = false;
    let tookLava = false;
    for (let i = 0; i < 1600; i++) {
      const s = await game();
      assert(s.storm_ticks == null, `Unexpected storm_ticks in turn match: ${s.storm_ticks}`);
      const snap = await ui('snapshot');
      if (snap.open_modals.includes('modal.post_match')) break;
      const callout = snap.nodes['hud.toast.callout']?.label ?? '';
      if (s.round >= 6 || callout.includes('LAVA TIDE') || s.full_tide) sawLava = true;
      if (sawLava && !tookLava && (callout.includes('LAVA TIDE') || s.round >= 8 || s.full_tide)) {
        tookLava = true;
        console.log('turns lava rising:', {tick: s.tick, round: s.round, full_tide: s.full_tide, callout});
        await shot(`${tag}-04-turns-lava-rising`);
      }
      if (s.outcome) {
        await ui('cmd', {advance: 250});
        continue;
      }
      if (s.phase === 'Action' && s.driver === 'human' && passed !== s.turn) {
        passed = s.turn;
        await evaluate("window.__artificers_game.act({steps:['end_turn']})");
      }
      await ui('cmd', {advance: 400});
    }
    const turnsPost = await waitUntil(
      s => s.open_modals.includes('modal.post_match') && s.nodes['btn.post.watch_replay']?.enabled,
      'turn match post_match with watch_replay',
      80,
      250,
    );
    assert(sawLava, 'Turn match ended before lava rose at Round 6');
    console.log('turns match ended:', turnsPost.nodes['readout.post.winner']?.value);
    await shot(`${tag}-05-turns-result`);

    await runStep(click('btn.post.watch_replay'));
    await waitUntil(s => s.active_screen === 'screen.replay', 'turn replay screen');
    await ui('cmd', {advance: 1200});
    await shot(`${tag}-06-turns-replay`);
    await runStep(click('btn.replay.exit'));
    await waitUntil(s => s.active_screen === 'screen.title', 'title after turn replay');

    // 2b. Live Trial on The Powder Mill
    await runStep(click('station.hub.simulator'));
    await runStep(click('btn.title.quick_duel'));
    await runStep(ready);
    await waitUntil(s => s.active_screen === 'screen.lobby_room', 'local live lobby');
    await runStep(select('select.lobby.map', 'The Powder Mill'));
    await runStep(ready);
    await runStep(select('select.lobby.play_style', 'Live Trial'));
    await runStep(ready);
    await runStep(click('btn.lobby.toggle_rules'));
    await runStep({expect: {node: 'select.lobby.sudden_death', value: 'Rising Lava Tide'}});
    await runStep(click('btn.lobby.toggle_rules'));
    await runStep(click('btn.lobby.toggle_ready'));
    await runStep(click('btn.lobby.start_match'));
    await runStep(ready);
    await waitUntil(s => s.active_screen === 'screen.match_hud' && s.open_modals.length === 0, 'live trial started');

    let liveLavaTick = null;
    let tookLiveLava = false;
    for (let i = 0; i < 600; i++) {
      const s = await game();
      assert(s.storm_ticks == null, `Unexpected storm_ticks in Live Trial: ${s.storm_ticks}`);
      const snap = await ui('snapshot');
      if (snap.open_modals.includes('modal.post_match')) break;
      const timer = snap.nodes['hud.timer.turn']?.value ?? '';
      const callout = snap.nodes['hud.toast.callout']?.label ?? '';
      if (liveLavaTick == null && (timer === 'SD' || timer === 'LAVA' || s.full_tide || callout.includes('LAVA TIDE'))) {
        liveLavaTick = s.tick;
        console.log('live lava started:', {tick: s.tick, timer, full_tide: s.full_tide, callout});
      }
      if (liveLavaTick != null && !tookLiveLava && (s.tick - liveLavaTick >= 180 || s.full_tide || s.outcome)) {
        tookLiveLava = true;
        console.log('live lava rising shot:', {tick: s.tick, timer, full_tide: s.full_tide});
        await shot(`${tag}-07-live-lava-rising`);
      }
      if (s.outcome) {
        await ui('cmd', {advance: 250});
        continue;
      }
      await ui('cmd', {advance: 1000});
    }
    const livePost = await waitUntil(
      s => s.open_modals.includes('modal.post_match') && s.nodes['btn.post.watch_replay']?.enabled,
      'live trial post_match with watch_replay',
      80,
      250,
    );
    assert(liveLavaTick != null, 'Live Trial ended before lava rose');
    if (!tookLiveLava) await shot(`${tag}-07-live-lava-rising`);
    console.log('live trial ended:', livePost.nodes['readout.post.winner']?.value);
    await shot(`${tag}-08-live-result`);

    await runStep(click('btn.post.watch_replay'));
    await waitUntil(s => s.active_screen === 'screen.replay', 'live replay screen');
    await ui('cmd', {advance: 1200});
    await shot(`${tag}-09-live-replay`);
    await runStep(click('btn.replay.exit'));
    await waitUntil(s => s.active_screen === 'screen.title', 'title after live replay');
  }

  console.log('allowed storm names seen:', [...allowedHits].sort().join(', ') || '(none)');
  return pics;
}
