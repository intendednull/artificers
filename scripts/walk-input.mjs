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
