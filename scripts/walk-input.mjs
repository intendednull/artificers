// Single taps and local Quick Duel startup for the browser UI walker.
// CDP sends commands in order. Waiting for a frame or even a protocol
// round trip with the finger down can turn a tap into a 500 ms inspect.
export async function tapTouch(point, dispatch, synced) {
  await Promise.all([dispatch('touchStart', [point]), dispatch('touchEnd', [point])]);
  await synced();
}

// A laid-out lobby can still be waiting for a seat or map acknowledgement.
// Send each action just once. Re-read the actual Start bounds after Ready.
export async function readyAndStart(waitLive, click, label) {
  const lobby = s => s.active_screen === 'screen.lobby_room' && s.open_modals.length === 0;
  const ready = s => s.nodes['btn.lobby.toggle_ready'];
  const start = s => s.nodes['btn.lobby.start_match'];
  const usable = n => n?.enabled && n.bounds?.w > 0 && n.bounds.h > 0;

  const initial = await waitLive(s => lobby(s) && usable(ready(s)), label + ' Ready control', 10000);
  if (!ready(initial).selected) await click(ready(initial).bounds);
  const confirmed = await waitLive(s => lobby(s) && ready(s)?.selected && usable(start(s)),
    label + ' Ready acknowledgement and enabled Start', 10000);
  await click(start(confirmed).bounds);
  await waitLive(s => s.active_screen === 'screen.match_hud' && !!s.nodes['hud.phase'],
    label + ' match HUD', 10000);
}

// A fast opponent can already have acted by the first snapshot after Pass.
export function checkPassCasts(before, after) {
  const casts = after.cast_seq - before.cast_seq;
  if (!Number.isInteger(before.active_wizard) || !Number.isInteger(casts) ||
      casts < 0 || casts > after.recent_casts.length)
    throw Error('Missing cast history for Pass');
  if (casts && after.recent_casts.slice(-casts).some(c => c.artificer === before.active_wizard))
    throw Error('Pass released a spell for the player');
}

// The faster Lab walk can cross a station between observing contact and
// releasing the key. Always use the position *after* release. A leftward
// jump can also land at the Anvil or carry the walker straight past it.
export async function approachAnvil(hub, hold) {
  const x = 140; // Lab station centre, in world pixels
  for (let i = 0; i < 4 && hub.nearest_station !== 'crafting'; i++) {
    const right = hub.player_pos[0] < x;
    hub = await hold(right ? 'KeyD' : 'KeyA', h =>
      h.nearest_station === 'crafting' || (right ? h.player_pos[0] >= x : h.player_pos[0] <= x),
    'walking to the Anvil');
  }
  if (hub.nearest_station !== 'crafting')
    throw Error('Could not stop at the Anvil, last position ' + hub.player_pos);
  return hub;
}

// Live Trial and practice share a sim phase. A model-only timer can pass
// the value checks without ever appearing in the rendered top row.
export function checkLiveHud(snap, { width, height, safeArea, spells = true }) {
  const [banner, timer, lives] = ['hud.banner.turn', 'hud.timer.turn', 'hud.round.counter']
    .map(id => snap.nodes[id]?.bounds);
  const { left, top, right, bottom } = safeArea;
  if (!banner || !timer || !lives || timer.w <= 0 || timer.h <= 0 ||
      timer.x < left - 1 || timer.x + timer.w > width - right + 1 ||
      timer.y < top - 1 || timer.y + timer.h > height - bottom + 1 ||
      timer.x < banner.x + banner.w - 1 || timer.x + timer.w > lives.x + 1 ||
      timer.y >= lives.y + lives.h || timer.y + timer.h <= lives.y) {
    throw Error('Live Trial clock missing or clipped ' + JSON.stringify({banner, timer, lives}));
  }
  // Long numbers once pushed the network readout over the clock on a phone.
  const net = snap.nodes['hud.net.transport']?.bounds;
  for (const box of [banner, timer, lives]) {
    if (net && net.x < box.x + box.w - 1 && box.x < net.x + net.w - 1 &&
        net.y < box.y + box.h - 1 && box.y < net.y + net.h - 1)
      throw Error('The network readout covers the top banner ' + JSON.stringify({net, box}));
  }
  if (!spells) return;
  const heading = snap.nodes['hud.banner.turn']?.value ?? '';
  if (/^Eliminated\b/.test(heading) ||
      (snap.nodes['hud.round.counter']?.value === '0 lives' && !snap.nodes['hud.dock.spells'])) {
    throw Error('Live Trial player eliminated before the check: ' + heading);
  }
  if (/^(Knocked out|Choose respawn|Dropping you in)/.test(heading) && !snap.nodes['hud.dock.spells']) {
    throw Error('Live Trial player knocked out before the check: ' + heading);
  }
  // A spell of several stages names who hits ("Ball hits 14 · Water hits 5").
  // The inspect cards compare both clocks. A Live countdown and the
  // Swift tooltip must still report the actual wait in seconds.
  const ids = Array.from({ length: 7 }, (_, i) => 'btn.hud.spell.' + i);
  for (const id of [...ids, 'btn.hud.utility']) {
    const {value, tooltip: tip} = snap.nodes[id] ?? {};
    if (value !== 'ready' && !/^(?:1 second|(?:[2-9]|[1-9]\d+) seconds)$/.test(value))
      throw Error(id + ' lacks a Live countdown in seconds: ' + value);
    const labels = [tip?.summary, ...(tip?.chips ?? [])].join(' ');
    if (id === 'btn.hud.utility') {
      if (!/\bCooldown \d+(?:\.\d+)?s\b/.test(labels) || /\b\d+[ -]turns?\b/.test(labels))
        throw Error(id + ' lacks a live cooldown in seconds');
      continue;
    }
    if (!/Every (?:\d+(?:st|nd|rd|th) )?turn · \d+(?:\.\d+)?s live\b/.test(labels) ||
        !/\b(?:Peak hit|[A-Z][\w ]* hits) \d+\b/.test(labels) || !/\d+(?:\.\d+)?px\b/.test(labels) ||
        !/\b\d+ pts?\b/.test(labels) || /\b\d+[ -]turns?\b/.test(tip?.summary))
      throw Error(id + ' lacks comparable waits, damage or effect size: ' + labels);
  }
}
