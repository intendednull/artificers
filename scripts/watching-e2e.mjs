// Three isolated pages on the local relay. The shared Lab harness masks
// invitations before screenshots and keeps URLs and credentials out of logs.
// Read every offered action from the model, including disabled ones. A
// renderer that forgets a control leaves the model node without a rectangle.
export function missingPartyControls({ nodes }) {
  const passive = new Set(['Badge', 'List', 'Panel', 'Readout', 'Error', 'Modal', 'Toast', 'Hud']);
  return Object.entries(nodes).filter(([id, n]) => id.split('.')[1] === 'party'
    && !passive.has(n.role) && !(n.bounds?.w > 0 && n.bounds.h > 0)).map(([id]) => id);
}

export async function runWatching({ host, spectator, guest, until, hit, phase, shot, inspect,
  requireState, chargedShot, reload, frames, openParty, mobile, safeArea, gesture, live = false, mouse }) {
  const players = [host, guest], all = [...players, spectator];
  const lobby = s => s.active_screen === 'screen.lobby_room';
  const post = s => s.open_modals.includes('modal.post_match');
  const views = group => Promise.all(group.map(p => p.snap()));
  const games = group => Promise.all(group.map(p => p.game()));
  const names = s => s.nodes['btn.hud.watchers']?.tooltip?.summary;
  const check = async () => {
    await until('watcher has played the opening history', async () => {
      const g = await spectator.game();
      return g.running && !g.catching_up && (!live ||
        (await spectator.snap()).nodes['hud.banner.turn']?.value === 'Live Trial · 5 s behind');
    });
    await frames(spectator);
    const states = await until('one named watcher on every page', async () => {
      const snapshots = await views(all);
      return snapshots.every(s => names(s) === 'Moonstone') && snapshots;
    });
    const s = states[2];
    requireState(!Object.keys(s.nodes).some(id => /spell|utility|aim|cooldown|touch\.pass/.test(id)),
      'A watcher has casting controls');
    requireState((await spectator.game()).your_seats?.length === 0, 'Watcher got a seat');
    const heading = s.nodes['hud.banner.turn']?.value;
    requireState(live ? heading === 'Live Trial · 5 s behind' : s.nodes['hud.phase']?.value === 'retreat'
      ? heading?.endsWith('’s retreat') : heading?.startsWith('Watching'), 'Missing watching banner');
    for (const id of ['btn.hud.leave', 'btn.hud.watchers']) {
      const b = s.nodes[id]?.bounds;
      requireState(b && (!mobile || (b.h >= 44 && b.w >= 44)), id + ' missing or too small');
    }
    inspect(spectator, s);
  };
  phase('sit out a party duel');
  await hit(host, 'station.hub.simulator');
  await hit(host, 'btn.title.quick_duel');
  await Promise.all([hit(spectator, 'btn.party.follow_cancel'), hit(guest, 'btn.party.follow_now', lobby)]);
  await until('two players', async () => (await views(players)).every(s =>
    lobby(s) && s.nodes['list.lobby.players']?.value?.startsWith('2/')));
  if (live) {
    await hit(host, 'select.lobby.play_style');
    const b = await until('Live Trial option', () => host.eval(
      "window.__artificers_ui.options('select.lobby.play_style').find(o=>o.label==='Live Trial')?.rect"));
    const x = b.x + b.w / 2, y = b.y + b.h / 2;
    await mouse(host, 'mouseMoved', x, y);
    await frames(host);
    await mouse(host, 'mousePressed', x, y);
    await mouse(host, 'mouseReleased', x, y);
    await until('Live Trial selected', async () => (await views(players)).every(s =>
      s.nodes['select.lobby.play_style']?.value === 'Live Trial'));
    if (process.env.AFTER_RING) {
      await hit(host, 'btn.lobby.toggle_rules');
      await hit(host, 'select.lobby.sudden_death');
      const off = await until('Off', () => host.eval(
        "window.__artificers_ui.options('select.lobby.sudden_death').find(o=>o.label==='Off')?.rect"));
      const x = off.x + off.w / 2, y = off.y + off.h / 2;
      await mouse(host, 'mouseMoved', x, y);
      await frames(host);
      await mouse(host, 'mousePressed', x, y);
      await mouse(host, 'mouseReleased', x, y);
      await until('Off selected', async () => (await host.snap()).nodes['select.lobby.sudden_death']?.value === 'Off');
      await hit(host, 'btn.lobby.toggle_rules');
    }
  }
  await Promise.all(players.map(p => hit(p, 'btn.lobby.toggle_ready', s => s.nodes['btn.lobby.toggle_ready']?.selected)));
  await hit(host, 'btn.lobby.start_match');
  if (process.env.AFTER_RING) {
    phase('wait for Start to leave the history');
    await until('three minutes of live play', async () => {
      const g = await guest.game();
      if (g.live && g.tick > 10920) return true;
      await new Promise(resolve => setTimeout(resolve, 900));
    }, 260000);
    await shot(guest, 'before-late-reload');
    phase('fresh page after three minutes');
    await reload([guest]);
    await until('InProgress from room', () => guest.eval('!!window.__inProgress'));
    await until('seat cleared', () => guest.eval("!localStorage.getItem('artificers.seat.v1')"));
    await frames(guest, 3);
    await shot(guest, 'live-refusal');
    await new Promise(resolve => setTimeout(resolve, 3500));
    await frames(guest, 3);
    await shot(guest, 'live-refusal-settled');
    const s = await guest.snap();
    const captions = Object.keys(s.nodes).filter(id => /err\.|toast|notif/.test(id));
    phase('refused, Lab=' + (s.active_screen === 'screen.title') + ', modals=' + s.open_modals.length + ', notices=' + captions.length);
    requireState((await host.game()).live && !(await guest.game()).live, 'Expected only the host in the match');
    return;
  }
  phase('watch from the Lab');
  await until('watchable match', async () => (await spectator.snap()).nodes['btn.party.watch']);
  await frames(spectator);
  const missing = missingPartyControls(await spectator.snap());
  if (!missing.length) {
    await shot(spectator, 'watch-lab');
    await hit(spectator, 'btn.party.watch');
    if (live) {
      await frames(spectator, 5);
      await shot(spectator, 'watch-live-joining');
    }
    await check();
    await hit(spectator, 'btn.hud.leave');
    await until('both players see the watcher leave', async () => (await views(players)).every(s => !names(s)));
  }
  // Check the panel even if the Lab banner omitted the action.
  phase('watch from the party panel');
  await openParty(spectator);
  await hit(spectator, 'btn.party.watch');
  await check();
  requireState(!missing.length, 'Party banner missing ' + missing.join(', '));
  await shot(host, 'watch-player');
  await shot(spectator, 'watch-hud');
  if (live) {
    phase('reload a Live Trial with a delayed seatless page');
    await reload([spectator]);
    await check();
    await shot(spectator, 'watch-live-reload');
    const before = (await host.game()).cast_seq;
    const fired = Date.now();
    await chargedShot(host);
    await until('live player cast', async () => (await host.game()).cast_seq > before);
    await until('delayed live cast', async () => (await spectator.game()).cast_seq > before);
    requireState(Date.now() - fired >= 5000, 'Live cast appeared early');
    await shot(spectator, 'watch-live-cast');
    const {reloadPlayer} = await import('./live-reload-e2e.mjs');
    await reloadPlayer({host, guest, mobile, phase, until, requireState, reload, chargedShot, frames, inspect, shot});
    phase('the last five seconds and the result');
    for (const id of ['btn.hud.pause', 'btn.pause.forfeit']) await hit(guest, id);
    const done = Date.now();
    await hit(guest, 'btn.forfeit.confirm');
    await until('player result', async () => post(await host.snap()));
    await until('delayed result', async () => post(await spectator.snap()));
    requireState(Date.now() - done >= 5000, 'Live result appeared early');
    const final = await games([host,spectator]);
    requireState(final[0].live_hash && final[0].live_hash === final[1].live_hash, 'Live final hashes differ');
    for (const p of all) requireState((await p.eval('window.__partyAudit()')).clean, 'Party privacy check failed');
    return;
  }
  if (mobile) {
    for (const [width, height] of [[844,390], [667,375]]) {
      await spectator.send('Emulation.setDeviceMetricsOverride', { width, height, deviceScaleFactor: 1, mobile: true });
      Object.assign(spectator, { width, height });
      await spectator.send('Emulation.setSafeAreaInsetsOverride', { insets: safeArea });
      await frames(spectator, 6);
      await check();
      await shot(spectator, 'watch-' + width);
      // Swiping the whole arena at fit does nothing. Zoom in, then pan from
      // the player's resting thumbstick and return to the active player.
      const x = safeArea.left + 64, y = height - safeArea.bottom - 62;
      const pan = () => gesture(spectator, { x, y }, { x: x + 60, y: y - 30 });
      await pan();
      requireState(!(await spectator.snap()).nodes['btn.hud.follow'], 'Swipe moved a fitted map');
      const pinch = async (start, end) => {
        const ids = [spectator.nextFinger++, spectator.nextFinger++];
        const touch = async (type, span) => {
          const touchPoints = span ? ids.map((id, i) => ({
            id, x: Math.floor(width / 2) + (i ? span : -span), y: Math.floor(height / 2),
          })) : [];
          await spectator.send('Input.dispatchTouchEvent', { type, touchPoints });
          await frames(spectator);
        };
        await touch('touchStart', start);
        await touch('touchMove', end);
        await touch('touchEnd', 0);
      };
      await pinch(50, 100);
      await frames(spectator, 6);
      await pan();
      await hit(spectator, 'btn.hud.follow');
      await until('following again', async () => !(await spectator.snap()).nodes['btn.hud.follow']);
      await pinch(100, 50);
    }
  }
  phase('reload while watching');
  await reload([spectator]);
  await check();
  await shot(spectator, 'watch-reload');
  phase('observe a cast and compare all three hashes');
  const caster = await until('a player can cast', async () => {
    const states = await games(players);
    // A reload can finish just as the current turn expires. Leave five seconds
    // for moving the pointer, charging and releasing on a slow browser.
    return players[states.findIndex(g => g.driver === 'human' && g.phase === 'Action' && g.player_alive
      && (g.ticks_left == null || g.ticks_left >= 300))];
  });
  const before = await caster.game();
  await chargedShot(caster);
  await until('cast', async () => (await caster.game()).cast_seq > before.cast_seq);
  await until('matching turn hashes', async () => {
    const states = await games(all);
    if (!states.every(g => g.hashes > before.hashes && g.hashes === states[0].hashes)) return false;
    requireState(states[0].hash && states.every(g => g.hash === states[0].hash), 'Turn hashes differ');
    return true;
  });
  phase('result and next party room');
  for (const id of ['btn.hud.pause', 'btn.pause.forfeit', 'btn.forfeit.confirm']) await hit(guest, id, post);
  await until('three results', async () => (await views(all)).every(post));
  const final = await games(players);
  requireState(final[0].hash && final[0].hash === final[1].hash, 'Players disagree at result');
  await hit(host, 'btn.post.rematch');
  await until('Join Room on the watcher summary', async () => (await spectator.snap()).nodes['btn.post.rematch']?.enabled);
  // The map notice appears briefly before both players acknowledge the map.
  // Inspect the settled lobby on the phone before pressing Leave.
  await hit(spectator, 'btn.post.rematch', undefined, () =>
    until('next lobby map ready', async () => {
      const s = await spectator.snap();
      return lobby(s) && !s.nodes['badge.lobby.map_syncing'] && s.nodes['btn.lobby.leave']?.bounds;
    }));
  await until('watcher joined as a player', async () => (await views([host, spectator])).every(s =>
    lobby(s) && s.nodes['list.lobby.players']?.value?.startsWith('2/')));
  await hit(spectator, 'btn.lobby.leave');
  for (const p of all) requireState((await p.eval('window.__partyAudit()')).clean, 'Party privacy check failed');
}
